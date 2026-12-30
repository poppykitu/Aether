#include "mac_keymap.hpp"
#include <Carbon/Carbon.h>

AetherPs2Key aether_mac_keycode_to_ps2(uint16_t keycode) {
    switch (keycode) {
        // Letters
        case kVK_ANSI_A: return {0x1E, false};
        case kVK_ANSI_B: return {0x30, false};
        case kVK_ANSI_C: return {0x2E, false};
        case kVK_ANSI_D: return {0x20, false};
        case kVK_ANSI_E: return {0x12, false};
        case kVK_ANSI_F: return {0x21, false};
        case kVK_ANSI_G: return {0x22, false};
        case kVK_ANSI_H: return {0x23, false};
        case kVK_ANSI_I: return {0x17, false};
        case kVK_ANSI_J: return {0x24, false};
        case kVK_ANSI_K: return {0x25, false};
        case kVK_ANSI_L: return {0x26, false};
        case kVK_ANSI_M: return {0x32, false};
        case kVK_ANSI_N: return {0x31, false};
        case kVK_ANSI_O: return {0x18, false};
        case kVK_ANSI_P: return {0x19, false};
        case kVK_ANSI_Q: return {0x10, false};
        case kVK_ANSI_R: return {0x13, false};
        case kVK_ANSI_S: return {0x1F, false};
        case kVK_ANSI_T: return {0x14, false};
        case kVK_ANSI_U: return {0x16, false};
        case kVK_ANSI_V: return {0x2F, false};
        case kVK_ANSI_W: return {0x11, false};
        case kVK_ANSI_X: return {0x2D, false};
        case kVK_ANSI_Y: return {0x15, false};
        case kVK_ANSI_Z: return {0x2C, false};

        // Top-row digits
        case kVK_ANSI_1: return {0x02, false};
        case kVK_ANSI_2: return {0x03, false};
        case kVK_ANSI_3: return {0x04, false};
        case kVK_ANSI_4: return {0x05, false};
        case kVK_ANSI_5: return {0x06, false};
        case kVK_ANSI_6: return {0x07, false};
        case kVK_ANSI_7: return {0x08, false};
        case kVK_ANSI_8: return {0x09, false};
        case kVK_ANSI_9: return {0x0A, false};
        case kVK_ANSI_0: return {0x0B, false};

        // Punctuation & control
        case kVK_Escape:        return {0x01, false};
        case kVK_ANSI_Minus:    return {0x0C, false};
        case kVK_ANSI_Equal:    return {0x0D, false};
        case kVK_Delete:        return {0x0E, false}; // Backspace
        case kVK_Tab:           return {0x0F, false};
        case kVK_ANSI_LeftBracket:  return {0x1A, false};
        case kVK_ANSI_RightBracket: return {0x1B, false};
        case kVK_Return:        return {0x1C, false};
        case kVK_ANSI_Semicolon: return {0x27, false};
        case kVK_ANSI_Quote:    return {0x28, false};
        case kVK_ANSI_Grave:    return {0x29, false};
        case kVK_ANSI_Backslash: return {0x2B, false};
        case kVK_ANSI_Comma:    return {0x33, false};
        case kVK_ANSI_Period:   return {0x34, false};
        case kVK_ANSI_Slash:    return {0x35, false};
        case kVK_Space:         return {0x39, false};

        // Function keys
        case kVK_F1:  return {0x3B, false};
        case kVK_F2:  return {0x3C, false};
        case kVK_F3:  return {0x3D, false};
        case kVK_F4:  return {0x3E, false};
        case kVK_F5:  return {0x3F, false};
        case kVK_F6:  return {0x40, false};
        case kVK_F7:  return {0x41, false};
        case kVK_F8:  return {0x42, false};
        case kVK_F9:  return {0x43, false};
        case kVK_F10: return {0x44, false};
        case kVK_F11: return {0x57, false};
        case kVK_F12: return {0x58, false};

        // Modifiers
        case kVK_Shift:        return {0x2A, false};
        case kVK_RightShift:   return {0x36, false};
        case kVK_Control:      return {0x1D, false};
        case kVK_RightControl: return {0x1D, true};
        case kVK_Option:       return {0x38, false};
        case kVK_RightOption:  return {0x38, true};
        case kVK_Command:      return {0x5B, true}; // Left Win
        case kVK_RightCommand: return {0x5C, true}; // Right Win
        case kVK_CapsLock:     return {0x3A, false};

        // Navigation (extended PS/2)
        case kVK_UpArrow:     return {0x48, true};
        case kVK_DownArrow:   return {0x50, true};
        case kVK_LeftArrow:   return {0x4B, true};
        case kVK_RightArrow:  return {0x4D, true};
        case kVK_Home:        return {0x47, true};
        case kVK_End:         return {0x4F, true};
        case kVK_PageUp:      return {0x49, true};
        case kVK_PageDown:    return {0x51, true};
        case kVK_ForwardDelete: return {0x53, true};
        case kVK_Help:        return {0x52, true}; // Insert

        // Numpad
        case kVK_ANSI_Keypad0: return {0x52, false};
        case kVK_ANSI_Keypad1: return {0x4F, false};
        case kVK_ANSI_Keypad2: return {0x50, false};
        case kVK_ANSI_Keypad3: return {0x51, false};
        case kVK_ANSI_Keypad4: return {0x4B, false};
        case kVK_ANSI_Keypad5: return {0x4C, false};
        case kVK_ANSI_Keypad6: return {0x4D, false};
        case kVK_ANSI_Keypad7: return {0x47, false};
        case kVK_ANSI_Keypad8: return {0x48, false};
        case kVK_ANSI_Keypad9: return {0x49, false};
        case kVK_ANSI_KeypadDecimal:  return {0x53, false};
        case kVK_ANSI_KeypadMultiply: return {0x37, false};
        case kVK_ANSI_KeypadPlus:     return {0x4E, false};
        case kVK_ANSI_KeypadMinus:    return {0x4A, false};
        case kVK_ANSI_KeypadDivide:   return {0x35, true};
        case kVK_ANSI_KeypadEnter:    return {0x1C, true};
        case kVK_ANSI_KeypadClear:    return {0x45, false}; // NumLock

        default:
            return {0, false};
    }
}
