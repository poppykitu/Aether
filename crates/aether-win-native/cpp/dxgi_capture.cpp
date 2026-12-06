#include "aether_native.h"
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <algorithm>
#include <cstring>
#include <vector>

using Microsoft::WRL::ComPtr;

static constexpr uint32_t MAX_CURSOR_DIM = 128;

struct AetherCaptureCtx {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGIOutputDuplication> duplication;
    ComPtr<ID3D11Texture2D> current_texture;
    ComPtr<ID3D11Texture2D> composited_texture;
    ComPtr<ID3D11Texture2D> cursor_staging;
    uint32_t width = 0;
    uint32_t height = 0;
    bool frame_acquired = false;
    bool has_emitted_frame = false;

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

extern "C" {

AetherCaptureCtx* aether_capture_create(uint32_t output_index) {
    auto* ctx = new AetherCaptureCtx();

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
        delete ctx;
        return nullptr;
    }

    ComPtr<IDXGIDevice> dxgi_dev;
    ComPtr<IDXGIAdapter> adapter;
    ComPtr<IDXGIOutput> output;
    ComPtr<IDXGIOutput1> output1;

    if (FAILED(ctx->device.As(&dxgi_dev)) ||
        FAILED(dxgi_dev->GetAdapter(&adapter)) ||
        FAILED(adapter->EnumOutputs(out_idx, &output)) ||
        FAILED(output.As(&output1))) {
        delete ctx;
        return nullptr;
    }

    DXGI_OUTPUT_DESC desc{};
    output->GetDesc(&desc);
    ctx->width = static_cast<uint32_t>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
    ctx->height = static_cast<uint32_t>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);

    hr = output1->DuplicateOutput(ctx->device.Get(), &ctx->duplication);
    if (FAILED(hr)) {
        delete ctx;
        return nullptr;
    }

    return ctx;
}

int32_t aether_capture_acquire_frame(
    AetherCaptureCtx* ctx,
    uint32_t timeout_ms,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
) {
    if (!ctx || !ctx->duplication) return -1;

    if (ctx->frame_acquired) {
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
    }

    DXGI_OUTDUPL_FRAME_INFO info{};
    ComPtr<IDXGIResource> res;
    HRESULT hr = ctx->duplication->AcquireNextFrame(timeout_ms, &info, &res);
    if (hr == DXGI_ERROR_WAIT_TIMEOUT) {
        return 1;
    }
    if (FAILED(hr)) {
        return -2; // e.g., DXGI_ERROR_ACCESS_LOST on UAC/mode change
    }

    ctx->frame_acquired = true;
    if (FAILED(res.As(&ctx->current_texture))) {
        ctx->duplication->ReleaseFrame();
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

    if (ctx->has_emitted_frame && info.AccumulatedFrames == 0 && !cursor_changed) {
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
        }
    }

    ID3D11Texture2D* out_tex = ctx->current_texture.Get();
    if (ctx->cursor_visible) {
        ensure_compositing_resources(ctx, ctx->current_texture.Get());
        if (ctx->composited_texture) {
            ctx->context->CopyResource(ctx->composited_texture.Get(), ctx->current_texture.Get());
            composite_cursor(ctx);
            out_tex = ctx->composited_texture.Get();
        }
    }

    if (out_d3d11_device) *out_d3d11_device = ctx->device.Get();
    if (out_d3d11_texture) *out_d3d11_texture = out_tex;
    if (out_width) *out_width = ctx->width;
    if (out_height) *out_height = ctx->height;
    return 0;
}

void aether_capture_release_frame(AetherCaptureCtx* ctx) {
    if (!ctx) return;
    if (ctx->frame_acquired && ctx->duplication) {
        ctx->duplication->ReleaseFrame();
        ctx->current_texture.Reset();
        ctx->frame_acquired = false;
    }
}

void aether_capture_destroy(AetherCaptureCtx* ctx) {
    if (!ctx) return;
    aether_capture_release_frame(ctx);
    delete ctx;
}

}
