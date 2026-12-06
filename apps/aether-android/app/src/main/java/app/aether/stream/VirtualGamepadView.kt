package app.aether.stream

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.MotionEvent
import android.view.View
import kotlin.math.hypot

/**
 * Multi-touch Artemis-style on-screen virtual gamepad & touch-to-mouse overlay.
 * Maps directly to XInput bitmasks expected by aether-host ViGEmBus.
 */
class VirtualGamepadView(context: Context) : View(context) {
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(95, 255, 255, 255)
        style = Paint.Style.STROKE
        strokeWidth = 4f
    }
    private val activeFill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(110, 79, 140, 255)
        style = Paint.Style.FILL
    }
    private val knobPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(150, 230, 237, 243)
        style = Paint.Style.FILL
    }
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(190, 230, 237, 243)
        textSize = 34f
        textAlign = Paint.Align.CENTER
    }

    var showControls: Boolean = true
    var touchScreenMode: Boolean = true
    var onGamepadState: ((buttons: Int, lt: Int, rt: Int, lx: Int, ly: Int, rx: Int, ry: Int) -> Unit)? = null
    var onTouchMouse: ((dx: Int, dy: Int) -> Unit)? = null
    var onTouchMouseAbs: ((xNorm: Float, yNorm: Float) -> Unit)? = null
    var onTouchMouseBtn: ((button: Int, pressed: Boolean) -> Unit)? = null
    var onTouchScreen: ((pointerId: Int, xNorm: Float, yNorm: Float, phase: Int) -> Unit)? = null

    private data class BtnZone(val label: String, val mask: Int, val rx: Float, val ry: Float, val radius: Float)

    private var stickPointerId = -1
    private var stickNx = 0f
    private var stickNy = 0f
    private var activeButtons = 0
    private var leftTrigger = 0
    private var rightTrigger = 0
    private val pointerButtons = mutableMapOf<Int, Int>()
    private var activeMousePointerId = -1
    private val activeTouchPointers = mutableSetOf<Int>()
    private var videoLeft = 0f
    private var videoTop = 0f
    private var videoW = 0f
    private var videoH = 0f

    fun setVideoBounds(left: Float, top: Float, w: Float, h: Float) {
        videoLeft = left
        videoTop = top
        videoW = w
        videoH = h
    }

    private fun toVideoNorm(px: Float, py: Float): Pair<Float, Float> {
        val vw = if (videoW > 0f) videoW else width.coerceAtLeast(1).toFloat()
        val vh = if (videoH > 0f) videoH else height.coerceAtLeast(1).toFloat()
        val vl = if (videoW > 0f) videoLeft else 0f
        val vt = if (videoH > 0f) videoTop else 0f
        return ((px - vl) / vw).coerceIn(0f, 1f) to ((py - vt) / vh).coerceIn(0f, 1f)
    }

    private fun zones(): List<BtnZone> {
        val w = width.toFloat().coerceAtLeast(1f)
        val h = height.toFloat().coerceAtLeast(1f)
        val cx = w * 0.84f
        val cy = h * 0.68f
        return listOf(
            BtnZone("A", 0x1000, cx, cy + 82f, 46f),
            BtnZone("B", 0x2000, cx + 82f, cy, 46f),
            BtnZone("X", 0x4000, cx - 82f, cy, 46f),
            BtnZone("Y", 0x8000, cx, cy - 82f, 46f),
            BtnZone("LB", 0x0100, w * 0.12f, h * 0.25f, 48f),
            BtnZone("RB", 0x0200, w * 0.88f, h * 0.25f, 48f),
            BtnZone("BACK", 0x0020, w * 0.42f, h * 0.14f, 40f),
            BtnZone("START", 0x0010, w * 0.58f, h * 0.14f, 40f),
        )
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (!showControls) return
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        // Left thumbstick
        val sx = w * 0.16f
        val sy = h * 0.70f
        val sr = 110f
        canvas.drawCircle(sx, sy, sr, ringPaint)
        canvas.drawCircle(sx + stickNx * sr * 0.65f, sy + stickNy * sr * 0.65f, 42f, knobPaint)

        // Triggers (LT / RT)
        val ltCx = w * 0.12f
        val ltCy = h * 0.40f
        val rtCx = w * 0.88f
        val rtCy = h * 0.40f
        if (leftTrigger > 0) canvas.drawCircle(ltCx, ltCy, 44f, activeFill)
        canvas.drawCircle(ltCx, ltCy, 44f, ringPaint)
        canvas.drawText("LT", ltCx, ltCy + 12f, labelPaint)

        if (rightTrigger > 0) canvas.drawCircle(rtCx, rtCy, 44f, activeFill)
        canvas.drawCircle(rtCx, rtCy, 44f, ringPaint)
        canvas.drawText("RT", rtCx, rtCy + 12f, labelPaint)

        for (z in zones()) {
            if ((activeButtons and z.mask) != 0) {
                canvas.drawCircle(z.rx, z.ry, z.radius, activeFill)
            }
            canvas.drawCircle(z.rx, z.ry, z.radius, ringPaint)
            canvas.drawText(z.label, z.rx, z.ry + 12f, labelPaint)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val idx = event.actionIndex
        val pid = event.getPointerId(idx)
        val px = event.getX(idx)
        val py = event.getY(idx)

        when (action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val z = if (showControls) zones().firstOrNull { hypot(px - it.rx, py - it.ry) <= it.radius * 1.25f } else null
                if (z != null) {
                    pointerButtons[pid] = z.mask
                } else if (showControls && hypot(px - width * 0.12f, py - height * 0.40f) <= 58f) {
                    pointerButtons[pid] = -1 // LT
                    leftTrigger = 255
                } else if (showControls && hypot(px - width * 0.88f, py - height * 0.40f) <= 58f) {
                    pointerButtons[pid] = -2 // RT
                    rightTrigger = 255
                } else if (showControls && hypot(px - width * 0.16f, py - height * 0.70f) <= 150f && stickPointerId == -1) {
                    stickPointerId = pid
                    updateStick(px, py)
                } else if (touchScreenMode) {
                    activeTouchPointers.add(pid)
                    val (xn, yn) = toVideoNorm(px, py)
                    onTouchScreen?.invoke(pid, xn, yn, 0)
                } else if (activeMousePointerId == -1) {
                    activeMousePointerId = pid
                    val (xn, yn) = toVideoNorm(px, py)
                    onTouchMouseAbs?.invoke(xn, yn)
                    onTouchMouseBtn?.invoke(0, true)
                }
            }
            MotionEvent.ACTION_MOVE -> {
                for (i in 0 until event.pointerCount) {
                    val mpid = event.getPointerId(i)
                    val mx = event.getX(i)
                    val my = event.getY(i)
                    if (mpid == stickPointerId) {
                        updateStick(mx, my)
                    } else if (activeTouchPointers.contains(mpid)) {
                        val (xn, yn) = toVideoNorm(mx, my)
                        onTouchScreen?.invoke(mpid, xn, yn, 1)
                    } else if (mpid == activeMousePointerId) {
                        val (xn, yn) = toVideoNorm(mx, my)
                        onTouchMouseAbs?.invoke(xn, yn)
                    }
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> {
                if (pid == stickPointerId) {
                    stickPointerId = -1
                    stickNx = 0f
                    stickNy = 0f
                }
                when (pointerButtons.remove(pid)) {
                    -1 -> leftTrigger = 0
                    -2 -> rightTrigger = 0
                }
                if (activeTouchPointers.remove(pid)) {
                    val (xn, yn) = toVideoNorm(px, py)
                    val phase = if (action == MotionEvent.ACTION_CANCEL) 3 else 2
                    onTouchScreen?.invoke(pid, xn, yn, phase)
                }
                if (pid == activeMousePointerId) {
                    val (xn, yn) = toVideoNorm(px, py)
                    onTouchMouseAbs?.invoke(xn, yn)
                    onTouchMouseBtn?.invoke(0, false)
                    activeMousePointerId = -1
                }
            }
        }

        activeButtons = pointerButtons.values.filter { it > 0 }.fold(0) { acc, m -> acc or m }
        emitGamepad()
        invalidate()
        return true
    }

    private fun updateStick(px: Float, py: Float) {
        val sx = width * 0.16f
        val sy = height * 0.70f
        val sr = 110f
        stickNx = ((px - sx) / sr).coerceIn(-1f, 1f)
        stickNy = ((py - sy) / sr).coerceIn(-1f, 1f)
    }

    private fun emitGamepad() {
        val lx = (stickNx * 32767f).toInt().coerceIn(-32768, 32767)
        val ly = (-stickNy * 32767f).toInt().coerceIn(-32768, 32767)
        onGamepadState?.invoke(activeButtons, leftTrigger, rightTrigger, lx, ly, 0, 0)
    }
}
