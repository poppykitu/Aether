package app.aether.stream.ui.gamepad

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Lớp phủ tay cầm Xbox đầy đủ 17 phím tối ưu cho Stream Game Android.
 * Đặt Composable này đè lên SurfaceView phát video stream.
 */
@Composable
fun XboxGamepadOverlay(
    onStateChange: (XboxGamepadState) -> Unit,
    modifier: Modifier = Modifier,
    overlayAlpha: Float = 0.80f,
) {
    var state by remember { mutableStateOf(XboxGamepadState()) }

    fun updateState(transform: (XboxGamepadState) -> XboxGamepadState) {
        val next = transform(state)
        if (next != state) {
            state = next
            onStateChange(next)
        }
    }

    fun setButton(button: XboxButton, pressed: Boolean) = updateState { current ->
        val updated = if (pressed) current.pressedButtons + button else current.pressedButtons - button
        current.copy(pressedButtons = updated)
    }

    val leftArcs = remember {
        listOf(
            RadialArcButton(XboxButton.DPAD_UP, "▲", -90f, Color(0xFF94A3B8)),
            RadialArcButton(XboxButton.DPAD_RIGHT, "▶", 0f, Color(0xFF94A3B8)),
            RadialArcButton(XboxButton.DPAD_DOWN, "▼", 90f, Color(0xFF94A3B8)),
            RadialArcButton(XboxButton.DPAD_LEFT, "◀", 180f, Color(0xFF94A3B8)),
        )
    }

    val rightArcs = remember {
        listOf(
            RadialArcButton(XboxButton.Y, "Y", -90f, Color(0xFFF59E0B)),
            RadialArcButton(XboxButton.B, "B", 0f, Color(0xFFEF4444)),
            RadialArcButton(XboxButton.A, "A", 90f, Color(0xFF10B981)),
            RadialArcButton(XboxButton.X, "X", 180f, Color(0xFF3B82F6)),
        )
    }

    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    val safeInsets = WindowInsets.safeDrawing
    val symmetricHorizontalPadding = with(density) {
        maxOf(
            safeInsets.getLeft(this, layoutDirection),
            safeInsets.getRight(this, layoutDirection),
        ).toDp()
    }
    val topSafePadding = with(density) { safeInsets.getTop(this).toDp() }
    val bottomSafePadding = with(density) { safeInsets.getBottom(this).toDp() }

    Box(
        modifier = modifier
            .fillMaxSize()
            .padding(
                start = symmetricHorizontalPadding,
                end = symmetricHorizontalPadding,
                top = topSafePadding,
                bottom = bottomSafePadding,
            )
    ) {
        // 1. Cụm cò Trái dạng viên thuốc chia đôi béo nghiêng 60° (LT trên-ngoài, LB dưới-trong)
        SplitPillShoulderCluster(
            firstLabel = "LT",
            firstPressed = state.leftTrigger > 0f,
            firstToggleMode = false,
            onFirstPressChange = { pressed ->
                updateState { it.copy(leftTrigger = if (pressed) 1f else 0f) }
            },
            secondLabel = "LB",
            secondPressed = XboxButton.LB in state.pressedButtons,
            secondToggleMode = false,
            onSecondPressChange = { setButton(XboxButton.LB, it) },
            rotationDegrees = 60f,
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(start = 88.dp, top = 4.dp)
                .alpha(overlayAlpha),
        )

        // 2. Cụm cò Phải dạng viên thuốc chia đôi béo nghiêng 60° (RB dưới-trong, RT trên-ngoài)
        SplitPillShoulderCluster(
            firstLabel = "RB",
            firstPressed = XboxButton.RB in state.pressedButtons,
            firstToggleMode = false,
            onFirstPressChange = { setButton(XboxButton.RB, it) },
            secondLabel = "RT",
            secondPressed = state.rightTrigger > 0f,
            secondToggleMode = false,
            onSecondPressChange = { pressed ->
                updateState { it.copy(rightTrigger = if (pressed) 1f else 0f) }
            },
            rotationDegrees = -60f,
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(end = 88.dp, top = 4.dp)
                .alpha(overlayAlpha),
        )

        // 3. Thanh nút hệ thống (View · Guide · Menu)
        Row(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 18.dp)
                .alpha(overlayAlpha * 0.9f),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GamepadHoldButton(
                label = "VIEW",
                pressed = XboxButton.VIEW in state.pressedButtons,
                width = 48.dp,
                height = 32.dp,
                cornerRadius = 16.dp,
                iconContent = { tint -> XboxViewIcon(tint) },
                onPressChange = { setButton(XboxButton.VIEW, it) },
            )
            GamepadHoldButton(
                label = "X",
                pressed = XboxButton.GUIDE in state.pressedButtons,
                width = 36.dp,
                height = 36.dp,
                cornerRadius = 18.dp,
                iconContent = { tint -> XboxGuideIcon(tint) },
                onPressChange = { setButton(XboxButton.GUIDE, it) },
            )
            GamepadHoldButton(
                label = "MENU",
                pressed = XboxButton.MENU in state.pressedButtons,
                width = 48.dp,
                height = 32.dp,
                cornerRadius = 16.dp,
                iconContent = { tint -> XboxMenuIcon(tint) },
                onPressChange = { setButton(XboxButton.MENU, it) },
            )
        }

        // 4. Cụm vòng cung Trái: Left Analog + D-Pad + L3
        Row(
            modifier = Modifier
                .align(Alignment.BottomStart)
                .padding(start = 28.dp, bottom = 22.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            RadialStickCluster(
                stickLabel = "LS",
                stickClickButton = XboxButton.L3,
                arcs = leftArcs,
                pressedButtons = state.pressedButtons,
                stickAxis = state.leftStick,
                onStickChange = { axis -> updateState { it.copy(leftStick = axis) } },
                onButtonChange = ::setButton,
                overlayAlpha = overlayAlpha,
            )
            GamepadHoldButton(
                label = "L3",
                pressed = XboxButton.L3 in state.pressedButtons,
                width = 40.dp,
                height = 40.dp,
                cornerRadius = 20.dp,
                modifier = Modifier
                    .padding(bottom = 8.dp)
                    .alpha(overlayAlpha),
                onPressChange = { setButton(XboxButton.L3, it) },
            )
        }

        // 5. Cụm vòng cung Phải: Right Analog + ABXY + R3
        Row(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(end = 28.dp, bottom = 22.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            GamepadHoldButton(
                label = "R3",
                pressed = XboxButton.R3 in state.pressedButtons,
                width = 40.dp,
                height = 40.dp,
                cornerRadius = 20.dp,
                modifier = Modifier
                    .padding(bottom = 8.dp)
                    .alpha(overlayAlpha),
                onPressChange = { setButton(XboxButton.R3, it) },
            )
            RadialStickCluster(
                stickLabel = "RS",
                stickClickButton = XboxButton.R3,
                arcs = rightArcs,
                pressedButtons = state.pressedButtons,
                stickAxis = state.rightStick,
                onStickChange = { axis -> updateState { it.copy(rightStick = axis) } },
                onButtonChange = ::setButton,
                overlayAlpha = overlayAlpha,
            )
        }
    }
}

@Composable
private fun SplitPillShoulderCluster(
    firstLabel: String,
    firstPressed: Boolean,
    firstToggleMode: Boolean,
    onFirstPressChange: (Boolean) -> Unit,
    secondLabel: String,
    secondPressed: Boolean,
    secondToggleMode: Boolean,
    onSecondPressChange: (Boolean) -> Unit,
    rotationDegrees: Float,
    modifier: Modifier = Modifier,
) {
    val pillThickness = 72.dp
    val halfWidth = 52.dp
    val outerRadius = pillThickness / 2
    val innerRadius = 8.dp

    val firstShape = RoundedCornerShape(
        topStart = outerRadius,
        bottomStart = outerRadius,
        topEnd = innerRadius,
        bottomEnd = innerRadius,
    )
    val secondShape = RoundedCornerShape(
        topStart = innerRadius,
        bottomStart = innerRadius,
        topEnd = outerRadius,
        bottomEnd = outerRadius,
    )

    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier.size(144.dp),
    ) {
        Row(
            modifier = Modifier.graphicsLayer { rotationZ = rotationDegrees },
            horizontalArrangement = Arrangement.spacedBy(3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GamepadHoldButton(
                label = firstLabel,
                pressed = firstPressed,
                width = halfWidth,
                height = pillThickness,
                shape = firstShape,
                labelRotationDegrees = -rotationDegrees,
                toggleMode = firstToggleMode,
                onPressChange = onFirstPressChange,
            )
            GamepadHoldButton(
                label = secondLabel,
                pressed = secondPressed,
                width = halfWidth,
                height = pillThickness,
                shape = secondShape,
                labelRotationDegrees = -rotationDegrees,
                toggleMode = secondToggleMode,
                onPressChange = onSecondPressChange,
            )
        }
    }
}

@Composable
private fun GamepadHoldButton(
    label: String,
    pressed: Boolean,
    width: Dp,
    height: Dp,
    onPressChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 12.dp,
    shape: Shape? = null,
    labelRotationDegrees: Float = 0f,
    toggleMode: Boolean = false,
    iconContent: (@Composable (Color) -> Unit)? = null,
) {
    val context = LocalContext.current
    val bgColor = if (pressed) Color(0xEB10B981) else Color(0x3DE2E8F0)
    val borderColor = if (pressed) Color(0xCC6EE7B7) else Color.White.copy(alpha = 0.40f)
    val textColor = if (pressed) Color.White else Color(0xFFF8FAFC)
    val resolvedShape = shape ?: if (width == height && cornerRadius >= width / 2) {
        CircleShape
    } else {
        RoundedCornerShape(cornerRadius)
    }

    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .size(width = width, height = height)
            .clip(resolvedShape)
            .background(bgColor)
            .border(1.dp, borderColor, resolvedShape)
            .pointerInput(toggleMode, pressed) {
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent()
                        if (toggleMode) {
                            if (event.changes.any { it.pressed && !it.previousPressed }) {
                                triggerGamepadHaptic(context, isStick = false)
                                onPressChange(!pressed)
                            }
                        } else {
                            val justPressed = event.changes.any { it.pressed && !it.previousPressed }
                            if (justPressed) {
                                triggerGamepadHaptic(context, isStick = false)
                            }
                            val anyPressed = event.changes.any { it.pressed }
                            onPressChange(anyPressed)
                        }
                        event.changes.forEach { it.consume() }
                    }
                }
            },
    ) {
        if (iconContent != null) {
            iconContent(textColor)
        } else {
            Text(
                text = label,
                color = textColor,
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                modifier = if (labelRotationDegrees != 0f) {
                    Modifier.graphicsLayer { rotationZ = labelRotationDegrees }
                } else {
                    Modifier
                },
            )
        }
    }
}

@Composable
private fun XboxViewIcon(tint: Color) {
    Canvas(modifier = Modifier.size(16.dp)) {
        val stroke = 1.6.dp.toPx()
        val radius = CornerRadius(2.dp.toPx(), 2.dp.toPx())
        val boxW = size.width * 0.62f
        val boxH = size.height * 0.62f

        // Khung sau (dưới-phải)
        val backLeft = size.width - boxW - stroke * 0.5f
        val backTop = size.height - boxH - stroke * 0.5f
        val backPath = Path().apply {
            moveTo(backLeft + boxW * 0.32f, backTop)
            lineTo(backLeft + boxW - 2.dp.toPx(), backTop)
            quadraticTo(backLeft + boxW, backTop, backLeft + boxW, backTop + 2.dp.toPx())
            lineTo(backLeft + boxW, backTop + boxH - 2.dp.toPx())
            quadraticTo(backLeft + boxW, backTop + boxH, backLeft + boxW - 2.dp.toPx(), backTop + boxH)
            lineTo(backLeft + 2.dp.toPx(), backTop + boxH)
            quadraticTo(backLeft, backTop + boxH, backLeft, backTop + boxH - 2.dp.toPx())
            lineTo(backLeft, backTop + boxH * 0.32f)
        }
        drawPath(backPath, color = tint, style = Stroke(width = stroke, cap = StrokeCap.Round))

        // Khung trước (trên-trái)
        drawRoundRect(
            color = tint,
            topLeft = Offset(stroke * 0.5f, stroke * 0.5f),
            size = Size(boxW, boxH),
            cornerRadius = radius,
            style = Stroke(width = stroke),
        )
    }
}

@Composable
private fun XboxGuideIcon(tint: Color) {
    Canvas(modifier = Modifier.size(18.dp)) {
        val stroke = 1.6.dp.toPx()
        val r = (size.minDimension - stroke) / 2f
        val cx = size.width / 2f
        val cy = size.height / 2f

        drawCircle(
            color = tint,
            radius = r,
            center = Offset(cx, cy),
            style = Stroke(width = stroke),
        )

        val d = r * 0.66f
        val arm1 = Path().apply {
            moveTo(cx - d, cy - d * 0.85f)
            quadraticTo(cx, cy - d * 0.1f, cx + d, cy + d * 0.9f)
        }
        val arm2 = Path().apply {
            moveTo(cx + d, cy - d * 0.85f)
            quadraticTo(cx, cy - d * 0.1f, cx - d, cy + d * 0.9f)
        }
        drawPath(arm1, color = tint, style = Stroke(width = stroke * 1.05f, cap = StrokeCap.Round))
        drawPath(arm2, color = tint, style = Stroke(width = stroke * 1.05f, cap = StrokeCap.Round))
    }
}

@Composable
private fun XboxMenuIcon(tint: Color) {
    Canvas(modifier = Modifier.size(16.dp)) {
        val stroke = 1.8.dp.toPx()
        val left = size.width * 0.14f
        val right = size.width * 0.86f
        val ys = listOf(size.height * 0.24f, size.height * 0.50f, size.height * 0.76f)
        ys.forEach { y ->
            drawLine(
                color = tint,
                start = Offset(left, y),
                end = Offset(right, y),
                strokeWidth = stroke,
                cap = StrokeCap.Round,
            )
        }
    }
}

@Preview(
    name = "Xbox Gamepad Overlay (Landscape)",
    widthDp = 860,
    heightDp = 400,
    showBackground = true,
    backgroundColor = 0xFF0B0D14
)
@Composable
fun XboxGamepadOverlayPreview() {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF0B0D14))
    ) {
        XboxGamepadOverlay(onStateChange = {})
    }
}
