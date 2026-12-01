#include "aether_native.h"
#include <windows.h>

static HMODULE g_vigem_dll = nullptr;

extern "C" {

int32_t aether_input_init(void) {
    // Dynamically load ViGEmClient.dll if installed alongside Aether or in System32.
    // Returns 0 even if ViGEmClient.dll is absent so keyboard/mouse SendInput still works.
    if (!g_vigem_dll) {
        g_vigem_dll = LoadLibraryA("ViGEmClient.dll");
    }
    return 0;
}

void aether_input_mouse_rel(int32_t dx, int32_t dy) {
    INPUT in{};
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.dwFlags = MOUSEEVENTF_MOVE;
    SendInput(1, &in, sizeof(INPUT));
}

void aether_input_mouse_abs(uint16_t x_norm, uint16_t y_norm) {
    INPUT in{};
    in.type = INPUT_MOUSE;
    in.mi.dx = x_norm;
    in.mi.dy = y_norm;
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
    SendInput(1, &in, sizeof(INPUT));
}

void aether_input_mouse_button(uint8_t button, bool pressed) {
    INPUT in{};
    in.type = INPUT_MOUSE;
    switch (button) {
        case 0: in.mi.dwFlags = pressed ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP; break;
        case 1: in.mi.dwFlags = pressed ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP; break;
        case 2: in.mi.dwFlags = pressed ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP; break;
        default: return;
    }
    SendInput(1, &in, sizeof(INPUT));
}

void aether_input_mouse_wheel(int16_t delta_x, int16_t delta_y) {
    if (delta_y != 0) {
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = MOUSEEVENTF_WHEEL;
        in.mi.mouseData = static_cast<DWORD>(static_cast<int32_t>(delta_y));
        SendInput(1, &in, sizeof(INPUT));
    }
    if (delta_x != 0) {
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = MOUSEEVENTF_HWHEEL;
        in.mi.mouseData = static_cast<DWORD>(static_cast<int32_t>(delta_x));
        SendInput(1, &in, sizeof(INPUT));
    }
}

void aether_input_key_scancode(uint16_t scancode, bool extended, bool pressed) {
    INPUT in{};
    in.type = INPUT_KEYBOARD;
    in.ki.wScan = scancode;
    in.ki.dwFlags = KEYEVENTF_SCANCODE | (extended ? KEYEVENTF_EXTENDEDKEY : 0) | (pressed ? 0 : KEYEVENTF_KEYUP);
    SendInput(1, &in, sizeof(INPUT));
}

void aether_input_shutdown(void) {
    if (g_vigem_dll) {
        FreeLibrary(g_vigem_dll);
        g_vigem_dll = nullptr;
    }
}

}
