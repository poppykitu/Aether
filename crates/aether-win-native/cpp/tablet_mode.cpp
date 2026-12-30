#include "aether_native.h"
#include <windows.h>
#include <wtsapi32.h>
#include <sddl.h>
#include <cstdio>
#include <cwchar>
#include <mutex>
#include <string>

namespace {

static constexpr const wchar_t* kDataDir = L"C:\\ProgramData\\Aether";
static constexpr const wchar_t* kJournalPath = L"C:\\ProgramData\\Aether\\tablet-mode-journal.ini";
static constexpr const wchar_t* kJournalSection = L"Journal";

struct KeySpec {
    bool is_user_hive;
    const wchar_t* subkey;
    const wchar_t* value_name;
    DWORD target_value;
    bool existed;
    DWORD original_value;
};

static std::mutex g_tablet_mutex;
static bool g_tablet_active = false;
static std::wstring g_active_user_sid;

static KeySpec g_keys[4] = {
    { true,  L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\ImmersiveShell", L"TabletMode",                  1, false, 0 },
    { true,  L"Software\\Microsoft\\TabletTip\\1.7",                          L"EnableDesktopModeAutoInvoke", 1, false, 0 },
    { true,  L"Software\\Microsoft\\TabletTip\\1.7",                          L"TipbandDesiredVisibility",    1, false, 0 },
    { false, L"SYSTEM\\CurrentControlSet\\Control\\PriorityControl",          L"ConvertibleSlateMode",        0, false, 0 },
};

static void broadcast_setting_change() {
    DWORD_PTR res = 0;
    SendMessageTimeoutW(
        HWND_BROADCAST,
        WM_SETTINGCHANGE,
        0,
        reinterpret_cast<LPARAM>(L"TraySettings"),
        SMTO_ABORTIFHUNG,
        500,
        &res);
    SendMessageTimeoutW(
        HWND_BROADCAST,
        WM_SETTINGCHANGE,
        0,
        reinterpret_cast<LPARAM>(L"ImmersiveColorSet"),
        SMTO_ABORTIFHUNG,
        500,
        &res);
    SendMessageTimeoutW(
        HWND_BROADCAST,
        WM_SETTINGCHANGE,
        0,
        reinterpret_cast<LPARAM>(L"ConvertibleSlateMode"),
        SMTO_ABORTIFHUNG,
        500,
        &res);
}

static std::wstring token_to_sid_string(HANDLE token) {
    DWORD len = 0;
    GetTokenInformation(token, TokenUser, nullptr, 0, &len);
    if (len == 0 || len > 4096) return {};
    std::string buf(len, '\0');
    if (!GetTokenInformation(token, TokenUser, buf.data(), len, &len)) {
        return {};
    }
    auto* tu = reinterpret_cast<const TOKEN_USER*>(buf.data());
    LPWSTR sid_w = nullptr;
    if (!ConvertSidToStringSidW(tu->User.Sid, &sid_w) || !sid_w) {
        return {};
    }
    std::wstring sid_str(sid_w);
    LocalFree(sid_w);
    return sid_str;
}

// Resolves the logged-in console user's SID so LocalSystem (--service-child) writes to
// HKEY_USERS\<User-SID> instead of HKEY_USERS\.DEFAULT.
static std::wstring resolve_active_user_sid_wstring() {
    DWORD session_id = WTSGetActiveConsoleSessionId();
    HANDLE token = nullptr;
    bool from_wts = false;
    if (session_id != 0xFFFFFFFF && WTSQueryUserToken(session_id, &token) && token) {
        from_wts = true;
    } else if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) {
        return {};
    }

    std::wstring sid_str = token_to_sid_string(token);
    CloseHandle(token);

    if (!from_wts && _wcsicmp(sid_str.c_str(), L"S-1-5-18") == 0) {
        // Running as LocalSystem with no active interactive user token available yet.
        return {};
    }
    return sid_str;
}

static void resolve_key_root_and_path(
    const KeySpec& spec,
    const std::wstring& user_sid,
    HKEY& out_root,
    std::wstring& out_subkey) {
    if (!spec.is_user_hive) {
        out_root = HKEY_LOCAL_MACHINE;
        out_subkey = spec.subkey;
        return;
    }
    if (!user_sid.empty()) {
        out_root = HKEY_USERS;
        out_subkey = user_sid + L"\\" + spec.subkey;
    } else {
        out_root = HKEY_CURRENT_USER;
        out_subkey = spec.subkey;
    }
}

static bool write_dword(HKEY root, const wchar_t* subkey, const wchar_t* name, DWORD value) {
    HKEY hkey = nullptr;
    LONG rc = RegCreateKeyExW(
        root,
        subkey,
        0,
        nullptr,
        REG_OPTION_NON_VOLATILE,
        KEY_SET_VALUE,
        nullptr,
        &hkey,
        nullptr);
    if (rc != ERROR_SUCCESS) return false;
    rc = RegSetValueExW(
        hkey,
        name,
        0,
        REG_DWORD,
        reinterpret_cast<const BYTE*>(&value),
        sizeof(value));
    RegCloseKey(hkey);
    return rc == ERROR_SUCCESS;
}

static void delete_value(HKEY root, const wchar_t* subkey, const wchar_t* name) {
    HKEY hkey = nullptr;
    if (RegOpenKeyExW(root, subkey, 0, KEY_SET_VALUE, &hkey) == ERROR_SUCCESS) {
        RegDeleteValueW(hkey, name);
        RegCloseKey(hkey);
    }
}

static bool read_dword(HKEY root, const wchar_t* subkey, const wchar_t* name, DWORD& out_val) {
    HKEY hkey = nullptr;
    if (RegOpenKeyExW(root, subkey, 0, KEY_QUERY_VALUE, &hkey) != ERROR_SUCCESS) {
        return false;
    }
    DWORD type = 0;
    DWORD size = sizeof(out_val);
    LONG rc = RegQueryValueExW(
        hkey,
        name,
        nullptr,
        &type,
        reinterpret_cast<BYTE*>(&out_val),
        &size);
    RegCloseKey(hkey);
    return (rc == ERROR_SUCCESS && type == REG_DWORD && size == sizeof(out_val));
}

static bool journal_exists() {
    DWORD attrs = GetFileAttributesW(kJournalPath);
    return (attrs != INVALID_FILE_ATTRIBUTES) && ((attrs & FILE_ATTRIBUTE_DIRECTORY) == 0);
}

static void persist_journal(const std::wstring& user_sid) {
    CreateDirectoryW(kDataDir, nullptr);
    WritePrivateProfileStringW(kJournalSection, L"Active", L"1", kJournalPath);
    WritePrivateProfileStringW(kJournalSection, L"UserSid", user_sid.c_str(), kJournalPath);
    for (int i = 0; i < 4; ++i) {
        wchar_t key_existed[32]{};
        wchar_t key_val[32]{};
        wchar_t val_buf[32]{};
        swprintf_s(key_existed, L"K%dExisted", i);
        swprintf_s(key_val, L"K%dValue", i);
        swprintf_s(val_buf, L"%lu", static_cast<unsigned long>(g_keys[i].original_value));
        WritePrivateProfileStringW(kJournalSection, key_existed, g_keys[i].existed ? L"1" : L"0", kJournalPath);
        WritePrivateProfileStringW(kJournalSection, key_val, val_buf, kJournalPath);
    }
    // Flush INI cache to disk immediately so sudden termination preserves the baseline.
    WritePrivateProfileStringW(nullptr, nullptr, nullptr, kJournalPath);
}

static void restore_keys_with_sid(const std::wstring& user_sid) {
    for (const auto& k : g_keys) {
        HKEY root = nullptr;
        std::wstring path;
        resolve_key_root_and_path(k, user_sid, root, path);
        if (k.existed) {
            write_dword(root, path.c_str(), k.value_name, k.original_value);
        } else {
            delete_value(root, path.c_str(), k.value_name);
        }
    }
    DeleteFileW(kJournalPath);
    broadcast_setting_change();
}

static void recover_from_journal_locked() {
    if (!journal_exists()) return;
    UINT active = GetPrivateProfileIntW(kJournalSection, L"Active", 0, kJournalPath);
    if (active == 0) {
        DeleteFileW(kJournalPath);
        return;
    }

    wchar_t sid_buf[256]{};
    GetPrivateProfileStringW(kJournalSection, L"UserSid", L"", sid_buf, 256, kJournalPath);
    std::wstring saved_sid(sid_buf);

    for (int i = 0; i < 4; ++i) {
        wchar_t key_existed[32]{};
        wchar_t key_val[32]{};
        swprintf_s(key_existed, L"K%dExisted", i);
        swprintf_s(key_val, L"K%dValue", i);
        g_keys[i].existed = GetPrivateProfileIntW(kJournalSection, key_existed, 0, kJournalPath) != 0;
        g_keys[i].original_value = static_cast<DWORD>(
            GetPrivateProfileIntW(kJournalSection, key_val, 0, kJournalPath));
    }

    restore_keys_with_sid(saved_sid);
    g_tablet_active = false;
    g_active_user_sid.clear();
}

} // namespace

extern "C" {

void aether_tablet_mode_recover_if_orphaned(void) {
    std::lock_guard<std::mutex> lock(g_tablet_mutex);
    if (!g_tablet_active && journal_exists()) {
        recover_from_journal_locked();
    }
}

bool aether_tablet_mode_apply(void) {
    std::lock_guard<std::mutex> lock(g_tablet_mutex);
    if (g_tablet_active) {
        return true;
    }
    // Never mistake a prior crashed session's registry overrides for the user's baseline.
    if (journal_exists()) {
        recover_from_journal_locked();
    }

    std::wstring user_sid = resolve_active_user_sid_wstring();
    g_active_user_sid = user_sid;

    for (auto& k : g_keys) {
        HKEY root = nullptr;
        std::wstring path;
        resolve_key_root_and_path(k, user_sid, root, path);
        DWORD orig = 0;
        k.existed = read_dword(root, path.c_str(), k.value_name, orig);
        k.original_value = orig;
    }

    // Persist baseline BEFORE mutating any registry key.
    persist_journal(user_sid);

    bool any_written = false;
    for (const auto& k : g_keys) {
        HKEY root = nullptr;
        std::wstring path;
        resolve_key_root_and_path(k, user_sid, root, path);
        if (write_dword(root, path.c_str(), k.value_name, k.target_value)) {
            any_written = true;
        }
    }

    if (any_written) {
        g_tablet_active = true;
        broadcast_setting_change();
    } else {
        DeleteFileW(kJournalPath);
        g_active_user_sid.clear();
    }
    return any_written;
}

void aether_tablet_mode_restore(void) {
    std::lock_guard<std::mutex> lock(g_tablet_mutex);
    if (!g_tablet_active) {
        if (journal_exists()) {
            recover_from_journal_locked();
        }
        return;
    }
    restore_keys_with_sid(g_active_user_sid);
    g_tablet_active = false;
    g_active_user_sid.clear();
}

}
