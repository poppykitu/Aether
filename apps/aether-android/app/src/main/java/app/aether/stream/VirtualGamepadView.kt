package app.aether.stream

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * Multi-touch ergonomic radial XInput virtual gamepad & touch/mouse overlay
 * matching DESIGN_SPEC.md Section 4.4 and VirtualGamepadOverlay.tsx:
 * - Left cluster: LS analog stick + 4 concentric arc D-Pad segments + L3
 * - Right cluster: RS analog stick + 4 concentric arc Y/B/A/X segments + R3
 * - Sweeping curved shoulder arcs: LT/LB (left), RT/RB (right) with R=150
 * - Center-bottom system cluster: VIEW / GUIDE / MENU
 * - Invisible 28dp edge-swipe zones (34dp pull threshold) to open Quick Menu
 */
class VirtualGamepadView(context: Context) : View(context) {
    private val density = resources.displayMetrics.density
    private val vibrator: Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    init {
        isHapticFeedbackEnabled = true
    }

    private fun triggerTactileHaptic(isStick: Boolean) {
        val vib = vibrator
        if (vib != null && vib.hasVibrator()) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val effectId = if (isStick) VibrationEffect.EFFECT_TICK else VibrationEffect.EFFECT_CLICK
                vib.vibrate(VibrationEffect.createPredefined(effectId))
            } else {
                vib.vibrate(VibrationEffect.createOneShot(if (isStick) 10L else 18L, if (isStick) 90 else 150))
            }
            return
        }
        val flag = HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING
        performHapticFeedback(
            if (isStick) HapticFeedbackConstants.CLOCK_TICK else HapticFeedbackConstants.VIRTUAL_KEY,
            flag
        )
    }

    private val idleFill = Color.argb(204, 226, 230, 238)
    private val idleStroke = Color.argb(64, 16, 20, 28)
    private val activeFillColor = Color.argb(245, 183, 196, 255)
    private val idleGlyph = Color.parseColor("#161A22")
    private val activeGlyph = Color.parseColor("#101730")

    private val arcPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val circleFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }
    private val circleStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * density
        color = idleStroke
    }
    private val deadzonePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * density
        color = Color.argb(120, 22, 26, 34)
        pathEffect = DashPathEffect(floatArrayOf(3.5f * density, 4.5f * density), 0f)
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    }
    private val chevronPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        strokeWidth = 2.6f * density
    }

    var showControls: Boolean = true
    var touchScreenMode: Boolean = true
        set(value) {
            if (field == value) return
            field = value
            if (!value && localCursorEnabled) {
                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
            }
            invalidate()
        }
    var trackpadSensitivity: Float = 1.2f
    var localCursorEnabled: Boolean = true
        set(value) {
            if (field == value) return
            field = value
            if (value && !touchScreenMode) {
                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
            }
            invalidate()
        }
    var onGamepadState: ((buttons: Int, lt: Int, rt: Int, lx: Int, ly: Int, rx: Int, ry: Int) -> Unit)? = null
    var onTouchMouse: ((dx: Int, dy: Int) -> Unit)? = null
    var onTouchMouseAbs: ((xNorm: Float, yNorm: Float) -> Unit)? = null
    var onTouchMouseBtn: ((button: Int, pressed: Boolean) -> Unit)? = null
    var onTouchMouseWheel: ((dx: Int, dy: Int) -> Unit)? = null
    var onTouchScreen: ((pointerId: Int, xNorm: Float, yNorm: Float, phase: Int) -> Unit)? = null

    private var leftStickPointerId = -1
    private var leftStickNx = 0f
    private var leftStickNy = 0f

    private var rightStickPointerId = -1
    private var rightStickNx = 0f
    private var rightStickNy = 0f

    private var activeButtons = 0
    private var leftTrigger = 0
    private var rightTrigger = 0
    private val pointerButtons = mutableMapOf<Int, Int>()

    private var activeMousePointerId = -1
    private val activeTouchPointers = mutableSetOf<Int>()
    private val activeTouchCoords = mutableMapOf<Int, Pair<Float, Float>>()

    // Chrome Remote Desktop-style Trackpad gesture state
    private val trackpadPointers = mutableListOf<Int>()
    private val trackpadLastPos = mutableMapOf<Int, Pair<Float, Float>>()
    private var trackpadDownTimeMs = 0L
    private var trackpadMaxPointers = 0
    private var trackpadMoved = false
    private var trackpadTotalDist = 0f
    private var trackpadAccX = 0f
    private var trackpadAccY = 0f
    private var trackpadScrollAccX = 0f
    private var trackpadScrollAccY = 0f
    private var trackpadDraggingLeft = false
    private var trackpadLastTapUpMs = 0L
    private val trackpadSlopPx = 10f * density
    private var localCursorX = 0.5f
    private var localCursorY = 0.5f
    private var trackpadLastMoveMs = 0L
    private var remoteCursorBitmap: Bitmap? = null
    private var remoteCursorHotspotX = 0f
    private var remoteCursorHotspotY = 0f
    private val remoteCursorDstRect = RectF()
    private val cursorBitmapPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private var cursorClickPulseUntilMs = 0L

    fun setCursorShape(width: Int, height: Int, hotspotX: Int, hotspotY: Int, rgba: ByteArray) {
        if (width <= 0 || height <= 0 || width > 128 || height > 128) return
        val expected = width * height * 4
        if (rgba.size < expected) return
        val argb = IntArray(width * height)
        var i = 0
        var p = 0
        while (i < argb.size) {
            val r = rgba[p].toInt() and 0xFF
            val g = rgba[p + 1].toInt() and 0xFF
            val b = rgba[p + 2].toInt() and 0xFF
            val a = rgba[p + 3].toInt() and 0xFF
            argb[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
            i++
            p += 4
        }
        val bmp = Bitmap.createBitmap(argb, width, height, Bitmap.Config.ARGB_8888)
        val prev = remoteCursorBitmap
        remoteCursorBitmap = bmp
        remoteCursorHotspotX = hotspotX.coerceIn(0, width - 1).toFloat()
        remoteCursorHotspotY = hotspotY.coerceIn(0, height - 1).toFloat()
        if (prev != null && !prev.isRecycled) {
            prev.recycle()
        }
        if (!touchScreenMode && localCursorEnabled) {
            invalidate()
        }
    }
    private val cursorPulseClearRunnable = Runnable { invalidate() }
    private val cursorArrowPath = Path().apply {
        moveTo(0f, 0f)
        lineTo(0f, 18.5f * density)
        lineTo(4.6f * density, 14.2f * density)
        lineTo(8.1f * density, 21.8f * density)
        lineTo(10.8f * density, 20.5f * density)
        lineTo(7.4f * density, 13.0f * density)
        lineTo(13.6f * density, 13.0f * density)
        close()
    }
    private val cursorHaloPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = Color.argb(105, 107, 138, 255)
    }
    private val cursorShadowPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = Color.argb(95, 0, 0, 0)
    }
    private val cursorFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = Color.WHITE
    }
    private val cursorStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.6f * density
        strokeJoin = Paint.Join.ROUND
        color = Color.parseColor("#0B0E16")
    }

    private fun triggerCursorClickPulse() {
        cursorClickPulseUntilMs = SystemClock.uptimeMillis() + 140L
        removeCallbacks(cursorPulseClearRunnable)
        postDelayed(cursorPulseClearRunnable, 150L)
        invalidate()
    }

    private fun drawLocalCursor(canvas: Canvas) {
        if (touchScreenMode || !localCursorEnabled) return
        val vw = if (videoW > 0f) videoW else width.coerceAtLeast(1).toFloat()
        val vh = if (videoH > 0f) videoH else height.coerceAtLeast(1).toFloat()
        val vl = if (videoW > 0f) videoLeft else 0f
        val vt = if (videoH > 0f) videoTop else 0f
        val cx = vl + localCursorX * vw
        val cy = vt + localCursorY * vh

        val now = SystemClock.uptimeMillis()
        if (trackpadDraggingLeft || now < cursorClickPulseUntilMs) {
            val haloR = if (trackpadDraggingLeft) 13f * density else 16f * density
            cursorHaloPaint.color = if (trackpadDraggingLeft) {
                Color.argb(120, 107, 138, 255)
            } else {
                Color.argb(95, 107, 138, 255)
            }
            canvas.drawCircle(cx, cy, haloR, cursorHaloPaint)
        }

        val bmp = remoteCursorBitmap
        if (bmp != null && !bmp.isRecycled) {
            // Scale host cursor proportionally to Android density while keeping crisp readability
            val targetPx = (24f * density).coerceAtLeast(bmp.width.toFloat() * 0.65f)
            val scale = (targetPx / bmp.width.coerceAtLeast(bmp.height).coerceAtLeast(1).toFloat())
                .coerceIn(0.65f, 1.8f * density)
            val drawW = bmp.width * scale
            val drawH = bmp.height * scale
            val left = cx - remoteCursorHotspotX * scale
            val top = cy - remoteCursorHotspotY * scale
            remoteCursorDstRect.set(left, top, left + drawW, top + drawH)
            canvas.drawBitmap(bmp, null, remoteCursorDstRect, cursorBitmapPaint)
        } else {
            canvas.save()
            canvas.translate(cx + 1.2f * density, cy + 1.6f * density)
            canvas.drawPath(cursorArrowPath, cursorShadowPaint)
            canvas.restore()

            canvas.save()
            canvas.translate(cx, cy)
            canvas.drawPath(cursorArrowPath, cursorFillPaint)
            canvas.drawPath(cursorArrowPath, cursorStrokePaint)
            canvas.restore()
        }
    }

    private val trackpadLongPressRunnable = Runnable {
        if (!touchScreenMode && trackpadPointers.size == 1 && !trackpadMoved && !trackpadDraggingLeft) {
            trackpadDraggingLeft = true
            if (localCursorEnabled) {
                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
                triggerCursorClickPulse()
            }
            onTouchMouseBtn?.invoke(0, true)
            triggerTactileHaptic(isStick = false)
        }
    }

    fun cancelAllActiveInputs() {
        removeCallbacks(trackpadLongPressRunnable)
        removeCallbacks(cursorPulseClearRunnable)
        for (pid in activeTouchPointers.toList()) {
            val coords = activeTouchCoords.remove(pid) ?: (0.5f to 0.5f)
            onTouchScreen?.invoke(pid, coords.first, coords.second, 3)
        }
        activeTouchPointers.clear()
        activeTouchCoords.clear()
        if (trackpadDraggingLeft) {
            trackpadDraggingLeft = false
            onTouchMouseBtn?.invoke(0, false)
        }
        if (activeMousePointerId != -1) {
            activeMousePointerId = -1
            onTouchMouseBtn?.invoke(0, false)
        }
        trackpadPointers.clear()
        trackpadLastPos.clear()
        trackpadMaxPointers = 0
        trackpadMoved = false
        trackpadTotalDist = 0f
        trackpadAccX = 0f
        trackpadAccY = 0f
        trackpadScrollAccX = 0f
        trackpadScrollAccY = 0f
    }

    private var videoLeft = 0f
    private var videoTop = 0f
    private var videoW = 0f
    private var videoH = 0f

    // Last emitted gamepad state for deduplication + stick move coalescing
    private var lastSentButtons = 0
    private var lastSentLt = 0
    private var lastSentRt = 0
    private var lastSentLx = 0
    private var lastSentLy = 0
    private var lastSentRx = 0
    private var lastSentRy = 0
    private var lastStickEmitMs = 0L

    // Safety re-emit runnable when stick returns to neutral so UDP loss can never leave a stick stuck
    private val neutralReEmitRunnable = Runnable { emitGamepad(force = true) }

    fun setVideoBounds(left: Float, top: Float, w: Float, h: Float) {
        videoLeft = left
        videoTop = top
        videoW = w
        videoH = h
        if (!touchScreenMode && localCursorEnabled) {
            invalidate()
        }
    }

    private fun toVideoNorm(px: Float, py: Float): Pair<Float, Float> {
        val vw = if (videoW > 0f) videoW else width.coerceAtLeast(1).toFloat()
        val vh = if (videoH > 0f) videoH else height.coerceAtLeast(1).toFloat()
        val vl = if (videoW > 0f) videoLeft else 0f
        val vt = if (videoH > 0f) videoTop else 0f
        return ((px - vl) / vw).coerceIn(0f, 1f) to ((py - vt) / vh).coerceIn(0f, 1f)
    }

    /** Exact SVG-arc geometry converted to Android Canvas center/radius/angles */
    private data class ShoulderArcSpec(
        val label: String,
        val mask: Int, // -1 = LT, -2 = RT, 0x0100 = LB, 0x0200 = RB
        val cx: Float,
        val cy: Float,
        val radius: Float,
        val startDeg: Float,
        val sweepDeg: Float,
        val strokeWidth: Float,
        val textX: Float,
        val textY: Float
    )

    private fun buildShoulderArc(
        label: String,
        mask: Int,
        boxLeft: Float,
        boxTop: Float,
        scale: Float,
        x1: Float,
        y1: Float,
        x2: Float,
        y2: Float,
        rSvg: Float,
        sweepFlag: Int,
        tx: Float,
        ty: Float
    ): ShoulderArcSpec {
        val sx1 = boxLeft + x1 * scale
        val sy1 = boxTop + y1 * scale
        val sx2 = boxLeft + x2 * scale
        val sy2 = boxTop + y2 * scale
        val r = rSvg * scale

        val mx = (sx1 + sx2) * 0.5f
        val my = (sy1 + sy2) * 0.5f
        val dx = sx2 - sx1
        val dy = sy2 - sy1
        val d = hypot(dx, dy).coerceAtLeast(0.001f)
        val h = sqrt((r * r - (d * 0.5f) * (d * 0.5f)).coerceAtLeast(0f))
        // Normal vector pointing to the circle center matching SVG sweepFlag (1 = CW, 0 = CCW)
        val nx = -dy / d
        val ny = dx / d
        val sign = if (sweepFlag == 1) 1f else -1f
        val cx = mx + sign * nx * h
        val cy = my + sign * ny * h

        val a1 = (atan2(sy1 - cy, sx1 - cx) * 180.0 / PI).toFloat()
        val a2 = (atan2(sy2 - cy, sx2 - cx) * 180.0 / PI).toFloat()
        var sweep = a2 - a1
        if (sweepFlag == 1 && sweep < 0f) sweep += 360f
        if (sweepFlag == 0 && sweep > 0f) sweep -= 360f

        return ShoulderArcSpec(
            label = label,
            mask = mask,
            cx = cx,
            cy = cy,
            radius = r,
            startDeg = a1,
            sweepDeg = sweep,
            strokeWidth = 31f * scale,
            textX = boxLeft + tx * scale,
            textY = boxTop + ty * scale
        )
    }

    private data class LayoutMetrics(
        val clusterSize: Float,
        val leftCx: Float,
        val leftCy: Float,
        val rightCx: Float,
        val rightCy: Float,
        val arcRadius: Float,
        val arcStroke: Float,
        val stickBaseR: Float,
        val stickDeadzoneR: Float,
        val stickKnobR: Float,
        val stickMaxTravel: Float,
        val l3x: Float,
        val l3y: Float,
        val r3x: Float,
        val r3y: Float,
        val l3r: Float,
        val shoulders: List<ShoulderArcSpec>,
        val viewRect: RectF,
        val guideCx: Float,
        val guideCy: Float,
        val guideR: Float,
        val menuRect: RectF
    )

    private fun metrics(): LayoutMetrics {
        val w = width.toFloat().coerceAtLeast(1f)
        val h = height.toFloat().coerceAtLeast(1f)
        val clusterSize = (h * 0.56f).coerceAtMost(w * 0.34f)
        val scale = clusterSize / 240f
        val bottomPad = h * 0.07f
        val sidePad = w * 0.055f

        val leftClusterLeft = sidePad
        val leftClusterTop = h - bottomPad - clusterSize
        val leftCx = leftClusterLeft + clusterSize * 0.5f
        val leftCy = leftClusterTop + clusterSize * 0.5f

        val rightClusterRight = w - sidePad
        val rightClusterLeft = rightClusterRight - clusterSize
        val rightClusterTop = leftClusterTop
        val rightCx = rightClusterLeft + clusterSize * 0.5f
        val rightCy = leftCy

        val arcRadius = 92f * scale
        val arcStroke = 33f * scale
        val stickBaseR = 61f * scale
        val stickDeadzoneR = 49f * scale
        val stickKnobR = 34f * scale
        val stickMaxTravel = 25f * scale

        val l3r = (clusterSize * 0.092f).coerceAtLeast(17f * density)
        val l3x = leftCx + clusterSize * 0.54f
        val l3y = leftCy + clusterSize * 0.38f
        val r3x = rightCx - clusterSize * 0.54f
        val r3y = rightCy + clusterSize * 0.38f

        // Exact sweeping curved LT/LB and RB/RT shoulder arcs from VirtualGamepadOverlay.tsx
        val shBoxW = clusterSize * 0.86f
        val shScale = shBoxW / 200f
        val leftShLeft = leftClusterLeft + clusterSize * 0.44f
        val leftShTop = leftClusterTop - clusterSize * 0.45f
        val rightShLeft = rightClusterRight - clusterSize * 0.44f - shBoxW
        val rightShTop = rightClusterTop - clusterSize * 0.45f

        val shoulders = listOf(
            buildShoulderArc("LT", -1, leftShLeft, leftShTop, shScale, 22f, 24f, 78f, 39f, 150f, 1, 51f, 29f),
            buildShoulderArc("LB", 0x0100, leftShLeft, leftShTop, shScale, 112f, 62f, 146f, 94f, 150f, 1, 130f, 77f),
            buildShoulderArc("RT", -2, rightShLeft, rightShTop, shScale, 178f, 24f, 122f, 39f, 150f, 0, 149f, 29f),
            buildShoulderArc("RB", 0x0200, rightShLeft, rightShTop, shScale, 88f, 62f, 54f, 94f, 150f, 0, 70f, 77f)
        )

        // Center-bottom system buttons: VIEW / GUIDE / MENU
        val sysY = h - h * 0.065f - 18f * density
        val guideCx = w * 0.5f
        val guideR = 18f * density
        val sysW = 40f * density
        val sysH = 32f * density
        val gap = 10f * density
        val viewRect = RectF(guideCx - guideR - gap - sysW, sysY - sysH / 2f, guideCx - guideR - gap, sysY + sysH / 2f)
        val menuRect = RectF(guideCx + guideR + gap, sysY - sysH / 2f, guideCx + guideR + gap + sysW, sysY + sysH / 2f)

        return LayoutMetrics(
            clusterSize, leftCx, leftCy, rightCx, rightCy,
            arcRadius, arcStroke, stickBaseR, stickDeadzoneR, stickKnobR, stickMaxTravel,
            l3x, l3y, r3x, r3y, l3r,
            shoulders,
            viewRect, guideCx, sysY, guideR, menuRect
        )
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        if (showControls) {
            val m = metrics()
            drawCluster(canvas, m.leftCx, m.leftCy, m, isLeft = true)
            drawCluster(canvas, m.rightCx, m.rightCy, m, isLeft = false)

            // Draw curved LT / LB / RT / RB shoulder arcs
            for (sh in m.shoulders) {
                val pressed = when (sh.mask) {
                    -1 -> leftTrigger > 0
                    -2 -> rightTrigger > 0
                    else -> (activeButtons and sh.mask) != 0
                }
                val oval = RectF(sh.cx - sh.radius, sh.cy - sh.radius, sh.cx + sh.radius, sh.cy + sh.radius)
                // Subtle outer border stroke
                arcPaint.strokeWidth = sh.strokeWidth + 3f * density
                arcPaint.color = idleStroke
                canvas.drawArc(oval, sh.startDeg, sh.sweepDeg, false, arcPaint)
                // Inner curved arc capsule
                arcPaint.strokeWidth = sh.strokeWidth
                arcPaint.color = if (pressed) activeFillColor else idleFill
                canvas.drawArc(oval, sh.startDeg, sh.sweepDeg, false, arcPaint)

                textPaint.color = if (pressed) activeGlyph else idleGlyph
                textPaint.textSize = (sh.strokeWidth * 0.42f).coerceAtLeast(11.5f * density)
                canvas.drawText(sh.label, sh.textX, sh.textY + textPaint.textSize * 0.35f, textPaint)
            }

            drawRoundButton(canvas, m.l3x, m.l3y, m.l3r, "L3", (activeButtons and 0x0040) != 0)
            drawRoundButton(canvas, m.r3x, m.r3y, m.l3r, "R3", (activeButtons and 0x0080) != 0)

            drawViewIconButton(canvas, m.viewRect, (activeButtons and 0x0020) != 0)
            drawGuideIconButton(canvas, m.guideCx, m.guideCy, m.guideR, (activeButtons and 0x0400) != 0)
            drawMenuIconButton(canvas, m.menuRect, (activeButtons and 0x0010) != 0)
        }

        drawLocalCursor(canvas)
    }

    private fun drawCluster(canvas: Canvas, cx: Float, cy: Float, m: LayoutMetrics, isLeft: Boolean) {
        val oval = RectF(cx - m.arcRadius, cy - m.arcRadius, cx + m.arcRadius, cy + m.arcRadius)
        val segments = if (isLeft) {
            listOf(
                Triple(-112f, 0x0001, -90f),
                Triple(-22f, 0x0008, 0f),
                Triple(68f, 0x0002, 90f),
                Triple(158f, 0x0004, 180f)
            )
        } else {
            listOf(
                Triple(-112f, 0x8000, -90f),
                Triple(-22f, 0x2000, 0f),
                Triple(68f, 0x1000, 90f),
                Triple(158f, 0x4000, 180f)
            )
        }
        val labels = listOf("Y", "B", "A", "X")

        segments.forEachIndexed { idx, (startDeg, mask, midDeg) ->
            val pressed = (activeButtons and mask) != 0
            arcPaint.strokeWidth = m.arcStroke + 3f * density
            arcPaint.color = idleStroke
            canvas.drawArc(oval, startDeg, 44f, false, arcPaint)

            arcPaint.strokeWidth = m.arcStroke
            arcPaint.color = if (pressed) activeFillColor else idleFill
            canvas.drawArc(oval, startDeg, 44f, false, arcPaint)

            val rad = midDeg * PI / 180.0
            val lx = cx + (m.arcRadius * cos(rad)).toFloat()
            val ly = cy + (m.arcRadius * sin(rad)).toFloat()
            if (isLeft) {
                chevronPaint.color = if (pressed) activeGlyph else idleGlyph
                drawDirectionalChevron(canvas, lx, ly, midDeg, 5.5f * density)
            } else {
                textPaint.color = if (pressed) activeGlyph else idleGlyph
                textPaint.textSize = (m.arcStroke * 0.48f).coerceAtLeast(13f * density)
                canvas.drawText(labels[idx], lx, ly + textPaint.textSize * 0.35f, textPaint)
            }
        }

        // Analog Stick base + deadzone + cap
        circleFillPaint.color = Color.argb(120, 226, 230, 238)
        canvas.drawCircle(cx, cy, m.stickBaseR, circleFillPaint)
        canvas.drawCircle(cx, cy, m.stickBaseR, circleStrokePaint)
        canvas.drawCircle(cx, cy, m.stickDeadzoneR, deadzonePaint)

        val nx = if (isLeft) leftStickNx else rightStickNx
        val ny = if (isLeft) leftStickNy else rightStickNy
        val stickActive = if (isLeft) leftStickPointerId != -1 else rightStickPointerId != -1
        val kx = cx + nx * m.stickMaxTravel
        val ky = cy + ny * m.stickMaxTravel
        circleFillPaint.color = if (stickActive) activeFillColor else idleFill
        canvas.drawCircle(kx, ky, m.stickKnobR, circleFillPaint)
        canvas.drawCircle(kx, ky, m.stickKnobR, circleStrokePaint)
        textPaint.color = if (stickActive) activeGlyph else idleGlyph
        textPaint.textSize = (m.stickKnobR * 0.44f).coerceAtLeast(11f * density)
        canvas.drawText(if (isLeft) "LS" else "RS", kx, ky + textPaint.textSize * 0.35f, textPaint)
    }

    private fun drawDirectionalChevron(canvas: Canvas, cx: Float, cy: Float, angleDeg: Float, sz: Float) {
        canvas.save()
        canvas.translate(cx, cy)
        canvas.rotate(angleDeg)
        val p = Path().apply {
            moveTo(-sz * 0.45f, -sz)
            lineTo(sz * 0.55f, 0f)
            lineTo(-sz * 0.45f, sz)
        }
        canvas.drawPath(p, chevronPaint)
        canvas.restore()
    }

    private fun drawViewIconButton(canvas: Canvas, rect: RectF, pressed: Boolean) {
        val r = rect.height() / 2f
        circleFillPaint.color = if (pressed) activeFillColor else idleFill
        canvas.drawRoundRect(rect, r, r, circleFillPaint)
        canvas.drawRoundRect(rect, r, r, circleStrokePaint)
        val cx = rect.centerX()
        val cy = rect.centerY()
        val s = 4.2f * density
        val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 1.6f * density
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
            color = if (pressed) activeGlyph else idleGlyph
        }
        canvas.drawRoundRect(RectF(cx - s * 1.15f, cy - s * 0.45f, cx + s * 0.35f, cy + s * 1.05f), 1.5f * density, 1.5f * density, iconPaint)
        val backPath = Path().apply {
            moveTo(cx - s * 0.35f, cy - s * 0.45f)
            lineTo(cx - s * 0.35f, cy - s * 1.05f)
            lineTo(cx + s * 1.15f, cy - s * 1.05f)
            lineTo(cx + s * 1.15f, cy + s * 0.45f)
            lineTo(cx + s * 0.35f, cy + s * 0.45f)
        }
        canvas.drawPath(backPath, iconPaint)
    }

    private fun drawGuideIconButton(canvas: Canvas, cx: Float, cy: Float, radius: Float, pressed: Boolean) {
        circleFillPaint.color = if (pressed) activeFillColor else idleFill
        canvas.drawCircle(cx, cy, radius, circleFillPaint)
        canvas.drawCircle(cx, cy, radius, circleStrokePaint)
        val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 1.6f * density
            strokeCap = Paint.Cap.ROUND
            color = if (pressed) activeGlyph else idleGlyph
        }
        val ringR = 6.2f * density
        canvas.drawCircle(cx, cy, ringR, iconPaint)
        val d = 2.8f * density
        canvas.drawLine(cx - d, cy - d, cx + d, cy + d, iconPaint)
        canvas.drawLine(cx + d, cy - d, cx - d, cy + d, iconPaint)
    }

    private fun drawMenuIconButton(canvas: Canvas, rect: RectF, pressed: Boolean) {
        val r = rect.height() / 2f
        circleFillPaint.color = if (pressed) activeFillColor else idleFill
        canvas.drawRoundRect(rect, r, r, circleFillPaint)
        canvas.drawRoundRect(rect, r, r, circleStrokePaint)
        val cx = rect.centerX()
        val cy = rect.centerY()
        val hw = 5.5f * density
        val dy = 3.4f * density
        val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 1.8f * density
            strokeCap = Paint.Cap.ROUND
            color = if (pressed) activeGlyph else idleGlyph
        }
        canvas.drawLine(cx - hw, cy - dy, cx + hw, cy - dy, iconPaint)
        canvas.drawLine(cx - hw, cy, cx + hw, cy, iconPaint)
        canvas.drawLine(cx - hw, cy + dy, cx + hw, cy + dy, iconPaint)
    }

    private fun drawRoundButton(canvas: Canvas, cx: Float, cy: Float, radius: Float, label: String, pressed: Boolean) {
        circleFillPaint.color = if (pressed) activeFillColor else idleFill
        canvas.drawCircle(cx, cy, radius, circleFillPaint)
        canvas.drawCircle(cx, cy, radius, circleStrokePaint)
        textPaint.color = if (pressed) activeGlyph else idleGlyph
        textPaint.textSize = 11f * density
        canvas.drawText(label, cx, cy + textPaint.textSize * 0.35f, textPaint)
    }

    private fun hitTestShoulderArc(px: Float, py: Float, sh: ShoulderArcSpec): Boolean {
        val dist = hypot(px - sh.cx, py - sh.cy)
        val halfW = sh.strokeWidth * 0.72f
        if (dist < sh.radius - halfW || dist > sh.radius + halfW) return false
        var deg = (atan2(py - sh.cy, px - sh.cx) * 180.0 / PI).toFloat()
        // Normalize angle relative to startDeg in sweep direction
        var rel = deg - sh.startDeg
        while (rel < -180f) rel += 360f
        while (rel > 180f) rel -= 360f
        val pad = 7f
        return if (sh.sweepDeg >= 0f) {
            rel in -pad..(sh.sweepDeg + pad)
        } else {
            rel in (sh.sweepDeg - pad)..pad
        }
    }

    private fun hitTestButton(px: Float, py: Float, m: LayoutMetrics): Int? {
        for (sh in m.shoulders) {
            if (hitTestShoulderArc(px, py, sh)) return sh.mask
        }
        if (m.viewRect.contains(px, py)) return 0x0020
        if (m.menuRect.contains(px, py)) return 0x0010
        if (hypot(px - m.guideCx, py - m.guideCy) <= m.guideR * 1.2f) return 0x0400
        if (hypot(px - m.l3x, py - m.l3y) <= m.l3r * 1.25f) return 0x0040
        if (hypot(px - m.r3x, py - m.r3y) <= m.l3r * 1.25f) return 0x0080

        fun testArcRing(cx: Float, cy: Float, isLeft: Boolean): Int? {
            val dist = hypot(px - cx, py - cy)
            val inner = m.arcRadius - m.arcStroke * 0.62f
            val outer = m.arcRadius + m.arcStroke * 0.65f
            if (dist < inner || dist > outer) return null
            val deg = (atan2(py - cy, px - cx) * 180.0 / PI).toFloat()
            return when {
                deg in -125f..-55f -> if (isLeft) 0x0001 else 0x8000
                deg in -35f..35f -> if (isLeft) 0x0008 else 0x2000
                deg in 55f..125f -> if (isLeft) 0x0002 else 0x1000
                deg >= 145f || deg <= -145f -> if (isLeft) 0x0004 else 0x4000
                else -> null
            }
        }
        testArcRing(m.leftCx, m.leftCy, true)?.let { return it }
        testArcRing(m.rightCx, m.rightCy, false)?.let { return it }
        return null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val idx = event.actionIndex
        val pid = event.getPointerId(idx)
        val px = event.getX(idx)
        val py = event.getY(idx)
        val m = metrics()
        var stickReleased = false

        when (action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val hitMask = if (showControls) hitTestButton(px, py, m) else null
                if (hitMask != null) {
                    pointerButtons[pid] = hitMask
                    if (hitMask == -1) leftTrigger = 255
                    if (hitMask == -2) rightTrigger = 255
                    triggerTactileHaptic(isStick = false)
                } else if (showControls && hypot(px - m.leftCx, py - m.leftCy) <= m.stickBaseR * 1.15f && leftStickPointerId == -1) {
                    leftStickPointerId = pid
                    triggerTactileHaptic(isStick = true)
                    updateStick(px, py, m.leftCx, m.leftCy, m.stickMaxTravel, isLeft = true)
                } else if (showControls && hypot(px - m.rightCx, py - m.rightCy) <= m.stickBaseR * 1.15f && rightStickPointerId == -1) {
                    rightStickPointerId = pid
                    triggerTactileHaptic(isStick = true)
                    updateStick(px, py, m.rightCx, m.rightCy, m.stickMaxTravel, isLeft = false)
                } else if (touchScreenMode) {
                    activeTouchPointers.add(pid)
                    val raw = toVideoNorm(px, py)
                    // Snap initial DOWN near screen edges to exact 0.0 / 1.0 so Windows Shell
                    // edge-swipe gestures (auto-hide taskbar, Start menu, Notification Center) trigger reliably.
                    val sx = when {
                        raw.first <= 0.02f -> 0f
                        raw.first >= 0.98f -> 1f
                        else -> raw.first
                    }
                    val sy = when {
                        raw.second <= 0.035f -> 0f
                        raw.second >= 0.965f -> 1f
                        else -> raw.second
                    }
                    val coords = sx to sy
                    activeTouchCoords[pid] = coords
                    onTouchScreen?.invoke(pid, coords.first, coords.second, 0)
                } else {
                    // Trackpad mode (Chrome Remote Desktop style)
                    val nowMs = SystemClock.uptimeMillis()
                    if (trackpadPointers.isEmpty()) {
                        trackpadDownTimeMs = nowMs
                        trackpadMaxPointers = 1
                        trackpadMoved = false
                        trackpadTotalDist = 0f
                        trackpadAccX = 0f
                        trackpadAccY = 0f
                        trackpadScrollAccX = 0f
                        trackpadScrollAccY = 0f
                        trackpadLastMoveMs = nowMs
                        // Double-tap-and-hold starts left-button drag immediately
                        if (nowMs - trackpadLastTapUpMs < 260L) {
                            trackpadDraggingLeft = true
                            if (localCursorEnabled) {
                                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
                                triggerCursorClickPulse()
                            }
                            onTouchMouseBtn?.invoke(0, true)
                        } else {
                            postDelayed(trackpadLongPressRunnable, 260L)
                        }
                    } else {
                        removeCallbacks(trackpadLongPressRunnable)
                        if (trackpadPointers.size + 1 > trackpadMaxPointers) {
                            trackpadMaxPointers = trackpadPointers.size + 1
                        }
                    }
                    if (!trackpadPointers.contains(pid)) {
                        trackpadPointers.add(pid)
                    }
                    trackpadLastPos[pid] = px to py
                }
            }

            MotionEvent.ACTION_MOVE -> {
                var tpMovedCount = 0
                var tpDx = 0f
                var tpDy = 0f
                for (i in 0 until event.pointerCount) {
                    val mpid = event.getPointerId(i)
                    val mx = event.getX(i)
                    val my = event.getY(i)
                    when {
                        mpid == leftStickPointerId -> updateStick(mx, my, m.leftCx, m.leftCy, m.stickMaxTravel, isLeft = true)
                        mpid == rightStickPointerId -> updateStick(mx, my, m.rightCx, m.rightCy, m.stickMaxTravel, isLeft = false)
                        activeTouchPointers.contains(mpid) -> {
                            val coords = toVideoNorm(mx, my)
                            activeTouchCoords[mpid] = coords
                            onTouchScreen?.invoke(mpid, coords.first, coords.second, 1)
                        }
                        trackpadPointers.contains(mpid) -> {
                            val prev = trackpadLastPos[mpid]
                            if (prev != null) {
                                tpDx += (mx - prev.first)
                                tpDy += (my - prev.second)
                                tpMovedCount++
                            }
                            trackpadLastPos[mpid] = mx to my
                        }
                    }
                }
                if (!touchScreenMode && tpMovedCount > 0) {
                    val avgDx = tpDx / tpMovedCount
                    val avgDy = tpDy / tpMovedCount
                    val dist = hypot(avgDx, avgDy)
                    trackpadTotalDist += dist
                    if (trackpadTotalDist > trackpadSlopPx) {
                        trackpadMoved = true
                        removeCallbacks(trackpadLongPressRunnable)
                    }
                    if (trackpadPointers.size >= 2) {
                        // Two-finger smooth scroll (natural scrolling like Chrome Remote Desktop)
                        trackpadScrollAccX += avgDx * 2.2f
                        trackpadScrollAccY += avgDy * 2.2f
                        val sx = trackpadScrollAccX.toInt()
                        val sy = trackpadScrollAccY.toInt()
                        if (sx != 0 || sy != 0) {
                            trackpadScrollAccX -= sx
                            trackpadScrollAccY -= sy
                            onTouchMouseWheel?.invoke(sx, sy)
                        }
                    } else if (trackpadPointers.size == 1) {
                        // Chrome Remote Desktop-style velocity-based power-curve mouse acceleration:
                        // normalized by dt_ms & screen density so 60Hz/90Hz/120Hz/240Hz feel identical.
                        // Slow drags stay ultra-precise (~0.65x); fast flicks smoothly ramp up to ~3.2x.
                        val nowMoveMs = SystemClock.uptimeMillis()
                        val dtMs = if (trackpadLastMoveMs > 0L) {
                            (nowMoveMs - trackpadLastMoveMs).coerceIn(4L, 50L).toFloat()
                        } else {
                            16f
                        }
                        trackpadLastMoveMs = nowMoveMs
                        val velDpPerMs = (dist / dtMs) / density.coerceAtLeast(1f)
                        val crdAccel = (0.65f + 1.15f * velDpPerMs.pow(0.78f)).coerceIn(0.65f, 3.2f)
                        val sens = trackpadSensitivity.coerceIn(0.4f, 3.0f)
                        if (localCursorEnabled) {
                            val vw = if (videoW > 0f) videoW else width.coerceAtLeast(1).toFloat()
                            val vh = if (videoH > 0f) videoH else height.coerceAtLeast(1).toFloat()
                            val nx = (localCursorX + (avgDx * sens * crdAccel) / vw).coerceIn(0f, 1f)
                            val ny = (localCursorY + (avgDy * sens * crdAccel) / vh).coerceIn(0f, 1f)
                            if (nx != localCursorX || ny != localCursorY) {
                                localCursorX = nx
                                localCursorY = ny
                                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
                                invalidate()
                            }
                        } else {
                            val speed = 1.15f * sens * crdAccel
                            trackpadAccX += avgDx * speed
                            trackpadAccY += avgDy * speed
                            val dxInt = trackpadAccX.toInt()
                            val dyInt = trackpadAccY.toInt()
                            if (dxInt != 0 || dyInt != 0) {
                                trackpadAccX -= dxInt
                                trackpadAccY -= dyInt
                                onTouchMouse?.invoke(dxInt, dyInt)
                            }
                        }
                    }
                }
            }

            MotionEvent.ACTION_POINTER_UP -> {
                if (pid == leftStickPointerId) {
                    leftStickPointerId = -1
                    leftStickNx = 0f
                    leftStickNy = 0f
                    stickReleased = true
                }
                if (pid == rightStickPointerId) {
                    rightStickPointerId = -1
                    rightStickNx = 0f
                    rightStickNy = 0f
                    stickReleased = true
                }
                when (pointerButtons.remove(pid)) {
                    -1 -> leftTrigger = 0
                    -2 -> rightTrigger = 0
                }
                if (activeTouchPointers.remove(pid)) {
                    val coords = toVideoNorm(px, py)
                    activeTouchCoords.remove(pid)
                    onTouchScreen?.invoke(pid, coords.first, coords.second, 2)
                }
                if (trackpadPointers.remove(pid)) {
                    trackpadLastPos.remove(pid)
                    removeCallbacks(trackpadLongPressRunnable)
                }
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                // All fingers lifted or gesture cancelled: unconditionally reset ALL sticks & buttons
                if (leftStickPointerId != -1 || rightStickPointerId != -1 || leftStickNx != 0f || leftStickNy != 0f || rightStickNx != 0f || rightStickNy != 0f) {
                    stickReleased = true
                }
                leftStickPointerId = -1
                leftStickNx = 0f
                leftStickNy = 0f
                rightStickPointerId = -1
                rightStickNx = 0f
                rightStickNy = 0f
                pointerButtons.clear()
                leftTrigger = 0
                rightTrigger = 0

                val phase = if (action == MotionEvent.ACTION_CANCEL) 3 else 2
                if (activeTouchPointers.remove(pid)) {
                    val coords = toVideoNorm(px, py)
                    activeTouchCoords.remove(pid)
                    onTouchScreen?.invoke(pid, coords.first, coords.second, phase)
                }
                // Flush UP/CANCEL for every remaining pointer so Windows never leaks a stuck touch slot
                for (remPid in activeTouchPointers.toList()) {
                    val coords = activeTouchCoords.remove(remPid) ?: (0.5f to 0.5f)
                    onTouchScreen?.invoke(remPid, coords.first, coords.second, 3)
                }
                activeTouchPointers.clear()
                activeTouchCoords.clear()

                removeCallbacks(trackpadLongPressRunnable)
                if (!touchScreenMode) {
                    val nowMs = SystemClock.uptimeMillis()
                    val elapsed = nowMs - trackpadDownTimeMs
                    if (trackpadDraggingLeft) {
                        trackpadDraggingLeft = false
                        onTouchMouseBtn?.invoke(0, false)
                    } else if (action != MotionEvent.ACTION_CANCEL && !trackpadMoved) {
                        if (trackpadMaxPointers == 2 && elapsed < 280L) {
                            // Two-finger tap -> right click
                            if (localCursorEnabled) {
                                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
                                triggerCursorClickPulse()
                            }
                            onTouchMouseBtn?.invoke(1, true)
                            onTouchMouseBtn?.invoke(1, false)
                        } else if (trackpadMaxPointers == 1 && elapsed < 220L) {
                            // Single-finger tap -> left click
                            if (localCursorEnabled) {
                                onTouchMouseAbs?.invoke(localCursorX, localCursorY)
                                triggerCursorClickPulse()
                            }
                            onTouchMouseBtn?.invoke(0, true)
                            onTouchMouseBtn?.invoke(0, false)
                            trackpadLastTapUpMs = nowMs
                        }
                    }
                    trackpadPointers.clear()
                    trackpadLastPos.clear()
                    trackpadMaxPointers = 0
                    trackpadMoved = false
                    trackpadTotalDist = 0f
                }
            }
        }

        activeButtons = pointerButtons.values.filter { it > 0 }.fold(0) { acc, mask -> acc or mask }
        val isMove = action == MotionEvent.ACTION_MOVE
        emitGamepad(force = !isMove || stickReleased)
        if (stickReleased) {
            removeCallbacks(neutralReEmitRunnable)
            postDelayed(neutralReEmitRunnable, 30L)
        }
        invalidate()
        return true
    }

    private fun updateStick(px: Float, py: Float, cx: Float, cy: Float, maxTravel: Float, isLeft: Boolean) {
        val dx = px - cx
        val dy = py - cy
        val dist = hypot(dx, dy).coerceAtLeast(0.001f)
        val clamped = dist.coerceAtMost(maxTravel)
        val nx = (dx / dist) * (clamped / maxTravel)
        val ny = (dy / dist) * (clamped / maxTravel)
        if (isLeft) {
            leftStickNx = nx.coerceIn(-1f, 1f)
            leftStickNy = ny.coerceIn(-1f, 1f)
        } else {
            rightStickNx = nx.coerceIn(-1f, 1f)
            rightStickNy = ny.coerceIn(-1f, 1f)
        }
    }

    private fun emitGamepad(force: Boolean = false) {
        val lx = (leftStickNx * 32767f).toInt().coerceIn(-32768, 32767)
        val ly = (-leftStickNy * 32767f).toInt().coerceIn(-32768, 32767)
        val rx = (rightStickNx * 32767f).toInt().coerceIn(-32768, 32767)
        val ry = (-rightStickNy * 32767f).toInt().coerceIn(-32768, 32767)

        val buttonsChanged = activeButtons != lastSentButtons ||
            leftTrigger != lastSentLt ||
            rightTrigger != lastSentRt
        val sticksChanged = lx != lastSentLx || ly != lastSentLy || rx != lastSentRx || ry != lastSentRy

        if (!force && !buttonsChanged && !sticksChanged) return
        if (!force && !buttonsChanged) {
            val now = android.os.SystemClock.uptimeMillis()
            if (now - lastStickEmitMs < 8L) return
            lastStickEmitMs = now
        }

        lastSentButtons = activeButtons
        lastSentLt = leftTrigger
        lastSentRt = rightTrigger
        lastSentLx = lx
        lastSentLy = ly
        lastSentRx = rx
        lastSentRy = ry
        onGamepadState?.invoke(activeButtons, leftTrigger, rightTrigger, lx, ly, rx, ry)
    }
}
