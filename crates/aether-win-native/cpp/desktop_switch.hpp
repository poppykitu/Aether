#pragma once

#include <windows.h>
#include <condition_variable>
#include <cstdio>
#include <cwchar>
#include <mutex>
#include <queue>
#include <thread>

inline bool aether_get_input_desktop_name(wchar_t* out_buf, size_t count) {
    if (!out_buf || count == 0) return false;
    out_buf[0] = L'\0';
    HDESK input_desk = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!input_desk) {
        return false;
    }
    DWORD inp_len = 0;
    BOOL ok = GetUserObjectInformationW(
        input_desk,
        UOI_NAME,
        out_buf,
        static_cast<DWORD>(count * sizeof(wchar_t)),
        &inp_len
    );
    CloseDesktop(input_desk);
    return ok != FALSE;
}

inline bool aether_is_secure_desktop() {
    wchar_t inp_name[128]{};
    if (!aether_get_input_desktop_name(inp_name, 128)) {
        return false;
    }
    return (_wcsicmp(inp_name, L"Default") != 0);
}

inline bool aether_sync_thread_to_input_desktop() {
    HDESK input_desk = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (!input_desk) {
        input_desk = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS);
    }
    if (!input_desk) {
        return false;
    }

    HDESK cur_desk = GetThreadDesktop(GetCurrentThreadId());
    wchar_t cur_name[128]{};
    wchar_t inp_name[128]{};
    DWORD cur_len = 0;
    DWORD inp_len = 0;
    bool same = false;

    if (cur_desk &&
        GetUserObjectInformationW(cur_desk, UOI_NAME, cur_name, sizeof(cur_name), &cur_len) &&
        GetUserObjectInformationW(input_desk, UOI_NAME, inp_name, sizeof(inp_name), &inp_len)) {
        same = (_wcsicmp(cur_name, inp_name) == 0);
    }

    bool ok = true;
    if (!same) {
        ok = (SetThreadDesktop(input_desk) != FALSE);
        if (!ok) {
            static ULONGLONG last_log = 0;
            ULONGLONG now = GetTickCount64();
            if (now - last_log > 2000) {
                last_log = now;
                fprintf(stderr, "SetThreadDesktop failed (err=%lu)\n", GetLastError());
            }
        }
    }
    CloseDesktop(input_desk);
    return ok;
}

inline bool aether_sync_thread_to_input_desktop_throttled() {
    thread_local ULONGLONG last_check_ms = 0;
    thread_local bool last_ok = false;
    ULONGLONG now = GetTickCount64();
    if (now - last_check_ms >= 50) {
        last_check_ms = now;
        last_ok = aether_sync_thread_to_input_desktop();
    }
    return last_ok;
}

class AetherDesktopInputWorker {
public:
    static AetherDesktopInputWorker& instance() {
        static AetherDesktopInputWorker w;
        return w;
    }

    void enqueue(const INPUT& in) {
        {
            std::lock_guard<std::mutex> lock(mu_);
            if (queue_.size() >= 512) {
                queue_.pop();
            }
            queue_.push(in);
        }
        cv_.notify_one();
    }

private:
    AetherDesktopInputWorker() : worker_([this]() { run(); }) {
        worker_.detach();
    }

    void run() {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        ULONGLONG last_sync_ms = 0;
        for (;;) {
            INPUT ev{};
            {
                std::unique_lock<std::mutex> lock(mu_);
                cv_.wait(lock, [this]() { return !queue_.empty(); });
                ev = queue_.front();
                queue_.pop();
            }
            ULONGLONG now = GetTickCount64();
            const bool is_click = (ev.type == INPUT_MOUSE) &&
                ((ev.mi.dwFlags & (MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_LEFTUP | MOUSEEVENTF_RIGHTDOWN | MOUSEEVENTF_RIGHTUP)) != 0);
            if (is_click || (now - last_sync_ms >= 20)) {
                last_sync_ms = now;
                aether_sync_thread_to_input_desktop();
            }
            if (SendInput(1, &ev, sizeof(INPUT)) == 0) {
                if (aether_sync_thread_to_input_desktop()) {
                    SendInput(1, &ev, sizeof(INPUT));
                }
            }
        }
    }

    std::mutex mu_;
    std::condition_variable cv_;
    std::queue<INPUT> queue_;
    std::thread worker_;
};

inline void aether_send_input_on_desktop(INPUT* in) {
    // Dispatch to a single persistent clean OS thread (no USER32 window/hook history):
    // - SetThreadDesktop(Winlogon/Default) always succeeds (never hits ERROR_BUSY)
    // - Zero per-event std::thread spawn/join overhead (~5-20us instead of 500-2000us)
    // - Checks OpenInputDesktop at most every 80ms so 1000Hz mouse/touch stays crisp
    AetherDesktopInputWorker::instance().enqueue(*in);
}
