package app.aether.stream.ui.gamepad

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

data class RadialArcButton(
    val button: XboxButton,
    val label: String,
    val centerAngleDeg: Float, // -90f (Top), 0f (Right), 90f (Bottom), 180f (Left)
    val accentColor: Color = Color(0xFF10B981),
)

internal fun triggerGamepadHaptic(context: Context, isStick: Boolean) {
    val vib = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    } ?: return
    if (!vib.hasVibrator()) return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val effect = if (isStick) VibrationEffect.EFFECT_TICK else VibrationEffect.EFFECT_CLICK
        vib.vibrate(VibrationEffect.createPredefined(effect))
    } else {
        vib.vibrate(VibrationEffect.createOneShot(if (isStick) 10L else 18L, if (isStick) 90 else 150))
    }
}

/**
 * Cụm điều khiển vòng cung tối ưu màn hình cảm ứng:
 * - Khi nghỉ: vùng chạm cần Analog thu gọn chặt trong tâm (dist <= wellRadius),
 *   chừa khe đệm rõ ràng nên bấm D-Pad / ABXY không bao giờ chọn nhầm cần.
 * - Khi đang kéo cần: vùng kéo nới rộng mượt ra bằng vòng nút ngoài để tăng
 *   độ chính xác xoay/ngắm, đồng thời làm mờ và khóa tạm 4 nút cung tránh chạm nhầm.
 */
@Composable
fun RadialStickCluster(
    stickLabel: String,
    stickClickButton: XboxButton,
    arcs: List<RadialArcButton>,
    pressedButtons: Set<XboxButton>,
    stickAxis: StickAxis,
    onStickChange: (StickAxis) -> Unit,
    onButtonChange: (XboxButton, Boolean) -> Unit,
    modifier: Modifier = Modifier,
    clusterSize: Dp = 184.dp,
    arcThickness: Dp = 32.dp,
    arcGap: Dp = 10.dp,
    arcSweepDeg: Float = 64f,
    overlayAlpha: Float = 0.80f,
    showLabels: Boolean = true,
    enableDoubleTapClick: Boolean = false,
    expandStickZoneOnDrag: Boolean = true,
) {
    val context = LocalContext.current
    val textMeasurer = rememberTextMeasurer()
    var stickPointerId by remember { mutableStateOf<PointerId?>(null) }
    val arcPointers = remember { mutableStateMapOf<PointerId, XboxButton>() }
    var lastTapTimeMs by remember { mutableStateOf(0L) }

    val isExpanded = expandStickZoneOnDrag && stickPointerId != null
    val expandProgress by animateFloatAsState(
        targetValue = if (isExpanded) 1f else 0f,
        animationSpec = tween(durationMillis = 150),
        label = "stickZoneExpand",
    )

    val surfaceColor = Color(0x3DE2E8F0)
    val borderColor = Color.White.copy(alpha = 0.40f)
    val pressedColor = Color(0xEB10B981)
    val pressedBorderColor = Color(0xCC6EE7B7)
    val labelColor = Color(0xFFF8FAFC)
    val labelPressedColor = Color.White
    val wellColor = Color(0x24FFFFFF)
    val wellBorderColor = Color.White.copy(alpha = 0.45f)
    val knobColor = Color(0x61FFFFFF)
    val knobBorderColor = Color.White.copy(alpha = 0.55f)

    Canvas(
        modifier = modifier
            .size(clusterSize)
            .pointerInput(arcs, enableDoubleTapClick, expandStickZoneOnDrag) {
                awaitPointerEventScope {
                    val center = Offset(size.width / 2f, size.height / 2f)
                    val strokePx = arcThickness.toPx()
                    val gapPx = arcGap.toPx()
                    val arcRadius = (minOf(size.width, size.height) / 2f) - strokePx / 2f - 4f
                    val innerArcEdge = arcRadius - strokePx / 2f
                    val outerClusterRadius = arcRadius + strokePx / 2f
                    val wellRadius = (innerArcEdge - gapPx).coerceAtLeast(36f)
                    val knobRadius = wellRadius * 0.54f
                    val innerDeadzone = wellRadius * 0.14f
                    val maxTravel = if (expandStickZoneOnDrag) {
                        outerClusterRadius - knobRadius * 0.85f
                    } else {
                        wellRadius * 0.62f
                    }
                    val effectiveTravel = (maxTravel - innerDeadzone).coerceAtLeast(1f)

                    fun computeStickAxis(dx: Float, dy: Float, dist: Float): StickAxis {
                        if (dist <= innerDeadzone || dist <= 0.1f) return StickAxis()
                        val mag = ((dist - innerDeadzone) / effectiveTravel).coerceIn(0f, 1f)
                        val rad = atan2(dy, dx)
                        return StickAxis(
                            x = cos(rad) * mag,
                            y = -sin(rad) * mag,
                        )
                    }

                    fun resolveArc(angleDeg: Float): RadialArcButton = when {
                        angleDeg >= -135f && angleDeg < -45f -> arcs[0] // Top
                        angleDeg >= -45f && angleDeg < 45f -> arcs[1]   // Right
                        angleDeg >= 45f && angleDeg < 135f -> arcs[2]   // Bottom
                        else -> arcs[3]                                 // Left
                    }

                    while (true) {
                        val event = awaitPointerEvent()
                        event.changes.forEach { change ->
                            val dx = change.position.x - center.x
                            val dy = change.position.y - center.y
                            val dist = hypot(dx, dy)
                            val angleDeg = (atan2(dy, dx) * 180f / PI.toFloat())

                            if (change.pressed && !change.previousPressed) {
                                if (dist <= wellRadius && stickPointerId == null) {
                                    stickPointerId = change.id
                                    triggerGamepadHaptic(context, isStick = true)
                                    if (enableDoubleTapClick) {
                                        val now = System.currentTimeMillis()
                                        if (now - lastTapTimeMs < 280L) {
                                            onButtonChange(stickClickButton, true)
                                            lastTapTimeMs = 0L
                                        } else {
                                            lastTapTimeMs = now
                                        }
                                    }
                                    onStickChange(computeStickAxis(dx, dy, dist))
                                } else if (
                                    !(expandStickZoneOnDrag && stickPointerId != null) &&
                                    dist >= innerArcEdge - 2f &&
                                    dist <= outerClusterRadius + 10f
                                ) {
                                    val hit = resolveArc(angleDeg)
                                    arcPointers[change.id] = hit.button
                                    triggerGamepadHaptic(context, isStick = false)
                                    onButtonChange(hit.button, true)
                                }
                                change.consume()
                            } else if (change.pressed) {
                                if (change.id == stickPointerId) {
                                    onStickChange(computeStickAxis(dx, dy, dist))
                                    change.consume()
                                } else if (arcPointers.containsKey(change.id)) {
                                    val prev = arcPointers[change.id]
                                    if (dist >= innerArcEdge - 4f) {
                                        val next = resolveArc(angleDeg).button
                                        if (next != prev && prev != null) {
                                            onButtonChange(prev, false)
                                            arcPointers[change.id] = next
                                            triggerGamepadHaptic(context, isStick = false)
                                            onButtonChange(next, true)
                                        }
                                    }
                                    change.consume()
                                }
                            } else {
                                if (change.id == stickPointerId) {
                                    stickPointerId = null
                                    onStickChange(StickAxis())
                                    if (enableDoubleTapClick) {
                                        onButtonChange(stickClickButton, false)
                                    }
                                }
                                val releasedBtn = arcPointers.remove(change.id)
                                if (releasedBtn != null && !arcPointers.values.contains(releasedBtn)) {
                                    onButtonChange(releasedBtn, false)
                                }
                            }
                        }
                    }
                }
            }
    ) {
        val center = Offset(size.width / 2f, size.height / 2f)
        val strokePx = arcThickness.toPx()
        val gapPx = arcGap.toPx()
        val arcRadius = (size.minDimension / 2f) - strokePx / 2f - 4f
        val innerArcEdge = arcRadius - strokePx / 2f
        val outerClusterRadius = arcRadius + strokePx / 2f
        val wellRadius = (innerArcEdge - gapPx).coerceAtLeast(36f)
        val knobRadius = wellRadius * 0.54f

        val capHalfAngleDeg = ((strokePx / 2f) / arcRadius) * (180f / PI.toFloat())
        val sweep = (arcSweepDeg - capHalfAngleDeg * 1.85f).coerceAtLeast(8f)
        val arcTopLeft = Offset(center.x - arcRadius, center.y - arcRadius)
        val arcSize = Size(arcRadius * 2f, arcRadius * 2f)

        val arcGroupAlpha = overlayAlpha * (1f - 0.84f * expandProgress)

        arcs.forEach { arc ->
            val isPressed = pressedButtons.contains(arc.button)
            val startAngle = arc.centerAngleDeg - sweep / 2f
            val fillColor = if (isPressed) pressedColor else surfaceColor
            val arcBorderColor = if (isPressed) pressedBorderColor else borderColor
            val borderStrokePx = 1.dp.toPx()

            drawArc(
                color = fillColor.copy(alpha = fillColor.alpha * arcGroupAlpha),
                startAngle = startAngle,
                sweepAngle = sweep,
                useCenter = false,
                topLeft = arcTopLeft,
                size = arcSize,
                style = Stroke(width = strokePx, cap = StrokeCap.Round),
            )

            // Viền sáng mảnh 1.dp ôm sát chu vi cung tròn (giữ nguyên độ trong suốt bên trong)
            val outerR = arcRadius + strokePx / 2f
            val innerR = arcRadius - strokePx / 2f
            val capR = strokePx / 2f
            val bColor = arcBorderColor.copy(alpha = arcBorderColor.alpha * arcGroupAlpha)
            drawArc(
                color = bColor,
                startAngle = startAngle,
                sweepAngle = sweep,
                useCenter = false,
                topLeft = Offset(center.x - outerR, center.y - outerR),
                size = Size(outerR * 2f, outerR * 2f),
                style = Stroke(width = borderStrokePx),
            )
            drawArc(
                color = bColor,
                startAngle = startAngle,
                sweepAngle = sweep,
                useCenter = false,
                topLeft = Offset(center.x - innerR, center.y - innerR),
                size = Size(innerR * 2f, innerR * 2f),
                style = Stroke(width = borderStrokePx),
            )
            val startRad = startAngle * PI.toFloat() / 180f
            val endRad = (startAngle + sweep) * PI.toFloat() / 180f
            val startCapCenter = Offset(center.x + arcRadius * cos(startRad), center.y + arcRadius * sin(startRad))
            val endCapCenter = Offset(center.x + arcRadius * cos(endRad), center.y + arcRadius * sin(endRad))
            drawArc(
                color = bColor,
                startAngle = startAngle,
                sweepAngle = -180f,
                useCenter = false,
                topLeft = Offset(startCapCenter.x - capR, startCapCenter.y - capR),
                size = Size(capR * 2f, capR * 2f),
                style = Stroke(width = borderStrokePx),
            )
            drawArc(
                color = bColor,
                startAngle = startAngle + sweep,
                sweepAngle = 180f,
                useCenter = false,
                topLeft = Offset(endCapCenter.x - capR, endCapCenter.y - capR),
                size = Size(capR * 2f, capR * 2f),
                style = Stroke(width = borderStrokePx),
            )

            if (showLabels) {
                val rad = arc.centerAngleDeg * PI.toFloat() / 180f
                val labelCenter = Offset(
                    x = center.x + arcRadius * cos(rad),
                    y = center.y + arcRadius * sin(rad),
                )
                val layoutResult = textMeasurer.measure(
                    text = arc.label,
                    style = TextStyle(
                        color = (if (isPressed) labelPressedColor else labelColor).copy(alpha = arcGroupAlpha),
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                )
                drawText(
                    textLayoutResult = layoutResult,
                    topLeft = Offset(
                        x = labelCenter.x - layoutResult.size.width / 2f,
                        y = labelCenter.y - layoutResult.size.height / 2f,
                    ),
                )
            }
        }

        if (expandProgress > 0.01f) {
            val dynamicRadius = wellRadius + (outerClusterRadius - wellRadius) * expandProgress
            drawCircle(
                color = pressedColor.copy(alpha = 0.16f * expandProgress * overlayAlpha),
                radius = dynamicRadius,
                center = center,
            )
            drawCircle(
                color = pressedColor.copy(alpha = 0.85f * expandProgress * overlayAlpha),
                radius = dynamicRadius,
                center = center,
                style = Stroke(width = 3f),
            )
        }

        val stickActive = stickPointerId != null || pressedButtons.contains(stickClickButton)
        drawCircle(
            color = wellColor.copy(alpha = wellColor.alpha * overlayAlpha * (1f - 0.65f * expandProgress)),
            radius = wellRadius,
            center = center,
        )
        drawCircle(
            color = wellBorderColor.copy(alpha = wellBorderColor.alpha * overlayAlpha * (1f - 0.65f * expandProgress)),
            radius = wellRadius,
            center = center,
            style = Stroke(width = 1.dp.toPx()),
        )

        val maxKnobOffset = if (expandStickZoneOnDrag) {
            (wellRadius * 0.34f) + ((outerClusterRadius - knobRadius - 4f) - (wellRadius * 0.34f)) * expandProgress
        } else {
            wellRadius * 0.34f
        }
        val knobOffset = Offset(
            x = center.x + stickAxis.x * maxKnobOffset,
            y = center.y - stickAxis.y * maxKnobOffset,
        )
        val activeKnobColor = if (stickActive) pressedColor else knobColor
        val activeKnobBorder = if (stickActive) pressedBorderColor else knobBorderColor
        drawCircle(
            color = activeKnobColor.copy(alpha = activeKnobColor.alpha * overlayAlpha),
            radius = knobRadius,
            center = knobOffset,
        )
        drawCircle(
            color = activeKnobBorder.copy(alpha = activeKnobBorder.alpha * overlayAlpha),
            radius = knobRadius,
            center = knobOffset,
            style = Stroke(width = 1.dp.toPx()),
        )

        if (showLabels) {
            val stickText = if (pressedButtons.contains(stickClickButton)) stickClickButton.name else stickLabel
            val stickLayout = textMeasurer.measure(
                text = stickText,
                style = TextStyle(
                    color = (if (stickActive) labelPressedColor else labelColor).copy(alpha = overlayAlpha),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                ),
            )
            drawText(
                textLayoutResult = stickLayout,
                topLeft = Offset(
                    x = knobOffset.x - stickLayout.size.width / 2f,
                    y = knobOffset.y - stickLayout.size.height / 2f,
                ),
            )
        }
    }
}
