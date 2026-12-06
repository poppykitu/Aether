#include "aether_native.h"
#include <windows.h>
#include <xinput.h>

static HMODULE g_xinput_dll = nullptr;
static bool g_has_target_rect = false;
static RECT g_target_rect{ 0, 0, 1920, 1080 };
typedef DWORD (WINAPI *PFN_XInputGetState)(DWORD, XINPUT_STATE*);
typedef DWORD (WINAPI *PFN_XInputSetState)(DWORD, XINPUT_VIBRATION*);
static PFN_XInputGetState g_xinput_get = nullptr;
static PFN_XInputSetState g_xinput_set = nullptr;

typedef BOOL (WINAPI *PFN_InitializeTouchInjection)(UINT32 maxCount, DWORD dwMode);
typedef BOOL (WINAPI *PFN_InjectTouchInput)(UINT32 count, const POINTER_TOUCH_INFO* contacts);
static PFN_InitializeTouchInjection g_init_touch = nullptr;
static PFN_InjectTouchInput g_inject_touch = nullptr;
static bool g_touch_initialized = false;

struct TouchSlot {
    bool active = false;
    uint32_t pointer_id = 0;
    LONG x = 0;
    LONG y = 0;
    uint8_t phase = 0; // 0=Down, 1=Move, 2=Up, 3=Cancel
};
static TouchSlot g_touch_slots[10]{};

static bool ensure_touch_injection() {
    if (g_touch_initialized) return g_inject_touch != nullptr;
    g_touch_initialized = true;
    HMODULE u32 = GetModuleHandleA("user32.dll");
    if (!u32) u32 = LoadLibraryA("user32.dll");
    if (!u32) return false;
    g_init_touch = reinterpret_cast<PFN_InitializeTouchInjection>(GetProcAddress(u32, "InitializeTouchInjection"));
    g_inject_touch = reinterpret_cast<PFN_InjectTouchInput>(GetProcAddress(u32, "InjectTouchInput"));
    if (g_init_touch && g_inject_touch) {
        if (!g_init_touch(10, TOUCH_FEEDBACK_NONE)) {
            g_inject_touch = nullptr;
            return false;
        }
        return true;
    }
    return false;
}

static void ensure_xinput() {
    if (!g_xinput_dll) {
        g_xinput_dll = LoadLibraryA("xinput1_4.dll");
        if (!g_xinput_dll) g_xinput_dll = LoadLibraryA("xinput9_1_0.dll");
        if (g_xinput_dll) {
            g_xinput_get = reinterpret_cast<PFN_XInputGetState>(GetProcAddress(g_xinput_dll, "XInputGetState"));
            g_xinput_set = reinterpret_cast<PFN_XInputSetState>(GetProcAddress(g_xinput_dll, "XInputSetState"));
        }
    }
}

extern "C" {

int32_t aether_input_init(void) {
    return 0;
}

void aether_input_set_display_rect(int32_t left, int32_t top, int32_t right, int32_t bottom) {
    g_target_rect.left = left;
    g_target_rect.top = top;
    g_target_rect.right = right;
    g_target_rect.bottom = bottom;
    g_has_target_rect = (right > left && bottom > top);
}

void aether_input_reset_display_rect(void) {
    g_has_target_rect = false;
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
    if (g_has_target_rect) {
        int32_t vx0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
        int32_t vy0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
        int32_t vw  = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        int32_t vh  = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if (vw > 0 && vh > 0) {
            int64_t tw = g_target_rect.right - g_target_rect.left;
            int64_t th = g_target_rect.bottom - g_target_rect.top;
            int64_t px = g_target_rect.left + (static_cast<int64_t>(x_norm) * tw) / 65535;
            int64_t py = g_target_rect.top  + (static_cast<int64_t>(y_norm) * th) / 65535;
            in.mi.dx = static_cast<LONG>(((px - vx0) * 65535) / vw);
            in.mi.dy = static_cast<LONG>(((py - vy0) * 65535) / vh);
            in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            SendInput(1, &in, sizeof(INPUT));
            return;
        }
    }
    in.mi.dx = x_norm;
    in.mi.dy = y_norm;
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
    SendInput(1, &in, sizeof(INPUT));
}

void aether_input_touch(uint32_t pointer_id, uint16_t x_norm, uint16_t y_norm, uint8_t phase) {
    if (!ensure_touch_injection()) return;

    LONG px = 0;
    LONG py = 0;
    if (g_has_target_rect) {
        int64_t tw = g_target_rect.right - g_target_rect.left;
        int64_t th = g_target_rect.bottom - g_target_rect.top;
        px = static_cast<LONG>(g_target_rect.left + (static_cast<int64_t>(x_norm) * tw) / 65535);
        py = static_cast<LONG>(g_target_rect.top + (static_cast<int64_t>(y_norm) * th) / 65535);
    } else {
        int32_t sw = GetSystemMetrics(SM_CXSCREEN);
        int32_t sh = GetSystemMetrics(SM_CYSCREEN);
        px = static_cast<LONG>((static_cast<int64_t>(x_norm) * sw) / 65535);
        py = static_cast<LONG>((static_cast<int64_t>(y_norm) * sh) / 65535);
    }

    int slot = -1;
    int free_slot = -1;
    for (int i = 0; i < 10; ++i) {
        if (g_touch_slots[i].active && g_touch_slots[i].pointer_id == pointer_id) {
            slot = i;
            break;
        }
        if (!g_touch_slots[i].active && free_slot == -1) {
            free_slot = i;
        }
    }
    if (slot == -1) {
        if (phase >= 2 || free_slot == -1) return;
        slot = free_slot;
        g_touch_slots[slot].active = true;
        g_touch_slots[slot].pointer_id = pointer_id;
    }
    g_touch_slots[slot].x = px;
    g_touch_slots[slot].y = py;
    g_touch_slots[slot].phase = phase;

    POINTER_TOUCH_INFO contacts[10]{};
    UINT32 count = 0;
    for (int i = 0; i < 10; ++i) {
        if (!g_touch_slots[i].active) continue;
        POINTER_TOUCH_INFO& c = contacts[count];
        c.pointerInfo.pointerType = PT_TOUCH;
        c.pointerInfo.pointerId = static_cast<UINT32>(i);
        c.pointerInfo.ptPixelLocation.x = g_touch_slots[i].x;
        c.pointerInfo.ptPixelLocation.y = g_touch_slots[i].y;
        if (i == slot) {
            if (phase == 0) {
                c.pointerInfo.pointerFlags = POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
            } else if (phase == 1) {
                c.pointerInfo.pointerFlags = POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
            } else if (phase == 2) {
                c.pointerInfo.pointerFlags = POINTER_FLAG_UP;
            } else {
                c.pointerInfo.pointerFlags = POINTER_FLAG_CANCELED | POINTER_FLAG_UP;
            }
        } else {
            c.pointerInfo.pointerFlags = POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
        }
        c.touchFlags = TOUCH_FLAG_NONE;
        c.touchMask = TOUCH_MASK_CONTACTAREA | TOUCH_MASK_ORIENTATION | TOUCH_MASK_PRESSURE;
        c.rcContact.left = g_touch_slots[i].x - 4;
        c.rcContact.right = g_touch_slots[i].x + 4;
        c.rcContact.top = g_touch_slots[i].y - 4;
        c.rcContact.bottom = g_touch_slots[i].y + 4;
        c.orientation = 90;
        c.pressure = 512;
        count++;
    }

    if (count > 0) {
        g_inject_touch(count, contacts);
    }
    if (phase >= 2) {
        g_touch_slots[slot].active = false;
    }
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
    if (g_xinput_dll) {
        FreeLibrary(g_xinput_dll);
        g_xinput_dll = nullptr;
    }
}

bool aether_client_gamepad_poll(uint8_t player_idx, AetherGamepadState* out_state) {
    if (!out_state || player_idx >= 4) return false;
    ensure_xinput();
    if (!g_xinput_get) return false;
    XINPUT_STATE xs{};
    if (g_xinput_get(player_idx, &xs) != ERROR_SUCCESS) return false;
    out_state->buttons = xs.Gamepad.wButtons;
    out_state->left_trigger = xs.Gamepad.bLeftTrigger;
    out_state->right_trigger = xs.Gamepad.bRightTrigger;
    out_state->thumb_lx = xs.Gamepad.sThumbLX;
    out_state->thumb_ly = xs.Gamepad.sThumbLY;
    out_state->thumb_rx = xs.Gamepad.sThumbRX;
    out_state->thumb_ry = xs.Gamepad.sThumbRY;
    return true;
}

void aether_client_gamepad_rumble(uint8_t player_idx, uint16_t left_motor, uint16_t right_motor) {
    if (player_idx >= 4) return;
    ensure_xinput();
    if (!g_xinput_set) return;
    XINPUT_VIBRATION vib{};
    vib.wLeftMotorSpeed = left_motor;
    vib.wRightMotorSpeed = right_motor;
    g_xinput_set(player_idx, &vib);
}

}
