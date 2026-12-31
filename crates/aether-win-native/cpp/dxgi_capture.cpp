#include "aether_native.h"
#include "desktop_switch.hpp"
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <algorithm>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <functional>
#include <mutex>
#include <thread>
#include <vector>

using Microsoft::WRL::ComPtr;

static constexpr uint32_t MAX_CURSOR_DIM = 128;

struct AetherCaptureCtx {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGIOutput1> output1;
    ComPtr<IDXGIOutputDuplication> duplication;
    ComPtr<ID3D11Texture2D> current_texture;
    ComPtr<ID3D11Texture2D> composited_texture;
    ComPtr<ID3D11Texture2D> last_frame_texture;
    ComPtr<ID3D11Texture2D> cursor_staging;
    uint32_t output_index = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    RECT desktop_rect{ 0, 0, 0, 0 };
    bool frame_acquired = false;
    bool has_emitted_frame = false;
    wchar_t desktop_name[128]{};
    ULONGLONG last_desktop_check_ms = 0;

    // Cached DXGI hardware cursor state
    bool cursor_visible = false;
    int32_t cursor_x = 0;
    int32_t cursor_y = 0;
    uint32_t cursor_w = 0;
    uint32_t cursor_h = 0;
    uint32_t cursor_pitch = 0;
    uint32_t cursor_type = 0;
    POINT cursor_hotspot{ 0, 0 };
    std::vector<uint8_t> cursor_shape;
    std::vector<uint8_t> shape_scratch;
    std::mutex cursor_rgba_mu;
    uint64_t cursor_shape_gen = 0;
    uint32_t cursor_rgba_w = 0;
    uint32_t cursor_rgba_h = 0;
    uint32_t cursor_rgba_hx = 0;
    uint32_t cursor_rgba_hy = 0;
    std::vector<uint8_t> cursor_rgba;

    // Dedicated clean OS thread (zero USER32 window/hook history) so SetThreadDesktop,
    // DuplicateOutput, AcquireNextFrame, and ReleaseFrame ALWAYS run on the exact same
    // thread attached to Default or Winlogon (fixes UAC/Lock Screen freezing after frame 1).
    std::mutex worker_mu;
    std::condition_variable worker_cv;
    std::condition_variable worker_done_cv;
    std::function<void()> pending_task;
    bool worker_stop = false;
    bool worker_busy = false;
    std::thread worker_thread;

    template <typename Fn>
    void run_on_worker(Fn&& fn) {
        std::unique_lock<std::mutex> lock(worker_mu);
        pending_task = std::forward<Fn>(fn);
        worker_busy = true;
        worker_cv.notify_one();
        worker_done_cv.wait(lock, [this]() { return !worker_busy; });
    }

    void start_worker() {
        worker_thread = std::thread([this]() {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            for (;;) {
                std::function<void()> task;
                {
                    std::unique_lock<std::mutex> lock(worker_mu);
                    worker_cv.wait(lock, [this]() { return worker_stop || static_cast<bool>(pending_task); });
                    if (worker_stop && !pending_task) break;
                    task = std::move(pending_task);
                    pending_task = nullptr;
                }
                if (task) task();
                {
                    std::lock_guard<std::mutex> lock(worker_mu);
                    worker_busy = false;
                }
                worker_done_cv.notify_one();
            }
        });
    }

    void stop_worker() {
        if (!worker_thread.joinable()) return;
        {
            std::lock_guard<std::mutex> lock(worker_mu);
            worker_stop = true;
        }
        worker_cv.notify_one();
        worker_thread.join();
    }
};

static void ensure_compositing_resources(AetherCaptureCtx* ctx, ID3D11Texture2D* src) {
    if (!ctx->composited_texture) {
        D3D11_TEXTURE2D_DESC td{};
        src->GetDesc(&td);
        td.Usage = D3D11_USAGE_DEFAULT;
        td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        td.CPUAccessFlags = 0;
        td.MiscFlags = 0;
        ctx->device->CreateTexture2D(&td, nullptr, &ctx->composited_texture);
    }
    if (!ctx->last_frame_texture) {
        D3D11_TEXTURE2D_DESC td{};
        src->GetDesc(&td);
        td.Usage = D3D11_USAGE_DEFAULT;
        td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        td.CPUAccessFlags = 0;
        td.MiscFlags = 0;
        ctx->device->CreateTexture2D(&td, nullptr, &ctx->last_frame_texture);
    }
    if (!ctx->cursor_staging) {
        D3D11_TEXTURE2D_DESC sd{};
        sd.Width = MAX_CURSOR_DIM;
        sd.Height = MAX_CURSOR_DIM;
        sd.MipLevels = 1;
        sd.ArraySize = 1;
        sd.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        sd.SampleDesc.Count = 1;
        sd.Usage = D3D11_USAGE_STAGING;
        sd.BindFlags = 0;
        sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ | D3D11_CPU_ACCESS_WRITE;
        ctx->device->CreateTexture2D(&sd, nullptr, &ctx->cursor_staging);
    }
}

static void init_fallback_arrow_cursor(AetherCaptureCtx* ctx) {
    // 16x22 crisp white arrow with black outline in BGRA
    static const char* kArrow[22] = {
        "X...............",
        "XX..............",
        "XOX.............",
        "XOOX............",
        "XOOOX...........",
        "XOOOOX..........",
        "XOOOOOX.........",
        "XOOOOOOX........",
        "XOOOOOOOX.......",
        "XOOOOOOOOX......",
        "XOOOOOOOOOX.....",
        "XOOOOOOXXXXX....",
        "XOOOXOOX........",
        "XOOX.XOOX.......",
        "XOX..XOOX.......",
        "XX....XOOX......",
        "X.....XOOX......",
        ".......XX.......",
        "................",
        "................",
        "................",
        "................"
    };
    ctx->cursor_w = 16;
    ctx->cursor_h = 22;
    ctx->cursor_pitch = 16 * 4;
    ctx->cursor_type = DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR;
    ctx->cursor_hotspot = { 0, 0 };
    ctx->cursor_shape.assign(16 * 22 * 4, 0);
    for (uint32_t y = 0; y < 22; ++y) {
        for (uint32_t x = 0; x < 16; ++x) {
            char c = kArrow[y][x];
            uint8_t* p = &ctx->cursor_shape[(y * 16 + x) * 4];
            if (c == 'X') {
                p[0] = 0; p[1] = 0; p[2] = 0; p[3] = 255;
            } else if (c == 'O') {
                p[0] = 255; p[1] = 255; p[2] = 255; p[3] = 255;
            }
        }
    }
}

static void composite_cursor(AetherCaptureCtx* ctx) {
    if (!ctx->cursor_visible || !ctx->composited_texture || !ctx->cursor_staging) return;
    if (ctx->cursor_shape.empty() || ctx->cursor_w == 0 || ctx->cursor_h == 0) {
        init_fallback_arrow_cursor(ctx);
    }

    const int32_t draw_x = ctx->cursor_x;
    const int32_t draw_y = ctx->cursor_y;
    const int32_t cw = static_cast<int32_t>(std::min(ctx->cursor_w, MAX_CURSOR_DIM));
    const int32_t ch = static_cast<int32_t>(std::min(ctx->cursor_h, MAX_CURSOR_DIM));

    const int32_t x0 = std::max<int32_t>(0, draw_x);
    const int32_t y0 = std::max<int32_t>(0, draw_y);
    const int32_t x1 = std::min<int32_t>(static_cast<int32_t>(ctx->width), draw_x + cw);
    const int32_t y1 = std::min<int32_t>(static_cast<int32_t>(ctx->height), draw_y + ch);
    if (x1 <= x0 || y1 <= y0) return;

    const UINT copy_w = static_cast<UINT>(x1 - x0);
    const UINT copy_h = static_cast<UINT>(y1 - y0);

    D3D11_BOX src_box{ static_cast<UINT>(x0), static_cast<UINT>(y0), 0, static_cast<UINT>(x1), static_cast<UINT>(y1), 1 };
    ctx->context->CopySubresourceRegion(ctx->cursor_staging.Get(), 0, 0, 0, 0, ctx->composited_texture.Get(), 0, &src_box);

    D3D11_MAPPED_SUBRESOURCE mapped{};
    if (FAILED(ctx->context->Map(ctx->cursor_staging.Get(), 0, D3D11_MAP_READ_WRITE, 0, &mapped))) {
        return;
    }

    uint8_t* dst_base = static_cast<uint8_t*>(mapped.pData);
    for (UINT row = 0; row < copy_h; ++row) {
        const int32_t sy = (y0 - draw_y) + static_cast<int32_t>(row);
        uint8_t* dst_row = dst_base + row * mapped.RowPitch;
        for (UINT col = 0; col < copy_w; ++col) {
            const int32_t sx = (x0 - draw_x) + static_cast<int32_t>(col);
            uint8_t* d = dst_row + col * 4;
            if (ctx->cursor_type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME) {
                const uint32_t half_h = ctx->cursor_h / 2;
                if (sy < static_cast<int32_t>(half_h)) {
                    const uint8_t bit_mask = static_cast<uint8_t>(0x80 >> (sx & 7));
                    const uint8_t and_byte = ctx->cursor_shape[sy * ctx->cursor_pitch + (sx >> 3)];
                    const uint8_t xor_byte = ctx->cursor_shape[(sy + half_h) * ctx->cursor_pitch + (sx >> 3)];
                    const bool and_bit = (and_byte & bit_mask) != 0;
                    const bool xor_bit = (xor_byte & bit_mask) != 0;
                    if (!and_bit && !xor_bit) {
                        d[0] = 0; d[1] = 0; d[2] = 0;
                    } else if (!and_bit && xor_bit) {
                        d[0] = 255; d[1] = 255; d[2] = 255;
                    } else if (and_bit && xor_bit) {
                        d[0] ^= 255; d[1] ^= 255; d[2] ^= 255;
                    }
                }
            } else {
                const uint8_t* s = &ctx->cursor_shape[sy * ctx->cursor_pitch + sx * 4];
                if (ctx->cursor_type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR) {
                    if (s[3] != 0) {
                        d[0] ^= s[0]; d[1] ^= s[1]; d[2] ^= s[2];
                    } else {
                        d[0] = s[0]; d[1] = s[1]; d[2] = s[2];
                    }
                } else {
                    const uint32_t a = s[3];
                    if (a == 255) {
                        d[0] = s[0]; d[1] = s[1]; d[2] = s[2];
                    } else if (a > 0) {
                        const uint32_t inv = 255 - a;
                        d[0] = static_cast<uint8_t>((s[0] * a + d[0] * inv) / 255);
                        d[1] = static_cast<uint8_t>((s[1] * a + d[1] * inv) / 255);
                        d[2] = static_cast<uint8_t>((s[2] * a + d[2] * inv) / 255);
                    }
                }
            }
        }
    }

    ctx->context->Unmap(ctx->cursor_staging.Get(), 0);
    D3D11_BOX back_box{ 0, 0, 0, copy_w, copy_h, 1 };
    ctx->context->CopySubresourceRegion(ctx->composited_texture.Get(), 0, static_cast<UINT>(x0), static_cast<UINT>(y0), 0, ctx->cursor_staging.Get(), 0, &back_box);
}

static void json_escape_append(std::string& out, const char* s) {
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

static bool lookup_display_info_by_gdi(const wchar_t* gdi_device_name, char* out_name, int out_name_cap, char* out_id, int out_id_cap) {
    if (!gdi_device_name) return false;
    const UINT32 qflags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    UINT path_cnt = 0, mode_cnt = 0;
    if (GetDisplayConfigBufferSizes(qflags, &path_cnt, &mode_cnt) != ERROR_SUCCESS) {
        return false;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(path_cnt);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mode_cnt);
    if (QueryDisplayConfig(qflags, &path_cnt, paths.data(), &mode_cnt, modes.data(), nullptr) != ERROR_SUCCESS) {
        return false;
    }
    for (const auto& p : paths) {
        DISPLAYCONFIG_SOURCE_DEVICE_NAME src{};
        src.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        src.header.size = sizeof(src);
        src.header.adapterId = p.sourceInfo.adapterId;
        src.header.id = p.sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&src.header) != ERROR_SUCCESS) continue;
        if (wcscmp(src.viewGdiDeviceName, gdi_device_name) != 0) continue;

        if (out_id && out_id_cap > 0) {
            std::snprintf(out_id, out_id_cap, "%lu_%ld_%u",
                          static_cast<unsigned long>(p.targetInfo.adapterId.LowPart),
                          static_cast<long>(p.targetInfo.adapterId.HighPart),
                          p.targetInfo.id);
        }

        DISPLAYCONFIG_TARGET_DEVICE_NAME tgt{};
        tgt.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        tgt.header.size = sizeof(tgt);
        tgt.header.adapterId = p.targetInfo.adapterId;
        tgt.header.id = p.targetInfo.id;
        if (out_name && out_name_cap > 0 &&
            DisplayConfigGetDeviceInfo(&tgt.header) == ERROR_SUCCESS &&
            tgt.flags.friendlyNameFromEdid &&
            tgt.monitorFriendlyDeviceName[0] != L'\0') {
            int n = WideCharToMultiByte(CP_UTF8, 0, tgt.monitorFriendlyDeviceName, -1, out_name, out_name_cap, nullptr, nullptr);
            return n > 1;
        }
        return false;
    }
    return false;
}

extern "C" {

int32_t aether_list_displays(char* out_json_utf8, uint32_t out_cap) {
    if (!out_json_utf8 || out_cap < 4) return -1;
    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) {
        return -2;
    }
    const int32_t vdd_idx = aether_vdd_get_dxgi_output_index();
    std::string json;
    std::string active_ids_csv;
    json.reserve(768);
    json.push_back('[');
    bool first = true;
    int display_num = 0;

    ComPtr<IDXGIAdapter1> adapter;
    for (UINT a = 0; factory->EnumAdapters1(a, &adapter) != DXGI_ERROR_NOT_FOUND; ++a) {
        ComPtr<IDXGIOutput> output;
        for (UINT o = 0; adapter->EnumOutputs(o, &output) != DXGI_ERROR_NOT_FOUND; ++o) {
            DXGI_OUTPUT_DESC desc{};
            if (FAILED(output->GetDesc(&desc)) || !desc.AttachedToDesktop) {
                output.Reset();
                continue;
            }
            const LONG w = desc.DesktopCoordinates.right - desc.DesktopCoordinates.left;
            const LONG h = desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top;
            if (w <= 0 || h <= 0) {
                output.Reset();
                continue;
            }
            ++display_num;
            const uint32_t packed_idx = (static_cast<uint32_t>(a) << 16) | static_cast<uint32_t>(o);
            const bool is_primary = (desc.DesktopCoordinates.left == 0 && desc.DesktopCoordinates.top == 0);
            const bool is_virtual = (vdd_idx >= 0 && static_cast<uint32_t>(vdd_idx) == packed_idx);

            char name_utf8[160]{};
            char id_utf8[64]{};
            bool got_name = lookup_display_info_by_gdi(desc.DeviceName, name_utf8, sizeof(name_utf8), id_utf8, sizeof(id_utf8));
            if (is_virtual) {
                std::snprintf(name_utf8, sizeof(name_utf8), "Aether Virtual Display");
                if (!id_utf8[0]) std::snprintf(id_utf8, sizeof(id_utf8), "vdd");
            } else if (!got_name) {
                char gdi_utf8[96]{};
                WideCharToMultiByte(CP_UTF8, 0, desc.DeviceName, -1, gdi_utf8, sizeof(gdi_utf8), nullptr, nullptr);
                if (gdi_utf8[0] != '\0') {
                    std::snprintf(name_utf8, sizeof(name_utf8), "Display %d (%s)", display_num, gdi_utf8);
                } else {
                    std::snprintf(name_utf8, sizeof(name_utf8), "Display %d", display_num);
                }
            }
            if (id_utf8[0]) {
                if (!active_ids_csv.empty()) active_ids_csv.push_back(',');
                active_ids_csv.append(id_utf8);
            }

            if (!first) json.push_back(',');
            first = false;
            char item[320]{};
            std::snprintf(
                item,
                sizeof(item),
                "{\"index\":%u,\"id\":\"%s\",\"width\":%ld,\"height\":%ld,\"left\":%ld,\"top\":%ld,\"is_primary\":%s,\"is_virtual\":%s,\"enabled\":true,\"name\":\"",
                packed_idx,
                id_utf8,
                w,
                h,
                desc.DesktopCoordinates.left,
                desc.DesktopCoordinates.top,
                is_primary ? "true" : "false",
                is_virtual ? "true" : "false"
            );
            json.append(item);
            json_escape_append(json, name_utf8);
            json.append("\"}");
            output.Reset();
        }
        adapter.Reset();
    }

    char disabled_buf[4096]{};
    int32_t dlen = aether_display_get_saved_disabled_json(active_ids_csv.c_str(), disabled_buf, sizeof(disabled_buf));
    if (dlen > 0) {
        if (!first) json.push_back(',');
        json.append(disabled_buf, static_cast<size_t>(dlen));
    }

    json.push_back(']');
    if (json.size() >= out_cap) return -3;
    std::memcpy(out_json_utf8, json.data(), json.size());
    out_json_utf8[json.size()] = '\0';
    return static_cast<int32_t>(json.size());
}

static bool capture_create_impl(AetherCaptureCtx* ctx, uint32_t output_index) {
    aether_sync_thread_to_input_desktop();

    const UINT adapter_idx = (output_index >> 16) & 0xFFFF;
    const UINT out_idx = output_index & 0xFFFF;

    ComPtr<IDXGIFactory1> factory;
    ComPtr<IDXGIAdapter1> chosen_adapter;
    if (SUCCEEDED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) {
        factory->EnumAdapters1(adapter_idx, &chosen_adapter);
    }

    UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    D3D_FEATURE_LEVEL fl;
    HRESULT hr = D3D11CreateDevice(
        chosen_adapter.Get(),
        chosen_adapter ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_HARDWARE,
        nullptr, flags,
        nullptr, 0, D3D11_SDK_VERSION,
        &ctx->device, &fl, &ctx->context
    );
    if (FAILED(hr)) {
        return false;
    }

    ComPtr<IDXGIDevice> dxgi_dev;
    ComPtr<IDXGIAdapter> adapter;
    ComPtr<IDXGIOutput> output;
    ComPtr<IDXGIOutput1> output1;

    if (FAILED(ctx->device.As(&dxgi_dev)) ||
        FAILED(dxgi_dev->GetAdapter(&adapter)) ||
        FAILED(adapter->EnumOutputs(out_idx, &output)) ||
        FAILED(output.As(&output1))) {
        return false;
    }

    DXGI_OUTPUT_DESC desc{};
    output->GetDesc(&desc);
    ctx->output_index = output_index;
    ctx->output1 = output1;
    ctx->desktop_rect = desc.DesktopCoordinates;
    ctx->width = static_cast<uint32_t>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
    ctx->height = static_cast<uint32_t>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);

    aether_sync_thread_to_input_desktop();
    aether_get_input_desktop_name(ctx->desktop_name, 128);

    hr = output1->DuplicateOutput(ctx->device.Get(), &ctx->duplication);
    if (FAILED(hr)) {
        fprintf(stderr, "aether_capture_create: DuplicateOutput failed hr=0x%08lX\n",
                static_cast<unsigned long>(hr));
        return false;
    }
    return true;
}

AetherCaptureCtx* aether_capture_create(uint32_t output_index) {
    auto* ctx = new AetherCaptureCtx();
    ctx->start_worker();
    bool ok = false;
    ctx->run_on_worker([&]() {
        ok = capture_create_impl(ctx, output_index);
    });
    if (!ok) {
        ctx->stop_worker();
        delete ctx;
        return nullptr;
    }
    return ctx;
}

static int32_t capture_acquire_impl(
    AetherCaptureCtx* ctx,
    uint32_t timeout_ms,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
) {
    if (!ctx || !ctx->duplication) return -1;

    // Proactively detect Default <-> Winlogon (UAC / Lock Screen) switches every 30ms.
    ULONGLONG now_ms = GetTickCount64();
    if (now_ms - ctx->last_desktop_check_ms >= 30) {
        ctx->last_desktop_check_ms = now_ms;
        wchar_t cur_desk[128]{};
        if (aether_get_input_desktop_name(cur_desk, 128) &&
            ctx->desktop_name[0] != L'\0' &&
            _wcsicmp(cur_desk, ctx->desktop_name) != 0) {
            return -2;
        }
    }

    aether_sync_thread_to_input_desktop();

    if (ctx->frame_acquired) {
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
    }

    DXGI_OUTDUPL_FRAME_INFO info{};
    ComPtr<IDXGIResource> res;
    HRESULT hr = ctx->duplication->AcquireNextFrame(timeout_ms, &info, &res);
    if (hr == DXGI_ERROR_WAIT_TIMEOUT) {
        // Also check desktop switch on every idle timeout so Winlogon <-> Default never lags.
        wchar_t cur_desk[128]{};
        if (aether_get_input_desktop_name(cur_desk, 128) &&
            ctx->desktop_name[0] != L'\0' &&
            _wcsicmp(cur_desk, ctx->desktop_name) != 0) {
            return -2;
        }
        return 1;
    }
    if (FAILED(hr)) {
        return -2; // e.g., DXGI_ERROR_ACCESS_LOST on UAC/mode change
    }

    ctx->frame_acquired = true;
    if (FAILED(res.As(&ctx->current_texture))) {
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
        return -3;
    }

    const bool prev_cursor_visible = ctx->cursor_visible;
    const int32_t prev_cursor_x = ctx->cursor_x;
    const int32_t prev_cursor_y = ctx->cursor_y;

    if (info.LastMouseUpdateTime.QuadPart != 0) {
        ctx->cursor_visible = info.PointerPosition.Visible != FALSE;
        ctx->cursor_x = info.PointerPosition.Position.x;
        ctx->cursor_y = info.PointerPosition.Position.y;
    }
    const bool cursor_changed = (info.PointerShapeBufferSize > 0) ||
        (info.LastMouseUpdateTime.QuadPart != 0 &&
         (prev_cursor_visible != ctx->cursor_visible ||
          prev_cursor_x != ctx->cursor_x ||
          prev_cursor_y != ctx->cursor_y));
    const bool image_updated = (info.LastPresentTime.QuadPart != 0) || (info.AccumulatedFrames > 0);

    if (ctx->has_emitted_frame && !image_updated && !cursor_changed) {
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
        return 1;
    }
    ctx->has_emitted_frame = true;
    if (info.PointerShapeBufferSize > 0) {
        ctx->shape_scratch.resize(info.PointerShapeBufferSize);
        UINT req_size = 0;
        DXGI_OUTDUPL_POINTER_SHAPE_INFO shape_info{};
        if (SUCCEEDED(ctx->duplication->GetFramePointerShape(
                info.PointerShapeBufferSize,
                ctx->shape_scratch.data(),
                &req_size,
                &shape_info))) {
            ctx->cursor_w = shape_info.Width;
            ctx->cursor_h = shape_info.Height;
            ctx->cursor_pitch = shape_info.Pitch;
            ctx->cursor_type = shape_info.Type;
            ctx->cursor_hotspot = shape_info.HotSpot;
            ctx->cursor_shape.assign(ctx->shape_scratch.begin(), ctx->shape_scratch.begin() + req_size);

            // Convert captured DXGI cursor shape into RGBA32 snapshot for client-side CRD rendering.
            const uint32_t src_w = std::min(shape_info.Width, MAX_CURSOR_DIM);
            const uint32_t src_h = (shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME)
                ? std::min(shape_info.Height / 2, MAX_CURSOR_DIM)
                : std::min(shape_info.Height, MAX_CURSOR_DIM);
            if (src_w > 0 && src_h > 0 && req_size > 0) {
                std::vector<uint8_t> rgba(static_cast<size_t>(src_w) * src_h * 4, 0);
                for (uint32_t y = 0; y < src_h; ++y) {
                    for (uint32_t x = 0; x < src_w; ++x) {
                        uint8_t* d = &rgba[(static_cast<size_t>(y) * src_w + x) * 4];
                        if (shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME) {
                            const uint32_t half_h = shape_info.Height / 2;
                            const size_t and_off = static_cast<size_t>(y) * shape_info.Pitch + (x >> 3);
                            const size_t xor_off = static_cast<size_t>(y + half_h) * shape_info.Pitch + (x >> 3);
                            if (and_off >= req_size || xor_off >= req_size) continue;
                            const uint8_t mask = static_cast<uint8_t>(0x80 >> (x & 7));
                            const bool and_bit = (ctx->cursor_shape[and_off] & mask) != 0;
                            const bool xor_bit = (ctx->cursor_shape[xor_off] & mask) != 0;
                            if (!and_bit && !xor_bit) {
                                d[0] = 0; d[1] = 0; d[2] = 0; d[3] = 255;
                            } else if (!and_bit && xor_bit) {
                                d[0] = 255; d[1] = 255; d[2] = 255; d[3] = 255;
                            } else if (and_bit && xor_bit) {
                                // XOR pixel (e.g. I-beam text caret): render crisp high-contrast dark stroke
                                d[0] = 20; d[1] = 24; d[2] = 34; d[3] = 255;
                            }
                        } else {
                            const size_t s_off = static_cast<size_t>(y) * shape_info.Pitch + static_cast<size_t>(x) * 4;
                            if (s_off + 3 >= req_size) continue;
                            const uint8_t b = ctx->cursor_shape[s_off];
                            const uint8_t g = ctx->cursor_shape[s_off + 1];
                            const uint8_t r = ctx->cursor_shape[s_off + 2];
                            const uint8_t a = ctx->cursor_shape[s_off + 3];
                            if (shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR) {
                                if (a != 0) {
                                    if (r == 0 && g == 0 && b == 0) {
                                        d[0] = 0; d[1] = 0; d[2] = 0; d[3] = 0;
                                    } else {
                                        d[0] = r; d[1] = g; d[2] = b; d[3] = 255;
                                    }
                                } else {
                                    d[0] = r; d[1] = g; d[2] = b; d[3] = 255;
                                }
                            } else {
                                d[0] = r; d[1] = g; d[2] = b; d[3] = a;
                            }
                        }
                    }
                }
                // Downsample proportionally if larger than 64x64 so UDP payload stays small & fast.
                constexpr uint32_t MAX_SEND_DIM = 64;
                uint32_t out_w = src_w;
                uint32_t out_h = src_h;
                uint32_t hx = static_cast<uint32_t>(std::max<LONG>(0, shape_info.HotSpot.x));
                uint32_t hy = static_cast<uint32_t>(std::max<LONG>(0, shape_info.HotSpot.y));
                std::vector<uint8_t> final_rgba;
                if (src_w > MAX_SEND_DIM || src_h > MAX_SEND_DIM) {
                    const float scale = static_cast<float>(MAX_SEND_DIM) / static_cast<float>(std::max(src_w, src_h));
                    out_w = std::max<uint32_t>(1, static_cast<uint32_t>(src_w * scale + 0.5f));
                    out_h = std::max<uint32_t>(1, static_cast<uint32_t>(src_h * scale + 0.5f));
                    hx = std::min<uint32_t>(out_w - 1, static_cast<uint32_t>(hx * scale + 0.5f));
                    hy = std::min<uint32_t>(out_h - 1, static_cast<uint32_t>(hy * scale + 0.5f));
                    final_rgba.resize(static_cast<size_t>(out_w) * out_h * 4);
                    for (uint32_t y = 0; y < out_h; ++y) {
                        const uint32_t sy = std::min(src_h - 1, (y * src_h) / out_h);
                        for (uint32_t x = 0; x < out_w; ++x) {
                            const uint32_t sx = std::min(src_w - 1, (x * src_w) / out_w);
                            const uint8_t* sp = &rgba[(static_cast<size_t>(sy) * src_w + sx) * 4];
                            uint8_t* dp = &final_rgba[(static_cast<size_t>(y) * out_w + x) * 4];
                            std::memcpy(dp, sp, 4);
                        }
                    }
                } else {
                    hx = std::min(hx, out_w - 1);
                    hy = std::min(hy, out_h - 1);
                    final_rgba = std::move(rgba);
                }
                std::lock_guard<std::mutex> lock(ctx->cursor_rgba_mu);
                ctx->cursor_rgba_w = out_w;
                ctx->cursor_rgba_h = out_h;
                ctx->cursor_rgba_hx = hx;
                ctx->cursor_rgba_hy = hy;
                ctx->cursor_rgba = std::move(final_rgba);
                ctx->cursor_shape_gen += 1;
            }
        }
    }

    ensure_compositing_resources(ctx, ctx->current_texture.Get());
    ID3D11Texture2D* src_tex = ctx->current_texture.Get();
    if (ctx->cursor_visible && !aether_get_cursor_hidden_by_touch() && ctx->composited_texture) {
        ctx->context->CopyResource(ctx->composited_texture.Get(), ctx->current_texture.Get());
        composite_cursor(ctx);
        src_tex = ctx->composited_texture.Get();
    }

    // Copy into a persistent GPU texture and release the DXGI duplication frame IMMEDIATELY
    // so DWM / Winlogon is never held locked while the encoder runs.
    ID3D11Texture2D* out_tex = src_tex;
    if (ctx->last_frame_texture) {
        ctx->context->CopyResource(ctx->last_frame_texture.Get(), src_tex);
        out_tex = ctx->last_frame_texture.Get();
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
    }

    if (out_d3d11_device) *out_d3d11_device = ctx->device.Get();
    if (out_d3d11_texture) *out_d3d11_texture = out_tex;
    if (out_width) *out_width = ctx->width;
    if (out_height) *out_height = ctx->height;
    return 0;
}

int32_t aether_capture_acquire_frame(
    AetherCaptureCtx* ctx,
    uint32_t timeout_ms,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
) {
    if (!ctx) return -1;
    int32_t rc = -1;
    ctx->run_on_worker([&]() {
        rc = capture_acquire_impl(ctx, timeout_ms, out_d3d11_device, out_d3d11_texture, out_width, out_height);
    });
    return rc;
}

void aether_capture_release_frame(AetherCaptureCtx* ctx) {
    if (!ctx) return;
    ctx->run_on_worker([&]() {
        if (ctx->frame_acquired && ctx->duplication) {
            ctx->duplication->ReleaseFrame();
            ctx->current_texture.Reset();
            ctx->frame_acquired = false;
        }
    });
}

int32_t aether_capture_rebind(AetherCaptureCtx* ctx) {
    if (!ctx) return -1;
    int32_t rc = -1;
    ctx->run_on_worker([&]() {
        if (ctx->frame_acquired && ctx->duplication) {
            ctx->duplication->ReleaseFrame();
            ctx->current_texture.Reset();
            ctx->frame_acquired = false;
        }
        ctx->duplication.Reset();

        if (!ctx->device || !ctx->output1 || FAILED(ctx->device->GetDeviceRemovedReason())) {
            rc = -2;
            return;
        }
        if (!aether_sync_thread_to_input_desktop()) {
            rc = -1;
            return;
        }

        DXGI_OUTPUT_DESC desc{};
        if (FAILED(ctx->output1->GetDesc(&desc))) {
            rc = -2;
            return;
        }
        ctx->desktop_rect = desc.DesktopCoordinates;
        uint32_t new_w = static_cast<uint32_t>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
        uint32_t new_h = static_cast<uint32_t>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);
        if (new_w != ctx->width || new_h != ctx->height) {
            rc = -2;
            return;
        }

        HRESULT hr = ctx->output1->DuplicateOutput(ctx->device.Get(), &ctx->duplication);
        if (FAILED(hr)) {
            fprintf(stderr, "aether_capture_rebind: DuplicateOutput failed hr=0x%08lX\n",
                    static_cast<unsigned long>(hr));
            rc = -3;
            return;
        }
        aether_get_input_desktop_name(ctx->desktop_name, 128);
        ctx->has_emitted_frame = false;
        ctx->last_desktop_check_ms = GetTickCount64();
        rc = 0;
    });
    return rc;
}

int32_t aether_capture_repeat_last_frame(
    AetherCaptureCtx* ctx,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
) {
    if (!ctx) return -1;
    int32_t rc = 1;
    ctx->run_on_worker([&]() {
        if (!ctx->device || !ctx->last_frame_texture) {
            rc = 1;
            return;
        }
        if (out_d3d11_device) *out_d3d11_device = ctx->device.Get();
        if (out_d3d11_texture) *out_d3d11_texture = ctx->last_frame_texture.Get();
        if (out_width) *out_width = ctx->width;
        if (out_height) *out_height = ctx->height;
        rc = 0;
    });
    return rc;
}

bool aether_capture_get_desktop_rect(
    AetherCaptureCtx* ctx,
    int32_t* left,
    int32_t* top,
    int32_t* right,
    int32_t* bottom
) {
    if (!ctx) return false;
    if (ctx->desktop_rect.right <= ctx->desktop_rect.left ||
        ctx->desktop_rect.bottom <= ctx->desktop_rect.top) {
        return false;
    }
    if (left) *left = ctx->desktop_rect.left;
    if (top) *top = ctx->desktop_rect.top;
    if (right) *right = ctx->desktop_rect.right;
    if (bottom) *bottom = ctx->desktop_rect.bottom;
    return true;
}

int32_t aether_capture_take_cursor_shape(
    AetherCaptureCtx* ctx,
    uint64_t* in_out_gen,
    uint32_t* out_width,
    uint32_t* out_height,
    uint32_t* out_hotspot_x,
    uint32_t* out_hotspot_y,
    uint8_t* out_rgba,
    uint32_t out_rgba_cap
) {
    if (!ctx || !in_out_gen) return -1;
    std::lock_guard<std::mutex> lock(ctx->cursor_rgba_mu);
    if (ctx->cursor_shape_gen == 0 || ctx->cursor_shape_gen == *in_out_gen || ctx->cursor_rgba.empty()) {
        return 0;
    }
    const size_t needed = ctx->cursor_rgba.size();
    if (!out_rgba || out_rgba_cap < needed) {
        return -static_cast<int32_t>(needed);
    }
    *in_out_gen = ctx->cursor_shape_gen;
    if (out_width) *out_width = ctx->cursor_rgba_w;
    if (out_height) *out_height = ctx->cursor_rgba_h;
    if (out_hotspot_x) *out_hotspot_x = ctx->cursor_rgba_hx;
    if (out_hotspot_y) *out_hotspot_y = ctx->cursor_rgba_hy;
    std::memcpy(out_rgba, ctx->cursor_rgba.data(), needed);
    return 1;
}

void aether_capture_destroy(AetherCaptureCtx* ctx) {
    if (!ctx) return;
    ctx->run_on_worker([&]() {
        if (ctx->frame_acquired && ctx->duplication) {
            ctx->duplication->ReleaseFrame();
            ctx->current_texture.Reset();
            ctx->frame_acquired = false;
        }
        ctx->duplication.Reset();
        ctx->output1.Reset();
        ctx->last_frame_texture.Reset();
        ctx->composited_texture.Reset();
        ctx->cursor_staging.Reset();
        ctx->context.Reset();
        ctx->device.Reset();
    });
    ctx->stop_worker();
    delete ctx;
}

}
