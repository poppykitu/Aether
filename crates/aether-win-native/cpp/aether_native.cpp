#include "aether_native.h"
#include <windows.h>
#include <winioctl.h>
#include <setupapi.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>
#include <mutex>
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
    if (g_physical_blanked) {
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

    UINT32 path_cnt = 0;
    UINT32 mode_cnt = 0;
    LONG qrc = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &path_cnt, &mode_cnt);
    if (qrc != ERROR_SUCCESS || path_cnt == 0) {
        std::fprintf(stderr, "[aether-vdd] GetDisplayConfigBufferSizes failed: %ld\n", qrc);
        return -2;
    }

    std::vector<DISPLAYCONFIG_PATH_INFO> paths(path_cnt);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mode_cnt);
    qrc = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &path_cnt, paths.data(), &mode_cnt, modes.data(), nullptr);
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

    // Build VDD-only topology and anchor its source position to (0, 0) as primary
    std::vector<DISPLAYCONFIG_PATH_INFO> blank_paths = paths;
    std::vector<DISPLAYCONFIG_MODE_INFO> blank_modes = modes;
    for (UINT32 i = 0; i < path_cnt; ++i) {
        if (static_cast<int>(i) == vdd_idx) {
            blank_paths[i].flags |= DISPLAYCONFIG_PATH_ACTIVE;
            const UINT32 sm_idx = blank_paths[i].sourceInfo.modeInfoIdx;
            if (sm_idx != DISPLAYCONFIG_PATH_MODE_IDX_INVALID && sm_idx < blank_modes.size() &&
                blank_modes[sm_idx].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
                blank_modes[sm_idx].sourceMode.position.x = 0;
                blank_modes[sm_idx].sourceMode.position.y = 0;
            }
        } else {
            blank_paths[i].flags &= ~DISPLAYCONFIG_PATH_ACTIVE;
        }
    }

    // Do NOT pass SDC_SAVE_TO_DATABASE so a hard reboot always restores physical monitors
    LONG arc = SetDisplayConfig(
        static_cast<UINT32>(blank_paths.size()),
        blank_paths.data(),
        static_cast<UINT32>(blank_modes.size()),
        blank_modes.data(),
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_VIRTUAL_MODE_AWARE
    );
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

}
