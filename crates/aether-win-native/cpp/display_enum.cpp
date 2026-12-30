#include "aether_native.h"
#include <dxgi.h>
#include <windows.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>

using Microsoft::WRL::ComPtr;

static void copy_utf8_name(const wchar_t* wide, char* dst, size_t cap) {
    if (!dst || cap == 0) return;
    dst[0] = '\0';
    if (!wide || wide[0] == L'\0') return;
    int n = WideCharToMultiByte(CP_UTF8, 0, wide, -1, dst, static_cast<int>(cap), nullptr, nullptr);
    if (n <= 0) {
        dst[0] = '\0';
    }
    dst[cap - 1] = '\0';
}

extern "C" {

int32_t aether_capture_list_displays(AetherDxgiDisplayInfo* out_items, uint32_t cap) {
    if (!out_items || cap == 0) return 0;

    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) {
        return -1;
    }

    uint32_t count = 0;
    for (UINT adapter_idx = 0;; ++adapter_idx) {
        ComPtr<IDXGIAdapter1> adapter;
        if (FAILED(factory->EnumAdapters1(adapter_idx, &adapter))) {
            break;
        }
        for (UINT out_idx = 0;; ++out_idx) {
            ComPtr<IDXGIOutput> output;
            if (FAILED(adapter->EnumOutputs(out_idx, &output))) {
                break;
            }
            DXGI_OUTPUT_DESC desc{};
            if (FAILED(output->GetDesc(&desc)) || !desc.AttachedToDesktop) {
                continue;
            }
            if (count >= cap) {
                return static_cast<int32_t>(count);
            }

            AetherDxgiDisplayInfo item{};
            item.output_index = ((adapter_idx & 0xFFFFu) << 16) | (out_idx & 0xFFFFu);
            long w = desc.DesktopCoordinates.right - desc.DesktopCoordinates.left;
            long h = desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top;
            item.width = w > 0 ? static_cast<uint32_t>(w) : 0;
            item.height = h > 0 ? static_cast<uint32_t>(h) : 0;

            MONITORINFOEXW mi{};
            mi.cbSize = sizeof(mi);
            if (desc.Monitor && GetMonitorInfoW(desc.Monitor, &mi)) {
                item.is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
                copy_utf8_name(mi.szDevice, item.name, sizeof(item.name));
            } else {
                item.is_primary = (desc.DesktopCoordinates.left == 0 && desc.DesktopCoordinates.top == 0);
                copy_utf8_name(desc.DeviceName, item.name, sizeof(item.name));
            }

            if (item.name[0] == '\0') {
                std::snprintf(item.name, sizeof(item.name), "Display %u", count + 1);
            }
            out_items[count++] = item;
        }
    }
    return static_cast<int32_t>(count);
}

} // extern "C"
