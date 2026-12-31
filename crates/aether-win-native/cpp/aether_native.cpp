#include "aether_native.h"
#include <windows.h>
#include <winioctl.h>
#include <setupapi.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace SUDOVDA {
    #define IOCTL_ADD_VIRTUAL_DISPLAY CTL_CODE(FILE_DEVICE_UNKNOWN, 0x800, METHOD_BUFFERED, FILE_ANY_ACCESS)
    #define IOCTL_REMOVE_VIRTUAL_DISPLAY CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_ANY_ACCESS)
    #define IOCTL_DRIVER_PING CTL_CODE(FILE_DEVICE_UNKNOWN, 0x888, METHOD_BUFFERED, FILE_ANY_ACCESS)
    #define IOCTL_GET_PROTOCOL_VERSION CTL_CODE(FILE_DEVICE_UNKNOWN, 0x8FF, METHOD_BUFFERED, FILE_ANY_ACCESS)

    // {e5bcc234-1e0c-418a-a0d4-ef8b7501414d}
    static const GUID SUVDA_INTERFACE_GUID = { 0xe5bcc234, 0x1e0c, 0x418a, { 0xa0, 0xd4, 0xef, 0x8b, 0x75, 0x01, 0x41, 0x4d } };
    // Persistent Aether monitor GUID
    static const GUID AETHER_MONITOR_GUID = { 0xAE74E801, 0x55AA, 0x4C11, { 0x99, 0x11, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01 } };

    struct VIRTUAL_DISPLAY_ADD_PARAMS {
        UINT Width;
        UINT Height;
        UINT RefreshRate;
        GUID MonitorGuid;
        CHAR DeviceName[14];
        CHAR SerialNumber[14];
    };
    struct VIRTUAL_DISPLAY_REMOVE_PARAMS {
        GUID MonitorGuid;
    };
    struct VIRTUAL_DISPLAY_ADD_OUT {
        LUID AdapterLuid;
        UINT TargetId;
    };
}

static HANDLE g_vdd_handle = INVALID_HANDLE_VALUE;
static SUDOVDA::VIRTUAL_DISPLAY_ADD_OUT g_vdd_out{};
static bool g_vdd_attached = false;
static uint32_t g_vdd_req_w = 0;
static uint32_t g_vdd_req_h = 0;
static uint32_t g_vdd_req_fps = 60;
static std::mutex g_display_cfg_mu;
static bool g_physical_blanked = false;
static std::vector<DISPLAYCONFIG_PATH_INFO> g_saved_display_paths;
static std::vector<DISPLAYCONFIG_MODE_INFO> g_saved_display_modes;

static HANDLE open_sudovda_device() {
    HDEVINFO dis = SetupDiGetClassDevsA(&SUDOVDA::SUVDA_INTERFACE_GUID, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (dis == INVALID_HANDLE_VALUE) return INVALID_HANDLE_VALUE;

    HANDLE handle = INVALID_HANDLE_VALUE;
    SP_DEVICE_INTERFACE_DATA did{};
    did.cbSize = sizeof(SP_DEVICE_INTERFACE_DATA);
    for (DWORD i = 0; SetupDiEnumDeviceInterfaces(dis, nullptr, &SUDOVDA::SUVDA_INTERFACE_GUID, i, &did); ++i) {
        DWORD detail_sz = 0;
        SetupDiGetDeviceInterfaceDetailA(dis, &did, nullptr, 0, &detail_sz, nullptr);
        if (detail_sz == 0) continue;
        std::vector<BYTE> buf(detail_sz);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_A*>(buf.data());
        detail->cbSize = sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_A);
        if (SetupDiGetDeviceInterfaceDetailA(dis, &did, detail, detail_sz, &detail_sz, nullptr)) {
            handle = CreateFileA(
                detail->DevicePath,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                nullptr,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                nullptr
            );
            if (handle != INVALID_HANDLE_VALUE && handle != nullptr) break;
        }
    }
    SetupDiDestroyDeviceInfoList(dis);
    return handle;
}

static bool get_gdi_name_for_target(const SUDOVDA::VIRTUAL_DISPLAY_ADD_OUT& out, wchar_t* gdi_name) {
    UINT path_cnt = 0, mode_cnt = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &path_cnt, &mode_cnt) != ERROR_SUCCESS) return false;
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(path_cnt);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mode_cnt);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &path_cnt, paths.data(), &mode_cnt, modes.data(), nullptr) != ERROR_SUCCESS) return false;

    for (const auto& p : paths) {
        if (p.targetInfo.id == out.TargetId &&
            p.targetInfo.adapterId.LowPart == out.AdapterLuid.LowPart &&
            p.targetInfo.adapterId.HighPart == out.AdapterLuid.HighPart) {
            DISPLAYCONFIG_SOURCE_DEVICE_NAME src{};
            src.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = sizeof(src);
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if (DisplayConfigGetDeviceInfo(&src.header) == ERROR_SUCCESS) {
                wcscpy_s(gdi_name, CCHDEVICENAME, src.viewGdiDeviceName);
                return true;
            }
        }
    }
    return false;
}

extern "C" {

int32_t aether_vdd_attach(const AetherDisplaySpec* spec) {
    if (!spec || spec->width == 0 || spec->height == 0) return -1;

    if (g_vdd_handle == INVALID_HANDLE_VALUE) {
        g_vdd_handle = open_sudovda_device();
        if (g_vdd_handle == INVALID_HANDLE_VALUE) {
            std::fprintf(stderr, "[aether-vdd] SudoVDA device not found (err=%lu)\n", GetLastError());
            return -2;
        }
    }

    UINT refresh = (spec->refresh_den > 0) ? (spec->refresh_num / spec->refresh_den) : 60;
    if (refresh < 30) refresh = 60;

    SUDOVDA::VIRTUAL_DISPLAY_ADD_PARAMS params{};
    params.Width = spec->width;
    params.Height = spec->height;
    params.RefreshRate = refresh;
    params.MonitorGuid = SUDOVDA::AETHER_MONITOR_GUID;
    std::strncpy(params.DeviceName, "AetherVDD", 13);
    std::strncpy(params.SerialNumber, "AETH-0001", 13);

    DWORD returned = 0;
    if (!DeviceIoControl(g_vdd_handle, IOCTL_ADD_VIRTUAL_DISPLAY, &params, sizeof(params),
                         &g_vdd_out, sizeof(g_vdd_out), &returned, nullptr)) {
        std::fprintf(stderr, "[aether-vdd] IOCTL_ADD_VIRTUAL_DISPLAY failed (err=%lu)\n", GetLastError());
        return -3;
    }

    g_vdd_attached = true;
    g_vdd_req_w = spec->width;
    g_vdd_req_h = spec->height;
    g_vdd_req_fps = refresh;
    std::fprintf(stderr, "[aether-vdd] Attached SudoVDA display %ux%u@%uHz (TargetId=%u)\n",
                 spec->width, spec->height, refresh, g_vdd_out.TargetId);
    Sleep(500); // Allow Windows DWM/DisplayConfig to activate the virtual output
    return 1;
}

static void ensure_vdd_resolution(const wchar_t* gdi_name) {
    if (!gdi_name || g_vdd_req_w == 0 || g_vdd_req_h == 0) return;
    DEVMODEW cur{};
    cur.dmSize = sizeof(cur);
    if (EnumDisplaySettingsW(gdi_name, ENUM_CURRENT_SETTINGS, &cur)) {
        if (cur.dmPelsWidth == g_vdd_req_w && cur.dmPelsHeight == g_vdd_req_h &&
            (g_vdd_req_fps == 0 || cur.dmDisplayFrequency == g_vdd_req_fps)) {
            return;
        }
    }
    DEVMODEW dm{};
    dm.dmSize = sizeof(dm);
    dm.dmPelsWidth = g_vdd_req_w;
    dm.dmPelsHeight = g_vdd_req_h;
    dm.dmDisplayFrequency = g_vdd_req_fps;
    dm.dmBitsPerPel = 32;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
    LONG rc = ChangeDisplaySettingsExW(gdi_name, &dm, nullptr, CDS_UPDATEREGISTRY, nullptr);
    if (rc != DISP_CHANGE_SUCCESSFUL) {
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL;
        rc = ChangeDisplaySettingsExW(gdi_name, &dm, nullptr, CDS_UPDATEREGISTRY, nullptr);
    }
    std::fprintf(stderr, "[aether-vdd] ChangeDisplaySettingsExW(%ls, %ux%u@%uHz) -> rc=%ld\n",
                 gdi_name, g_vdd_req_w, g_vdd_req_h, g_vdd_req_fps, rc);
    if (EnumDisplaySettingsW(gdi_name, ENUM_CURRENT_SETTINGS, &cur)) {
        std::fprintf(stderr, "[aether-vdd] Active mode on %ls: %lux%lu@%luHz\n",
                     gdi_name, cur.dmPelsWidth, cur.dmPelsHeight, cur.dmDisplayFrequency);
    }
    if (rc == DISP_CHANGE_SUCCESSFUL) {
        Sleep(300);
    }
}

int32_t aether_vdd_get_dxgi_output_index(void) {
    if (!g_vdd_attached) return 0;
    wchar_t gdi_name[CCHDEVICENAME]{};
    bool got_name = false;
    for (int attempt = 0; attempt < 20; ++attempt) {
        if (get_gdi_name_for_target(g_vdd_out, gdi_name)) {
            got_name = true;
            break;
        }
        Sleep(100);
    }
    if (got_name) {
        ensure_vdd_resolution(gdi_name);
    } else {
        std::fprintf(stderr, "[aether-vdd] DisplayConfig GDI name not found for TargetId=%u; falling back to size match %ux%u\n",
                     g_vdd_out.TargetId, g_vdd_req_w, g_vdd_req_h);
    }

    for (int attempt = 0; attempt < 10; ++attempt) {
        ComPtr<IDXGIFactory1> factory;
        if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return 0;

        for (UINT a_idx = 0; ; ++a_idx) {
            ComPtr<IDXGIAdapter1> adapter;
            if (FAILED(factory->EnumAdapters1(a_idx, &adapter))) break;
            for (UINT o_idx = 0; ; ++o_idx) {
                ComPtr<IDXGIOutput> output;
                if (FAILED(adapter->EnumOutputs(o_idx, &output))) break;
                DXGI_OUTPUT_DESC desc{};
                output->GetDesc(&desc);
                uint32_t ow = static_cast<uint32_t>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
                uint32_t oh = static_cast<uint32_t>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);
                bool name_match = got_name && (wcscmp(desc.DeviceName, gdi_name) == 0);
                bool size_match = !got_name && (ow == g_vdd_req_w && oh == g_vdd_req_h);
                if (name_match || size_match) {
                    int32_t packed = static_cast<int32_t>((a_idx << 16) | (o_idx & 0xFFFF));
                    std::fprintf(stderr, "[aether-vdd] Matched DXGI adapter=%u output=%u (%ls, %ux%u) -> packed=0x%X\n",
                                 a_idx, o_idx, desc.DeviceName, ow, oh, packed);
                    return packed;
                }
            }
        }
        Sleep(100);
    }
    std::fprintf(stderr, "[aether-vdd] Could not match VDD output on any DXGI adapter (gdi=%ls, req=%ux%u)\n",
                 got_name ? gdi_name : L"<none>", g_vdd_req_w, g_vdd_req_h);
    return 0;
}

bool aether_vdd_get_desktop_rect(int32_t* left, int32_t* top, int32_t* right, int32_t* bottom) {
    if (!g_vdd_attached) return false;
    wchar_t gdi_name[CCHDEVICENAME]{};
    bool got_name = get_gdi_name_for_target(g_vdd_out, gdi_name);

    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return false;

    for (UINT a_idx = 0; ; ++a_idx) {
        ComPtr<IDXGIAdapter1> adapter;
        if (FAILED(factory->EnumAdapters1(a_idx, &adapter))) break;
        for (UINT idx = 0; ; ++idx) {
            ComPtr<IDXGIOutput> output;
            if (FAILED(adapter->EnumOutputs(idx, &output))) break;
            DXGI_OUTPUT_DESC desc{};
            output->GetDesc(&desc);
            uint32_t ow = static_cast<uint32_t>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
            uint32_t oh = static_cast<uint32_t>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);
            bool name_match = got_name && (wcscmp(desc.DeviceName, gdi_name) == 0);
            bool size_match = !got_name && (ow == g_vdd_req_w && oh == g_vdd_req_h);
            if (name_match || size_match) {
                if (left) *left = desc.DesktopCoordinates.left;
                if (top) *top = desc.DesktopCoordinates.top;
                if (right) *right = desc.DesktopCoordinates.right;
                if (bottom) *bottom = desc.DesktopCoordinates.bottom;
                std::fprintf(stderr, "[aether-vdd] Desktop rect: (%ld, %ld) -> (%ld, %ld)\n",
                             desc.DesktopCoordinates.left, desc.DesktopCoordinates.top,
                             desc.DesktopCoordinates.right, desc.DesktopCoordinates.bottom);
                return true;
            }
        }
    }
    return false;
}

void aether_vdd_ping(void) {
    if (g_vdd_handle != INVALID_HANDLE_VALUE && g_vdd_attached) {
        DWORD returned = 0;
        DeviceIoControl(g_vdd_handle, IOCTL_DRIVER_PING, nullptr, 0, nullptr, 0, &returned, nullptr);
    }
}

int32_t aether_vdd_detach(uint32_t /*display_id*/) {
    // Always restore physical monitors BEFORE removing the virtual display so the user
    // is never stranded on a black screen after a session ends.
    if (g_physical_blanked || !g_saved_display_paths.empty()) {
        aether_vdd_set_physical_monitors(true);
    }
    if (g_vdd_handle == INVALID_HANDLE_VALUE) {
        g_vdd_handle = open_sudovda_device();
    }
    if (g_vdd_handle != INVALID_HANDLE_VALUE) {
        SUDOVDA::VIRTUAL_DISPLAY_REMOVE_PARAMS params{ SUDOVDA::AETHER_MONITOR_GUID };
        DWORD returned = 0;
        DeviceIoControl(g_vdd_handle, IOCTL_REMOVE_VIRTUAL_DISPLAY, &params, sizeof(params), nullptr, 0, &returned, nullptr);
        g_vdd_attached = false;
        std::fprintf(stderr, "[aether-vdd] Detached SudoVDA virtual display\n");
        CloseHandle(g_vdd_handle);
        g_vdd_handle = INVALID_HANDLE_VALUE;
    }
    return 0;
}

int32_t aether_vdd_set_physical_monitors(bool enabled) {
    std::lock_guard<std::mutex> lock(g_display_cfg_mu);

    if (enabled) {
        if (!g_physical_blanked && g_saved_display_paths.empty()) {
            return 0;
        }
        LONG rc = ERROR_GEN_FAILURE;
        if (!g_saved_display_paths.empty()) {
            rc = SetDisplayConfig(
                static_cast<UINT32>(g_saved_display_paths.size()),
                g_saved_display_paths.data(),
                static_cast<UINT32>(g_saved_display_modes.size()),
                g_saved_display_modes.data(),
                SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_VIRTUAL_MODE_AWARE
            );
            std::fprintf(stderr, "[aether-vdd] Restore physical monitors (saved topology) -> rc=%ld\n", rc);
        }
        if (rc != ERROR_SUCCESS) {
            // Safe fallback so the user always gets physical screens back
            rc = SetDisplayConfig(0, nullptr, 0, nullptr, SDC_APPLY | SDC_TOPOLOGY_EXTEND);
            std::fprintf(stderr, "[aether-vdd] Restore physical monitors (TOPOLOGY_EXTEND fallback) -> rc=%ld\n", rc);
        }
        g_physical_blanked = false;
        g_saved_display_paths.clear();
        g_saved_display_modes.clear();
        return (rc == ERROR_SUCCESS) ? 0 : -static_cast<int32_t>(rc);
    }

    // Blank physical monitors ONLY while SudoVDA virtual display is active
    if (!g_vdd_attached) {
        std::fprintf(stderr, "[aether-vdd] Refusing to blank physical monitors: VDD not attached\n");
        return -1;
    }
    if (g_physical_blanked) {
        return 0;
    }

    const UINT32 query_flags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    UINT32 path_cnt = 0;
    UINT32 mode_cnt = 0;
    LONG qrc = GetDisplayConfigBufferSizes(query_flags, &path_cnt, &mode_cnt);
    if (qrc != ERROR_SUCCESS || path_cnt == 0) {
        std::fprintf(stderr, "[aether-vdd] GetDisplayConfigBufferSizes failed: %ld\n", qrc);
        return -2;
    }

    std::vector<DISPLAYCONFIG_PATH_INFO> paths(path_cnt);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mode_cnt);
    qrc = QueryDisplayConfig(query_flags, &path_cnt, paths.data(), &mode_cnt, modes.data(), nullptr);
    if (qrc != ERROR_SUCCESS) {
        std::fprintf(stderr, "[aether-vdd] QueryDisplayConfig failed: %ld\n", qrc);
        return -3;
    }
    paths.resize(path_cnt);
    modes.resize(mode_cnt);

    // Find the active SudoVDA virtual display path
    int vdd_idx = -1;
    for (UINT32 i = 0; i < path_cnt; ++i) {
        const auto& p = paths[i];
        if (p.targetInfo.id == g_vdd_out.TargetId &&
            p.targetInfo.adapterId.LowPart == g_vdd_out.AdapterLuid.LowPart &&
            p.targetInfo.adapterId.HighPart == g_vdd_out.AdapterLuid.HighPart) {
            vdd_idx = static_cast<int>(i);
            break;
        }
    }
    if (vdd_idx < 0) {
        std::fprintf(stderr, "[aether-vdd] Refusing to blank physical monitors: VDD path not found in active topology\n");
        return -4;
    }
    if (path_cnt == 1) {
        // Already VDD-only
        g_physical_blanked = true;
        return 0;
    }

    // Snapshot original topology before disabling physical monitors
    g_saved_display_paths = paths;
    g_saved_display_modes = modes;

    // Strategy 1 (preferred on Win10/11): supply ONLY the single active VDD path and its modes,
    // anchored at (0, 0). Windows cleanly turns off all omitted physical paths.
    DISPLAYCONFIG_PATH_INFO only_path = paths[vdd_idx];
    only_path.flags |= DISPLAYCONFIG_PATH_ACTIVE;
    std::vector<DISPLAYCONFIG_MODE_INFO> only_modes;

    auto copy_mode = [&](UINT32 old_idx, bool is_source) -> UINT32 {
        if (old_idx == DISPLAYCONFIG_PATH_MODE_IDX_INVALID || old_idx >= modes.size()) {
            return DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        }
        UINT32 new_idx = static_cast<UINT32>(only_modes.size());
        DISPLAYCONFIG_MODE_INFO m = modes[old_idx];
        if (is_source && m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            m.sourceMode.position.x = 0;
            m.sourceMode.position.y = 0;
        }
        only_modes.push_back(m);
        return new_idx;
    };

    if (only_path.flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE) {
        only_path.sourceInfo.sourceModeInfoIdx = copy_mode(only_path.sourceInfo.sourceModeInfoIdx, true);
        only_path.targetInfo.targetModeInfoIdx = copy_mode(only_path.targetInfo.targetModeInfoIdx, false);
    } else {
        only_path.sourceInfo.modeInfoIdx = copy_mode(only_path.sourceInfo.modeInfoIdx, true);
        only_path.targetInfo.modeInfoIdx = copy_mode(only_path.targetInfo.modeInfoIdx, false);
    }

    // Do NOT pass SDC_SAVE_TO_DATABASE so a hard reboot always restores physical monitors
    LONG arc = SetDisplayConfig(
        1,
        &only_path,
        static_cast<UINT32>(only_modes.size()),
        only_modes.empty() ? nullptr : only_modes.data(),
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_VIRTUAL_MODE_AWARE
    );
    if (arc != ERROR_SUCCESS) {
        std::fprintf(stderr, "[aether-vdd] SetDisplayConfig(single VDD path) failed: %ld; trying fallback\n", arc);
        // Strategy 2 fallback: drop modes & mark physical paths inactive
        std::vector<DISPLAYCONFIG_PATH_INFO> fallback_paths = paths;
        std::vector<DISPLAYCONFIG_MODE_INFO> fallback_modes = modes;
        for (UINT32 i = 0; i < path_cnt; ++i) {
            if (static_cast<int>(i) == vdd_idx) {
                fallback_paths[i].flags |= DISPLAYCONFIG_PATH_ACTIVE;
                const UINT32 sm = (fallback_paths[i].flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE)
                    ? fallback_paths[i].sourceInfo.sourceModeInfoIdx
                    : fallback_paths[i].sourceInfo.modeInfoIdx;
                if (sm != DISPLAYCONFIG_PATH_MODE_IDX_INVALID && sm < fallback_modes.size() &&
                    fallback_modes[sm].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
                    fallback_modes[sm].sourceMode.position.x = 0;
                    fallback_modes[sm].sourceMode.position.y = 0;
                }
            } else {
                fallback_paths[i].flags &= ~DISPLAYCONFIG_PATH_ACTIVE;
                if (fallback_paths[i].flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE) {
                    fallback_paths[i].sourceInfo.sourceModeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    fallback_paths[i].targetInfo.targetModeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                } else {
                    fallback_paths[i].sourceInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    fallback_paths[i].targetInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                }
            }
        }
        arc = SetDisplayConfig(
            static_cast<UINT32>(fallback_paths.size()),
            fallback_paths.data(),
            static_cast<UINT32>(fallback_modes.size()),
            fallback_modes.data(),
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_VIRTUAL_MODE_AWARE
        );
    }
    if (arc != ERROR_SUCCESS) {
        std::fprintf(stderr, "[aether-vdd] SetDisplayConfig(blank physical monitors) failed: %ld\n", arc);
        g_saved_display_paths.clear();
        g_saved_display_modes.clear();
        return -static_cast<int32_t>(arc);
    }

    g_physical_blanked = true;
    std::fprintf(stderr, "[aether-vdd] Privacy mode ON: blanked %u physical monitor(s), VDD active only\n", path_cnt - 1);
    return 0;
}

static bool parse_display_key(const char* id_utf8, DWORD* out_low, LONG* out_high, UINT32* out_tid) {
    if (!id_utf8) return false;
    unsigned long low = 0;
    long high = 0;
    unsigned long tid = 0;
    if (std::sscanf(id_utf8, "%lu_%ld_%lu", &low, &high, &tid) != 3) return false;
    *out_low = static_cast<DWORD>(low);
    *out_high = static_cast<LONG>(high);
    *out_tid = static_cast<UINT32>(tid);
    return true;
}

static bool path_matches_key(const DISPLAYCONFIG_PATH_INFO& p, DWORD low, LONG high, UINT32 tid) {
    return p.targetInfo.adapterId.LowPart == low &&
           p.targetInfo.adapterId.HighPart == high &&
           p.targetInfo.id == tid;
}

static bool key_in_csv(const char* csv, const std::string& key) {
    if (!csv || !csv[0]) return false;
    std::string haystack = ",";
    haystack += csv;
    haystack += ",";
    std::string needle = ",";
    needle += key;
    needle += ",";
    return haystack.find(needle) != std::string::npos;
}

static void json_escape_append_local(std::string& out, const char* s) {
    if (!s) return;
    for (const char* p = s; *p; ++p) {
        unsigned char c = static_cast<unsigned char>(*p);
        if (c == '"' || c == '\\') {
            out.push_back('\\');
            out.push_back(static_cast<char>(c));
        } else if (c >= 0x20) {
            out.push_back(static_cast<char>(c));
        }
    }
}

int32_t aether_display_get_saved_disabled_json(const char* active_ids_csv, char* out_json_utf8, uint32_t out_cap) {
    if (!out_json_utf8 || out_cap < 2) return -1;
    out_json_utf8[0] = '\0';
    std::lock_guard<std::mutex> lock(g_display_cfg_mu);
    if (g_saved_display_paths.empty()) return 0;

    std::string json;
    int disp_num = 0;
    for (const auto& p : g_saved_display_paths) {
        ++disp_num;
        // Skip SudoVDA virtual display if it happened to be in the snapshot
        if (g_vdd_attached &&
            p.targetInfo.id == g_vdd_out.TargetId &&
            p.targetInfo.adapterId.LowPart == g_vdd_out.AdapterLuid.LowPart &&
            p.targetInfo.adapterId.HighPart == g_vdd_out.AdapterLuid.HighPart) {
            continue;
        }
        char key_buf[64]{};
        std::snprintf(key_buf, sizeof(key_buf), "%lu_%ld_%u",
                      static_cast<unsigned long>(p.targetInfo.adapterId.LowPart),
                      static_cast<long>(p.targetInfo.adapterId.HighPart),
                      p.targetInfo.id);
        if (key_in_csv(active_ids_csv, key_buf)) continue;

        UINT32 w = 0, h = 0;
        INT32 left = 0, top = 0;
        const UINT32 sm = (p.flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE)
            ? p.sourceInfo.sourceModeInfoIdx
            : p.sourceInfo.modeInfoIdx;
        if (sm != DISPLAYCONFIG_PATH_MODE_IDX_INVALID && sm < g_saved_display_modes.size() &&
            g_saved_display_modes[sm].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            w = g_saved_display_modes[sm].sourceMode.width;
            h = g_saved_display_modes[sm].sourceMode.height;
            left = g_saved_display_modes[sm].sourceMode.position.x;
            top = g_saved_display_modes[sm].sourceMode.position.y;
        }

        char name_utf8[160]{};
        DISPLAYCONFIG_TARGET_DEVICE_NAME tgt{};
        tgt.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        tgt.header.size = sizeof(tgt);
        tgt.header.adapterId = p.targetInfo.adapterId;
        tgt.header.id = p.targetInfo.id;
        if (DisplayConfigGetDeviceInfo(&tgt.header) == ERROR_SUCCESS &&
            tgt.flags.friendlyNameFromEdid &&
            tgt.monitorFriendlyDeviceName[0] != L'\0') {
            WideCharToMultiByte(CP_UTF8, 0, tgt.monitorFriendlyDeviceName, -1, name_utf8, sizeof(name_utf8), nullptr, nullptr);
        } else {
            std::snprintf(name_utf8, sizeof(name_utf8), "Display %d", disp_num);
        }

        if (!json.empty()) json.push_back(',');
        char item[256]{};
        std::snprintf(
            item,
            sizeof(item),
            "{\"index\":%u,\"id\":\"%s\",\"width\":%u,\"height\":%u,\"left\":%d,\"top\":%d,\"is_primary\":%s,\"is_virtual\":false,\"enabled\":false,\"name\":\"",
            9000u + static_cast<unsigned>(disp_num),
            key_buf,
            w,
            h,
            left,
            top,
            (left == 0 && top == 0) ? "true" : "false"
        );
        json.append(item);
        json_escape_append_local(json, name_utf8);
        json.append("\"}");
    }

    if (json.size() >= out_cap) return -3;
    std::memcpy(out_json_utf8, json.data(), json.size());
    out_json_utf8[json.size()] = '\0';
    return static_cast<int32_t>(json.size());
}

int32_t aether_display_set_enabled(const char* id_utf8, bool enabled) {
    DWORD key_low = 0;
    LONG key_high = 0;
    UINT32 key_tid = 0;
    if (!parse_display_key(id_utf8, &key_low, &key_high, &key_tid)) {
        return -1;
    }

    std::lock_guard<std::mutex> lock(g_display_cfg_mu);
    const UINT32 query_flags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    UINT32 path_cnt = 0, mode_cnt = 0;
    if (GetDisplayConfigBufferSizes(query_flags, &path_cnt, &mode_cnt) != ERROR_SUCCESS || path_cnt == 0) {
        return -2;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> cur_paths(path_cnt);
    std::vector<DISPLAYCONFIG_MODE_INFO> cur_modes(mode_cnt);
    if (QueryDisplayConfig(query_flags, &path_cnt, cur_paths.data(), &mode_cnt, cur_modes.data(), nullptr) != ERROR_SUCCESS) {
        return -3;
    }
    cur_paths.resize(path_cnt);
    cur_modes.resize(mode_cnt);

    // Snapshot original topology on first modification so disconnect always restores everything
    if (g_saved_display_paths.empty()) {
        g_saved_display_paths = cur_paths;
        g_saved_display_modes = cur_modes;
    }

    // Build filtered active path list from current + saved snapshot
    std::vector<DISPLAYCONFIG_PATH_INFO> out_paths;
    std::vector<DISPLAYCONFIG_MODE_INFO> out_modes;
    auto append_path_with_modes = [&](const DISPLAYCONFIG_PATH_INFO& src_path,
                                      const std::vector<DISPLAYCONFIG_MODE_INFO>& src_modes) {
        DISPLAYCONFIG_PATH_INFO p = src_path;
        p.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        auto copy_mode = [&](UINT32 old_idx) -> UINT32 {
            if (old_idx == DISPLAYCONFIG_PATH_MODE_IDX_INVALID || old_idx >= src_modes.size()) {
                return DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            }
            UINT32 new_idx = static_cast<UINT32>(out_modes.size());
            out_modes.push_back(src_modes[old_idx]);
            return new_idx;
        };
        if (p.flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE) {
            p.sourceInfo.sourceModeInfoIdx = copy_mode(p.sourceInfo.sourceModeInfoIdx);
            p.targetInfo.targetModeInfoIdx = copy_mode(p.targetInfo.targetModeInfoIdx);
        } else {
            p.sourceInfo.modeInfoIdx = copy_mode(p.sourceInfo.modeInfoIdx);
            p.targetInfo.modeInfoIdx = copy_mode(p.targetInfo.modeInfoIdx);
        }
        out_paths.push_back(p);
    };

    bool already_active = false;
    for (const auto& p : cur_paths) {
        bool is_target = path_matches_key(p, key_low, key_high, key_tid);
        if (is_target) {
            already_active = true;
            if (!enabled) continue;
        }
        append_path_with_modes(p, cur_modes);
    }

    if (enabled && !already_active) {
        bool found = false;
        for (const auto& p : g_saved_display_paths) {
            if (path_matches_key(p, key_low, key_high, key_tid)) {
                append_path_with_modes(p, g_saved_display_modes);
                found = true;
                break;
            }
        }
        if (!found) {
            return -4;
        }
    }

    // Safety guard: never turn off the last remaining active display
    if (out_paths.empty()) {
        std::fprintf(stderr, "[aether-vdd] Refusing to disable last active display (%s)\n", id_utf8);
        return -10;
    }

    // Ensure at least one active source sits at (0, 0) as primary
    bool has_origin = false;
    for (const auto& p : out_paths) {
        const UINT32 sm = (p.flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE)
            ? p.sourceInfo.sourceModeInfoIdx
            : p.sourceInfo.modeInfoIdx;
        if (sm != DISPLAYCONFIG_PATH_MODE_IDX_INVALID && sm < out_modes.size() &&
            out_modes[sm].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            if (out_modes[sm].sourceMode.position.x == 0 && out_modes[sm].sourceMode.position.y == 0) {
                has_origin = true;
                break;
            }
        }
    }
    if (!has_origin) {
        const UINT32 sm = (out_paths[0].flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE)
            ? out_paths[0].sourceInfo.sourceModeInfoIdx
            : out_paths[0].sourceInfo.modeInfoIdx;
        if (sm != DISPLAYCONFIG_PATH_MODE_IDX_INVALID && sm < out_modes.size() &&
            out_modes[sm].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            const LONG dx = out_modes[sm].sourceMode.position.x;
            const LONG dy = out_modes[sm].sourceMode.position.y;
            for (auto& m : out_modes) {
                if (m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
                    m.sourceMode.position.x -= dx;
                    m.sourceMode.position.y -= dy;
                }
            }
        }
    }

    LONG arc = SetDisplayConfig(
        static_cast<UINT32>(out_paths.size()),
        out_paths.data(),
        static_cast<UINT32>(out_modes.size()),
        out_modes.empty() ? nullptr : out_modes.data(),
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_VIRTUAL_MODE_AWARE
    );
    std::fprintf(stderr, "[aether-vdd] SetDisplayEnabled(%s, %d) -> active=%zu rc=%ld\n",
                 id_utf8, enabled ? 1 : 0, out_paths.size(), arc);
    if (arc != ERROR_SUCCESS) {
        return -static_cast<int32_t>(arc);
    }

    // Track whether all physical monitors from snapshot are now off
    size_t physical_active = 0;
    for (const auto& p : out_paths) {
        bool is_vdd = g_vdd_attached &&
                      p.targetInfo.id == g_vdd_out.TargetId &&
                      p.targetInfo.adapterId.LowPart == g_vdd_out.AdapterLuid.LowPart &&
                      p.targetInfo.adapterId.HighPart == g_vdd_out.AdapterLuid.HighPart;
        if (!is_vdd) ++physical_active;
    }
    g_physical_blanked = (physical_active == 0 && g_vdd_attached);
    return 0;
}

}
