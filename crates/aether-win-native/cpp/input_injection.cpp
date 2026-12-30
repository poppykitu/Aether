#include "aether_native.h"
#include "desktop_switch.hpp"
#include "vmulti_client.hpp"
#include <windows.h>
#include <xinput.h>
#include <atomic>
#include <mutex>

static aether_vmulti::VMultiClient g_vmulti;
static std::mutex g_vmulti_mutex;

static HMODULE g_xinput_dll = nullptr;
static bool g_has_target_rect = false;
static RECT g_target_rect{ 0, 0, 1920, 1080 };

static int16_t map_norm_to_vmulti_coord(uint16_t norm, bool is_x) {
    int32_t vx0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
    int32_t vy0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int32_t vw  = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    int32_t vh  = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (vw <= 0 || vh <= 0) {
        return static_cast<int16_t>((static_cast<uint32_t>(norm) * 32767u) / 65535u);
    }
    int64_t val = 0;
    if (g_has_target_rect) {
        int64_t tw = g_target_rect.right - g_target_rect.left;
        int64_t th = g_target_rect.bottom - g_target_rect.top;
        int64_t px = is_x
            ? (g_target_rect.left + (static_cast<int64_t>(norm) * tw) / 65535)
            : (g_target_rect.top  + (static_cast<int64_t>(norm) * th) / 65535);
        val = is_x
            ? (((px - vx0) * 32767) / vw)
            : (((px - vy0) * 32767) / vh);
    } else {
        val = (static_cast<int64_t>(norm) * 32767) / 65535;
    }
    if (val < 0) val = 0;
    if (val > 32767) val = 32767;
    return static_cast<int16_t>(val);
}
typedef DWORD (WINAPI *PFN_XInputGetState)(DWORD, XINPUT_STATE*);
typedef DWORD (WINAPI *PFN_XInputSetState)(DWORD, XINPUT_VIBRATION*);
static PFN_XInputGetState g_xinput_get = nullptr;
static PFN_XInputSetState g_xinput_set = nullptr;

typedef BOOL (WINAPI *PFN_InitializeTouchInjection)(UINT32 maxCount, DWORD dwMode);
typedef BOOL (WINAPI *PFN_InjectTouchInput)(UINT32 count, const POINTER_TOUCH_INFO* contacts);
typedef HSYNTHETICPOINTERDEVICE (WINAPI *PFN_CreateSyntheticPointerDevice)(POINTER_INPUT_TYPE pointerType, ULONG maxCount, POINTER_FEEDBACK_MODE mode);
typedef BOOL (WINAPI *PFN_InjectSyntheticPointerInput)(HSYNTHETICPOINTERDEVICE device, const POINTER_TYPE_INFO* pointerInfo, UINT32 count);
typedef VOID (WINAPI *PFN_DestroySyntheticPointerDevice)(HSYNTHETICPOINTERDEVICE device);
static PFN_InitializeTouchInjection g_init_touch = nullptr;
static PFN_InjectTouchInput g_inject_touch = nullptr;
static PFN_CreateSyntheticPointerDevice g_create_synth_touch = nullptr;
static PFN_InjectSyntheticPointerInput g_inject_synth_touch = nullptr;
static PFN_DestroySyntheticPointerDevice g_destroy_synth_touch = nullptr;
static HSYNTHETICPOINTERDEVICE g_synth_touch_dev = nullptr;
static bool g_touch_initialized = false;

struct TouchSlot {
    bool active = false;
    uint32_t pointer_id = 0;
    LONG x = 0;
    LONG y = 0;
    uint8_t phase = 0; // 0=Down, 1=Move, 2=Up, 3=Cancel
    ULONGLONG last_update_ms = 0;
};
static TouchSlot g_touch_slots[10]{};
static std::mutex g_touch_mutex;
static bool g_touch_mouse_fallback_down = false;
static bool g_secure_touch_active = false;
static uint32_t g_secure_touch_pointer_id = 0;
static std::atomic<bool> g_cursor_hidden_by_touch{ false };

static bool g_dpi_initialized = false;

static void ensure_dpi_awareness() {
    if (g_dpi_initialized) return;
    g_dpi_initialized = true;
    HMODULE u32 = GetModuleHandleA("user32.dll");
    if (!u32) u32 = LoadLibraryA("user32.dll");
    if (!u32) return;
    typedef BOOL (WINAPI *PFN_SetProcessDpiAwarenessContext)(HANDLE);
    auto set_dpi = reinterpret_cast<PFN_SetProcessDpiAwarenessContext>(
        GetProcAddress(u32, "SetProcessDpiAwarenessContext"));
    if (set_dpi) {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = (DPI_AWARENESS_CONTEXT)-4
        set_dpi(reinterpret_cast<HANDLE>(static_cast<intptr_t>(-4)));
    }
    HMODULE winmm = GetModuleHandleA("winmm.dll");
    if (!winmm) winmm = LoadLibraryA("winmm.dll");
    if (winmm) {
        typedef UINT (WINAPI *PFN_timeBeginPeriod)(UINT);
        auto tbp = reinterpret_cast<PFN_timeBeginPeriod>(GetProcAddress(winmm, "timeBeginPeriod"));
        if (tbp) tbp(1);
    }
}

static bool ensure_touch_injection() {
    ensure_dpi_awareness();
    if (g_touch_initialized) {
        return (g_synth_touch_dev != nullptr && g_inject_synth_touch != nullptr) ||
               (g_inject_touch != nullptr);
    }
    g_touch_initialized = true;
    HMODULE u32 = GetModuleHandleA("user32.dll");
    if (!u32) u32 = LoadLibraryA("user32.dll");
    if (!u32) return false;

    // Prefer modern CreateSyntheticPointerDevice(PT_TOUCH) so Windows treats input as a
    // real hardware multi-touch digitizer (native gestures, edge swipes, tablet UX).
    g_create_synth_touch = reinterpret_cast<PFN_CreateSyntheticPointerDevice>(
        GetProcAddress(u32, "CreateSyntheticPointerDevice"));
    g_inject_synth_touch = reinterpret_cast<PFN_InjectSyntheticPointerInput>(
        GetProcAddress(u32, "InjectSyntheticPointerInput"));
    g_destroy_synth_touch = reinterpret_cast<PFN_DestroySyntheticPointerDevice>(
        GetProcAddress(u32, "DestroySyntheticPointerDevice"));
    if (g_create_synth_touch && g_inject_synth_touch) {
        g_synth_touch_dev = g_create_synth_touch(PT_TOUCH, 10, POINTER_FEEDBACK_NONE);
        if (g_synth_touch_dev) {
            return true;
        }
    }

    // Fallback for older Windows builds without CreateSyntheticPointerDevice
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

static void aether_send_input(INPUT* in) {
    aether_send_input_on_desktop(in);
}

static void cancel_active_synthetic_touches_locked() {
    bool any = false;
    POINTER_TOUCH_INFO contacts[10]{};
    UINT32 count = 0;
    for (int i = 0; i < 10; ++i) {
        if (!g_touch_slots[i].active) continue;
        any = true;
        POINTER_TOUCH_INFO& c = contacts[count++];
        c.pointerInfo.pointerType = PT_TOUCH;
        c.pointerInfo.pointerId = static_cast<UINT32>(i);
        c.pointerInfo.ptPixelLocation.x = g_touch_slots[i].x;
        c.pointerInfo.ptPixelLocation.y = g_touch_slots[i].y;
        c.pointerInfo.pointerFlags = POINTER_FLAG_CANCELED | POINTER_FLAG_UP;
        c.touchFlags = TOUCH_FLAG_NONE;
        c.touchMask = TOUCH_MASK_CONTACTAREA;
        c.rcContact.left = g_touch_slots[i].x - 4;
        c.rcContact.right = g_touch_slots[i].x + 4;
        c.rcContact.top = g_touch_slots[i].y - 4;
        c.rcContact.bottom = g_touch_slots[i].y + 4;
        g_touch_slots[i].active = false;
    }
    if (!any) return;
    if (g_synth_touch_dev && g_inject_synth_touch) {
        POINTER_TYPE_INFO type_infos[10]{};
        for (UINT32 k = 0; k < count; ++k) {
            type_infos[k].type = PT_TOUCH;
            type_infos[k].touchInfo = contacts[k];
        }
        g_inject_synth_touch(g_synth_touch_dev, type_infos, count);
    } else if (g_inject_touch) {
        g_inject_touch(count, contacts);
    }
}

static bool is_multi_monitor_desktop() {
    int32_t vx0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
    int32_t vy0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int32_t vw  = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    int32_t vh  = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    int32_t pw  = GetSystemMetrics(SM_CXSCREEN);
    int32_t ph  = GetSystemMetrics(SM_CYSCREEN);
    return (vx0 != 0 || vy0 != 0 || vw > pw || vh > ph);
}

static void aether_send_input(INPUT* in);

static void send_mouse_abs_virtualdesk(uint16_t x_norm, uint16_t y_norm) {
    int32_t vx0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
    int32_t vy0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int32_t vw  = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    int32_t vh  = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    INPUT in{};
    in.type = INPUT_MOUSE;
    if (vw > 0 && vh > 0) {
        int32_t tx0 = g_has_target_rect ? g_target_rect.left : 0;
        int32_t ty0 = g_has_target_rect ? g_target_rect.top : 0;
        int32_t tw  = g_has_target_rect ? (g_target_rect.right - g_target_rect.left) : GetSystemMetrics(SM_CXSCREEN);
        int32_t th  = g_has_target_rect ? (g_target_rect.bottom - g_target_rect.top) : GetSystemMetrics(SM_CYSCREEN);
        if (tw > 1 && th > 1) {
            int64_t px = tx0 + (static_cast<int64_t>(x_norm) * (tw - 1)) / 65535;
            int64_t py = ty0 + (static_cast<int64_t>(y_norm) * (th - 1)) / 65535;
            int64_t dx = ((px - vx0) * 65535) / (vw > 1 ? (vw - 1) : 1);
            int64_t dy = ((py - vy0) * 65535) / (vh > 1 ? (vh - 1) : 1);
            if (dx < 0) dx = 0;
            if (dx > 65535) dx = 65535;
            if (dy < 0) dy = 0;
            if (dy > 65535) dy = 65535;
            in.mi.dx = static_cast<LONG>(dx);
            in.mi.dy = static_cast<LONG>(dy);
            in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            aether_send_input(&in);
            return;
        }
    }
    in.mi.dx = x_norm;
    in.mi.dy = y_norm;
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
    aether_send_input(&in);
}

static void touch_fallback_mouse(uint16_t x_norm, uint16_t y_norm, uint8_t phase) {
    ensure_dpi_awareness();
    const bool bypass_vmulti_abs = !aether_is_secure_desktop() && (g_has_target_rect || is_multi_monitor_desktop());
    if (!bypass_vmulti_abs) {
        std::lock_guard<std::mutex> lock(g_vmulti_mutex);
        if (g_vmulti.ensure_connected()) {
            USHORT vx = static_cast<USHORT>(map_norm_to_vmulti_coord(x_norm, true));
            USHORT vy = static_cast<USHORT>(map_norm_to_vmulti_coord(y_norm, false));
            bool ok = false;
            if (phase == 0 && !g_touch_mouse_fallback_down) {
                g_touch_mouse_fallback_down = true;
                ok = g_vmulti.send_mouse_abs_button(vx, vy, 0, true);
            } else if (phase >= 2 && g_touch_mouse_fallback_down) {
                g_touch_mouse_fallback_down = false;
                ok = g_vmulti.send_mouse_abs_button(vx, vy, 0, false);
            } else {
                ok = g_vmulti.send_mouse_abs(vx, vy, 0);
            }
            if (ok) return;
        }
    }
    send_mouse_abs_virtualdesk(x_norm, y_norm);
    if (phase == 0 && !g_touch_mouse_fallback_down) {
        g_touch_mouse_fallback_down = true;
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
        aether_send_input(&in);
    } else if (phase >= 2 && g_touch_mouse_fallback_down) {
        g_touch_mouse_fallback_down = false;
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = MOUSEEVENTF_LEFTUP;
        aether_send_input(&in);
    }
}

extern "C" {

void aether_set_cursor_hidden_by_touch(bool hidden) {
    g_cursor_hidden_by_touch.store(hidden, std::memory_order_relaxed);
}

bool aether_get_cursor_hidden_by_touch(void) {
    return g_cursor_hidden_by_touch.load(std::memory_order_relaxed);
}

int32_t aether_input_init(void) {
    std::lock_guard<std::mutex> lock(g_vmulti_mutex);
    g_vmulti.ensure_connected();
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
    aether_set_cursor_hidden_by_touch(false);
    {
        std::lock_guard<std::mutex> lock(g_vmulti_mutex);
        if (g_vmulti.send_mouse_rel(dx, dy, 0)) return;
    }
    INPUT in{};
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.dwFlags = MOUSEEVENTF_MOVE;
    aether_send_input(&in);
}

void aether_input_mouse_abs(uint16_t x_norm, uint16_t y_norm) {
    // Client-side predictive virtual cursor (Chrome Remote Desktop-style Trackpad) drives
    // absolute mouse coordinates. Hide the composited host cursor from capture frames so
    // only the zero-latency client arrow is visible while the real cursor stays 1:1 synced.
    // Relative mouse movement (aether_input_mouse_rel) restores host cursor compositing.
    aether_set_cursor_hidden_by_touch(true);
    ensure_dpi_awareness();
    // On multi-monitor desktops, mouhid.sys maps vmulti's absolute HID mouse report
    // (0x03/0x09) to the PRIMARY monitor only instead of the full virtual desktop,
    // trapping the cursor on the main screen when streaming a virtual/secondary monitor.
    // SendInput with MOUSEEVENTF_VIRTUALDESK maps accurately across ALL monitors.
    const bool bypass_vmulti_abs = !aether_is_secure_desktop() && (g_has_target_rect || is_multi_monitor_desktop());
    if (!bypass_vmulti_abs) {
        std::lock_guard<std::mutex> lock(g_vmulti_mutex);
        USHORT vx = static_cast<USHORT>(map_norm_to_vmulti_coord(x_norm, true));
        USHORT vy = static_cast<USHORT>(map_norm_to_vmulti_coord(y_norm, false));
        if (g_vmulti.send_mouse_abs(vx, vy, 0)) return;
    }
    send_mouse_abs_virtualdesk(x_norm, y_norm);
}

void aether_input_touch(uint32_t pointer_id, uint16_t x_norm, uint16_t y_norm, uint8_t phase) {
    std::lock_guard<std::mutex> lock(g_touch_mutex);

    // Try virtual HID multi-touch driver (vmulti) first — works on Windows 10 & 11
    // AND natively penetrates Secure Desktop (UAC / Lock Screen / Winlogon).
    {
        std::lock_guard<std::mutex> vlock(g_vmulti_mutex);
        if (g_vmulti.ensure_connected() && g_vmulti.has_multitouch()) {
            const ULONGLONG now_ms = GetTickCount64();
            for (int i = 0; i < 10; ++i) {
                if (g_touch_slots[i].active && (now_ms - g_touch_slots[i].last_update_ms) > 8000) {
                    g_touch_slots[i].active = false;
                }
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
            g_touch_slots[slot].x = map_norm_to_vmulti_coord(x_norm, true);
            g_touch_slots[slot].y = map_norm_to_vmulti_coord(y_norm, false);
            g_touch_slots[slot].phase = phase;
            g_touch_slots[slot].last_update_ms = now_ms;

            aether_vmulti::TouchContact contacts[10]{};
            BYTE count = 0;
            for (int i = 0; i < 10; ++i) {
                if (!g_touch_slots[i].active) continue;
                auto& c = contacts[count++];
                c.ContactID = static_cast<BYTE>(i);
                c.XValue = static_cast<USHORT>(g_touch_slots[i].x);
                c.YValue = static_cast<USHORT>(g_touch_slots[i].y);
                c.Width = 0x0010;
                c.Height = 0x0010;
                if (i == slot && phase >= 2) {
                    c.Status = aether_vmulti::MULTI_CONFIDENCE_BIT; // lift (tip=0, in_range=0)
                } else {
                    c.Status = aether_vmulti::MULTI_TIPSWITCH_BIT |
                               aether_vmulti::MULTI_IN_RANGE_BIT |
                               aether_vmulti::MULTI_CONFIDENCE_BIT;
                }
            }
            if (phase >= 2) {
                g_touch_slots[slot].active = false;
            }
            if (count > 0 && g_vmulti.send_multitouch(contacts, count)) {
                aether_set_cursor_hidden_by_touch(true);
                return;
            }
            // If write failed, fall through to synthetic User32 touch / mouse fallback
            for (int i = 0; i < 10; ++i) {
                g_touch_slots[i].active = false;
            }
        }
    }

    // Path 2: Secure Desktop (UAC / Lock Screen / Winlogon).
    // User32 synthetic touch is blocked on Winlogon. Prefer kernel Windows Ink Pen Digitizer
    // (vmulti COL03 RID=0x05) so taps click UAC, hide the mouse cursor, AND trigger the
    // Lock Screen 10-key PIN pad / Touch Keyboard. Fall back to atomic vmulti abs mouse.
    if (aether_is_secure_desktop()) {
        cancel_active_synthetic_touches_locked();

        if (!g_secure_touch_active) {
            if (phase >= 2) return;
            g_secure_touch_active = true;
            g_secure_touch_pointer_id = pointer_id;
        } else if (pointer_id != g_secure_touch_pointer_id) {
            return;
        }

        ensure_dpi_awareness();
        bool pen_sent = false;
        {
            std::lock_guard<std::mutex> vlock(g_vmulti_mutex);
            if (g_vmulti.ensure_connected() && g_vmulti.has_pen_digitizer()) {
                USHORT vx = static_cast<USHORT>(map_norm_to_vmulti_coord(x_norm, true));
                USHORT vy = static_cast<USHORT>(map_norm_to_vmulti_coord(y_norm, false));
                pen_sent = g_vmulti.send_pen_tap_or_move(vx, vy, phase);
            }
        }
        if (pen_sent) {
            aether_set_cursor_hidden_by_touch(true);
        } else {
            touch_fallback_mouse(x_norm, y_norm, phase);
        }

        if (phase >= 2) {
            g_secure_touch_active = false;
        }
        return;
    }
    g_secure_touch_active = false;

    if (!ensure_touch_injection()) {
        touch_fallback_mouse(x_norm, y_norm, phase);
        return;
    }

    const ULONGLONG now_ms = GetTickCount64();
    // Purge stale slots that never received UP/CANCEL
    for (int i = 0; i < 10; ++i) {
        if (g_touch_slots[i].active && (now_ms - g_touch_slots[i].last_update_ms) > 8000) {
            g_touch_slots[i].active = false;
        }
    }

    LONG min_x = 0;
    LONG min_y = 0;
    LONG max_x = 0;
    LONG max_y = 0;
    if (g_has_target_rect) {
        min_x = g_target_rect.left;
        min_y = g_target_rect.top;
        max_x = g_target_rect.right - 1;
        max_y = g_target_rect.bottom - 1;
    } else {
        min_x = 0;
        min_y = 0;
        max_x = GetSystemMetrics(SM_CXSCREEN) - 1;
        max_y = GetSystemMetrics(SM_CYSCREEN) - 1;
    }
    if (max_x < min_x) max_x = min_x;
    if (max_y < min_y) max_y = min_y;
    const int64_t span_x = static_cast<int64_t>(max_x - min_x);
    const int64_t span_y = static_cast<int64_t>(max_y - min_y);
    LONG px = static_cast<LONG>(min_x + (static_cast<int64_t>(x_norm) * span_x) / 65535);
    LONG py = static_cast<LONG>(min_y + (static_cast<int64_t>(y_norm) * span_y) / 65535);
    if (px < min_x) px = min_x;
    if (px > max_x) px = max_x;
    if (py < min_y) py = min_y;
    if (py > max_y) py = max_y;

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
    g_touch_slots[slot].last_update_ms = now_ms;

    POINTER_TOUCH_INFO contacts[10]{};
    UINT32 count = 0;
    for (int i = 0; i < 10; ++i) {
        if (!g_touch_slots[i].active) continue;
        POINTER_TOUCH_INFO& c = contacts[count];
        c.pointerInfo.pointerType = PT_TOUCH;
        c.pointerInfo.pointerId = static_cast<UINT32>(i);
        c.pointerInfo.ptPixelLocation.x = g_touch_slots[i].x;
        c.pointerInfo.ptPixelLocation.y = g_touch_slots[i].y;

        // NOTE: Do NOT set ptPixelLocationRaw, rcContactRaw, POINTER_FLAG_PRIMARY, or
        // POINTER_FLAG_CONFIDENCE on InjectTouchInput — Windows rejects them with
        // ERROR_INVALID_PARAMETER (87)!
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
        c.rcContact.left = (g_touch_slots[i].x - 4 < min_x) ? min_x : (g_touch_slots[i].x - 4);
        c.rcContact.right = (g_touch_slots[i].x + 4 > max_x) ? max_x : (g_touch_slots[i].x + 4);
        c.rcContact.top = (g_touch_slots[i].y - 4 < min_y) ? min_y : (g_touch_slots[i].y - 4);
        c.rcContact.bottom = (g_touch_slots[i].y + 4 > max_y) ? max_y : (g_touch_slots[i].y + 4);
        c.orientation = 90;
        c.pressure = 512;
        count++;
    }

    if (count > 0) {
        aether_sync_thread_to_input_desktop();
        BOOL injected = FALSE;
        if (g_synth_touch_dev && g_inject_synth_touch) {
            POINTER_TYPE_INFO type_infos[10]{};
            for (UINT32 k = 0; k < count; ++k) {
                type_infos[k].type = PT_TOUCH;
                type_infos[k].touchInfo = contacts[k];
            }
            injected = g_inject_synth_touch(g_synth_touch_dev, type_infos, count);
        } else if (g_inject_touch) {
            injected = g_inject_touch(count, contacts);
        }
        if (!injected) {
            // Reset all touch slots to prevent permanent stuck-touch state and fall back to mouse
            for (int i = 0; i < 10; ++i) {
                g_touch_slots[i].active = false;
            }
            touch_fallback_mouse(x_norm, y_norm, phase);
            return;
        }
        // Real touch succeeded: hide composited mouse cursor in capture frames until mouse input resumes
        aether_set_cursor_hidden_by_touch(true);
    }
    if (phase >= 2) {
        g_touch_slots[slot].active = false;
    }
}

void aether_input_mouse_button(uint8_t button, bool pressed) {
    {
        std::lock_guard<std::mutex> lock(g_vmulti_mutex);
        if (g_vmulti.send_mouse_button(button, pressed)) return;
    }
    INPUT in{};
    in.type = INPUT_MOUSE;
    switch (button) {
        case 0: in.mi.dwFlags = pressed ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP; break;
        case 1: in.mi.dwFlags = pressed ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP; break;
        case 2: in.mi.dwFlags = pressed ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP; break;
        default: return;
    }
    aether_send_input(&in);
}

void aether_input_mouse_wheel(int16_t delta_x, int16_t delta_y) {
    if (delta_y != 0) {
        bool sent_vmulti = false;
        int32_t notches = static_cast<int32_t>(delta_y) / 120;
        if (notches == 0) notches = (delta_y > 0) ? 1 : -1;
        if (notches > 127) notches = 127;
        if (notches < -127) notches = -127;
        {
            std::lock_guard<std::mutex> lock(g_vmulti_mutex);
            sent_vmulti = g_vmulti.send_mouse_rel(0, 0, static_cast<int8_t>(notches));
        }
        if (!sent_vmulti) {
            INPUT in{};
            in.type = INPUT_MOUSE;
            in.mi.dwFlags = MOUSEEVENTF_WHEEL;
            in.mi.mouseData = static_cast<DWORD>(static_cast<int32_t>(delta_y));
            aether_send_input(&in);
        }
    }
    if (delta_x != 0) {
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = MOUSEEVENTF_HWHEEL;
        in.mi.mouseData = static_cast<DWORD>(static_cast<int32_t>(delta_x));
        aether_send_input(&in);
    }
}

void aether_input_key_scancode(uint16_t scancode, bool extended, bool pressed) {
    INPUT in{};
    in.type = INPUT_KEYBOARD;
    in.ki.wScan = scancode;
    in.ki.dwFlags = KEYEVENTF_SCANCODE | (extended ? KEYEVENTF_EXTENDEDKEY : 0) | (pressed ? 0 : KEYEVENTF_KEYUP);
    aether_send_input(&in);
}

void aether_input_shutdown(void) {
    {
        std::lock_guard<std::mutex> lock(g_vmulti_mutex);
        g_vmulti.disconnect();
    }
    if (g_synth_touch_dev && g_destroy_synth_touch) {
        g_destroy_synth_touch(g_synth_touch_dev);
        g_synth_touch_dev = nullptr;
    }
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
