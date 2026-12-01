#include "aether_native.h"
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>

using Microsoft::WRL::ComPtr;

struct AetherCaptureCtx {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGIOutputDuplication> duplication;
    ComPtr<ID3D11Texture2D> current_texture;
    uint32_t width = 0;
    uint32_t height = 0;
    bool frame_acquired = false;
};

extern "C" {

AetherCaptureCtx* aether_capture_create(uint32_t output_index) {
    auto* ctx = new AetherCaptureCtx();

    UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    D3D_FEATURE_LEVEL fl;
    HRESULT hr = D3D11CreateDevice(
        nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags,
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
        FAILED(adapter->EnumOutputs(output_index, &output)) ||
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

    if (out_d3d11_device) *out_d3d11_device = ctx->device.Get();
    if (out_d3d11_texture) *out_d3d11_texture = ctx->current_texture.Get();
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
