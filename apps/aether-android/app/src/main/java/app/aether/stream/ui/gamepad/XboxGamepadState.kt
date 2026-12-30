package app.aether.stream.ui.gamepad

import androidx.compose.runtime.Immutable

/**
 * Chuẩn bitmask XInput tương thích Moonlight / Sunshine / ViGEmBus.
 */
enum class XboxButton(val bitmask: Int) {
    DPAD_UP(0x0001),
    DPAD_DOWN(0x0002),
    DPAD_LEFT(0x0004),
    DPAD_RIGHT(0x0008),
    MENU(0x0010),      // Start
    VIEW(0x0020),      // Back / Select
    L3(0x0040),        // Left Thumb Click
    R3(0x0080),        // Right Thumb Click
    LB(0x0100),
    RB(0x0200),
    GUIDE(0x0400),     // Xbox Home
    A(0x1000),
    B(0x2000),
    X(0x4000),
    Y(0x8000),
}

@Immutable
data class StickAxis(
    val x: Float = 0f, // -1f..1f
    val y: Float = 0f, // -1f..1f (dương hướng lên theo chuẩn XInput)
) {
    fun toShortX(): Short = (x.coerceIn(-1f, 1f) * Short.MAX_VALUE).toInt().toShort()
    fun toShortY(): Short = (y.coerceIn(-1f, 1f) * Short.MAX_VALUE).toInt().toShort()
}

@Immutable
data class XboxGamepadState(
    val pressedButtons: Set<XboxButton> = emptySet(),
    val leftStick: StickAxis = StickAxis(),
    val rightStick: StickAxis = StickAxis(),
    val leftTrigger: Float = 0f,  // 0f..1f -> 0..255
    val rightTrigger: Float = 0f, // 0f..1f -> 0..255
) {
    val buttonBitmask: Int
        get() = pressedButtons.fold(0) { acc, btn -> acc or btn.bitmask }

    val leftTriggerByte: UByte
        get() = (leftTrigger.coerceIn(0f, 1f) * 255f).toInt().toUByte()

    val rightTriggerByte: UByte
        get() = (rightTrigger.coerceIn(0f, 1f) * 255f).toInt().toUByte()
}
