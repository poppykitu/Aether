#include "aether_native.h"
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <strmif.h>
#include <codecapi.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>
#include <algorithm>
#include <deque>

using Microsoft::WRL::ComPtr;

struct AetherRendererCtx {
    HWND hwnd = nullptr;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGISwapChain1> swapchain;
    ComPtr<ID3D11VideoDevice> video_dev;
    ComPtr<ID3D11VideoContext> video_ctx;
    ComPtr<ID3D11VideoProcessorEnumerator> vp_enum;
    ComPtr<ID3D11VideoProcessor> vp;
    ComPtr<ID3D11Texture2D> cpu_upload_tex;
    uint32_t vp_in_w = 0;
    uint32_t vp_in_h = 0;

    ComPtr<IMFDXGIDeviceManager> dxgi_mgr;
    ComPtr<IMFTransform> decoder;
    ComPtr<IMFMediaEventGenerator> dec_events;
    UINT reset_token = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    uint32_t dec_need_input = 0;
    bool dec_is_async = false;
    bool closed = false;
    bool mf_started = false;
    bool mouse_locked = false;
    std::deque<AetherClientInputEvent> input_queue;
};

static void set_mouse_lock(AetherRendererCtx* ctx, bool lock) {
    if (!ctx || ctx->mouse_locked == lock) return;
    ctx->mouse_locked = lock;
    if (lock) {
        RECT rc{};
        GetClientRect(ctx->hwnd, &rc);
        POINT tl{ rc.left, rc.top }, br{ rc.right, rc.bottom };
        ClientToScreen(ctx->hwnd, &tl);
        ClientToScreen(ctx->hwnd, &br);
        RECT clip{ tl.x, tl.y, br.x, br.y };
        ClipCursor(&clip);
        SetCursorPos((tl.x + br.x) / 2, (tl.y + br.y) / 2);
        while (ShowCursor(FALSE) >= 0) {}
        SetWindowTextA(ctx->hwnd, "Aether Stream (LAN) [FPS Mouse Locked - F8 to unlock]");
    } else {
        ClipCursor(nullptr);
        while (ShowCursor(TRUE) < 0) {}
        SetWindowTextA(ctx->hwnd, "Aether Stream (LAN) [Press F8 for FPS Mouse Lock]");
    }
}

static LRESULT CALLBACK aether_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* ctx = reinterpret_cast<AetherRendererCtx*>(GetWindowLongPtrA(hwnd, GWLP_USERDATA));
    if (msg == WM_CLOSE || msg == WM_DESTROY) {
        if (ctx) ctx->closed = true;
        PostQuitMessage(0);
        return 0;
    }
    if (ctx) {
        switch (msg) {
            case WM_SIZE:
                if (ctx->swapchain && wp != SIZE_MINIMIZED) {
                    UINT nw = LOWORD(lp);
                    UINT nh = HIWORD(lp);
                    if (nw > 0 && nh > 0) {
                        ctx->width = nw;
                        ctx->height = nh;
                        ctx->swapchain->ResizeBuffers(0, nw, nh, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING);
                        ctx->vp.Reset();
                        ctx->vp_enum.Reset();
                    }
                }
                break;
            case WM_KILLFOCUS:
                set_mouse_lock(ctx, false);
                break;
            case WM_INPUT: {
                if (!ctx->mouse_locked) break;
                UINT sz = 0;
                GetRawInputData(reinterpret_cast<HRAWINPUT>(lp), RID_INPUT, nullptr, &sz, sizeof(RAWINPUTHEADER));
                if (sz > 0 && sz <= 256) {
                    BYTE raw_buf[256];
                    if (GetRawInputData(reinterpret_cast<HRAWINPUT>(lp), RID_INPUT, raw_buf, &sz, sizeof(RAWINPUTHEADER)) == sz) {
                        auto* raw = reinterpret_cast<RAWINPUT*>(raw_buf);
                        if (raw->header.dwType == RIM_TYPEMOUSE && (raw->data.mouse.usFlags & MOUSE_MOVE_ABSOLUTE) == 0) {
                            LONG dx = raw->data.mouse.lLastX;
                            LONG dy = raw->data.mouse.lLastY;
                            if (dx != 0 || dy != 0) {
                                AetherClientInputEvent ev{};
                                ev.kind = 2; // MouseRel
                                ev.x = dx;
                                ev.y = dy;
                                ctx->input_queue.push_back(ev);
                            }
                        }
                    }
                }
                return 0;
            }
            case WM_MOUSEMOVE: {
                if (ctx->mouse_locked) return 0;
                int x = static_cast<int>(static_cast<short>(LOWORD(lp)));
                int y = static_cast<int>(static_cast<short>(HIWORD(lp)));
                if (ctx->width > 0 && ctx->height > 0) {
                    AetherClientInputEvent ev{};
                    ev.kind = 1; // MouseAbs
                    ev.x = std::clamp((x * 65535) / static_cast<int>(ctx->width), 0, 65535);
                    ev.y = std::clamp((y * 65535) / static_cast<int>(ctx->height), 0, 65535);
                    ctx->input_queue.push_back(ev);
                }
                return 0;
            }
            case WM_LBUTTONDOWN:
            case WM_LBUTTONUP: {
                AetherClientInputEvent ev{};
                ev.kind = 3; ev.button = 0; ev.pressed = (msg == WM_LBUTTONDOWN);
                ctx->input_queue.push_back(ev);
                return 0;
            }
            case WM_RBUTTONDOWN:
            case WM_RBUTTONUP: {
                AetherClientInputEvent ev{};
                ev.kind = 3; ev.button = 1; ev.pressed = (msg == WM_RBUTTONDOWN);
                ctx->input_queue.push_back(ev);
                return 0;
            }
            case WM_MBUTTONDOWN:
            case WM_MBUTTONUP: {
                AetherClientInputEvent ev{};
                ev.kind = 3; ev.button = 2; ev.pressed = (msg == WM_MBUTTONDOWN);
                ctx->input_queue.push_back(ev);
                return 0;
            }
            case WM_MOUSEWHEEL: {
                AetherClientInputEvent ev{};
                ev.kind = 4; // MouseWheel
                ev.y = GET_WHEEL_DELTA_WPARAM(wp);
                ctx->input_queue.push_back(ev);
                return 0;
            }
            case WM_KEYDOWN:
            case WM_SYSKEYDOWN:
            case WM_KEYUP:
            case WM_SYSKEYUP: {
                if (msg == WM_KEYDOWN && wp == VK_F8) {
                    set_mouse_lock(ctx, !ctx->mouse_locked);
                    return 0;
                }
                AetherClientInputEvent ev{};
                ev.kind = 5; // KeyScancode
                ev.scancode = static_cast<uint16_t>((lp >> 16) & 0xFF);
                ev.extended = ((lp >> 24) & 1) != 0;
                ev.pressed = (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN);
                ctx->input_queue.push_back(ev);
                return 0;
            }
            default:
                break;
        }
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static GUID dec_subtype(AetherCodec codec) {
    switch (codec) {
        case AETHER_CODEC_AV1:  return MFVideoFormat_AV1;
        case AETHER_CODEC_HEVC: return MFVideoFormat_HEVC;
        case AETHER_CODEC_H264:
        default:                return MFVideoFormat_H264;
    }
}

static void select_decoder_output_type(IMFTransform* dec) {
    for (DWORD i = 0; ; ++i) {
        ComPtr<IMFMediaType> out_type;
        if (FAILED(dec->GetOutputAvailableType(0, i, &out_type))) break;
        GUID sub{};
        out_type->GetGUID(MF_MT_SUBTYPE, &sub);
        if (sub == MFVideoFormat_NV12 || sub == MFVideoFormat_P010 || sub == MFVideoFormat_ARGB32) {
            if (SUCCEEDED(dec->SetOutputType(0, out_type.Get(), 0))) {
                UINT32 ow = 0, oh = 0;
                MFGetAttributeSize(out_type.Get(), MF_MT_FRAME_SIZE, &ow, &oh);
                std::fprintf(stderr, "[aether-client-native] Decoder output type set: %08lX (%ux%u)\n", sub.Data1, ow, oh);
                return;
            }
        }
    }
    std::fprintf(stderr, "[aether-client-native] Failed to set any decoder output type\n");
}

static bool ensure_video_processor(AetherRendererCtx* ctx, uint32_t in_w, uint32_t in_h) {
    if (ctx->vp && ctx->vp_in_w == in_w && ctx->vp_in_h == in_h) return true;
    ctx->vp.Reset();
    ctx->vp_enum.Reset();
    if (!ctx->video_dev) {
        if (FAILED(ctx->device.As(&ctx->video_dev)) || FAILED(ctx->context.As(&ctx->video_ctx))) {
            return false;
        }
    }
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC desc{};
    desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    desc.InputWidth = in_w;
    desc.InputHeight = in_h;
    desc.OutputWidth = ctx->width;
    desc.OutputHeight = ctx->height;
    desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;

    if (FAILED(ctx->video_dev->CreateVideoProcessorEnumerator(&desc, &ctx->vp_enum)) ||
        FAILED(ctx->video_dev->CreateVideoProcessor(ctx->vp_enum.Get(), 0, &ctx->vp))) {
        return false;
    }
    ctx->vp_in_w = in_w;
    ctx->vp_in_h = in_h;
    return true;
}

extern "C" {

bool aether_decoder_is_supported(AetherCodec codec) {
    MFStartup(MF_VERSION);
    MFT_REGISTER_TYPE_INFO in_info{ MFMediaType_Video, dec_subtype(codec) };
    IMFActivate** acts = nullptr;
    UINT32 count = 0;
    HRESULT hr = MFTEnumEx(
        MFT_CATEGORY_VIDEO_DECODER,
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
        &in_info,
        nullptr,
        &acts,
        &count
    );
    for (UINT32 i = 0; i < count; ++i) acts[i]->Release();
    if (acts) CoTaskMemFree(acts);
    return SUCCEEDED(hr) && count > 0;
}

AetherRendererCtx* aether_renderer_create(const char* title, uint32_t width, uint32_t height, AetherCodec codec) {
    auto* ctx = new AetherRendererCtx();
    ctx->width = width;
    ctx->height = height;

    WNDCLASSA wc{};
    wc.lpfnWndProc = aether_wnd_proc;
    wc.hInstance = GetModuleHandleA(nullptr);
    wc.lpszClassName = "AetherStreamViewport";
    RegisterClassA(&wc);

    RECT rc{0, 0, static_cast<LONG>(width), static_cast<LONG>(height)};
    AdjustWindowRect(&rc, WS_OVERLAPPEDWINDOW, FALSE);
    ctx->hwnd = CreateWindowExA(
        0, wc.lpszClassName, title ? title : "Aether Stream (Press F8 for FPS Mouse Lock)",
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        CW_USEDEFAULT, CW_USEDEFAULT,
        rc.right - rc.left, rc.bottom - rc.top,
        nullptr, nullptr, wc.hInstance, nullptr
    );
    if (!ctx->hwnd) {
        delete ctx;
        return nullptr;
    }
    SetWindowLongPtrA(ctx->hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(ctx));
    SetWindowTextA(ctx->hwnd, "Aether Stream (LAN) [Press F8 for FPS Mouse Lock]");

    // Register Raw Input Mouse for relative FPS camera look
    RAWINPUTDEVICE rid{};
    rid.usUsagePage = 0x01;
    rid.usUsage = 0x02;
    rid.dwFlags = 0;
    rid.hwndTarget = ctx->hwnd;
    RegisterRawInputDevices(&rid, 1, sizeof(rid));

    UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    D3D_FEATURE_LEVEL fl;
    if (FAILED(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags, nullptr, 0,
                                 D3D11_SDK_VERSION, &ctx->device, &fl, &ctx->context))) {
        aether_renderer_destroy(ctx);
        return nullptr;
    }

    ComPtr<IDXGIDevice> dxgi_dev;
    ComPtr<IDXGIAdapter> adapter;
    ComPtr<IDXGIFactory2> factory;
    if (FAILED(ctx->device.As(&dxgi_dev)) ||
        FAILED(dxgi_dev->GetAdapter(&adapter)) ||
        FAILED(adapter->GetParent(IID_PPV_ARGS(&factory)))) {
        aether_renderer_destroy(ctx);
        return nullptr;
    }

    DXGI_SWAP_CHAIN_DESC1 sc_desc{};
    sc_desc.Width = width;
    sc_desc.Height = height;
    sc_desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    sc_desc.SampleDesc.Count = 1;
    sc_desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sc_desc.BufferCount = 2;
    sc_desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    sc_desc.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING;

    if (FAILED(factory->CreateSwapChainForHwnd(ctx->device.Get(), ctx->hwnd, &sc_desc, nullptr, nullptr, &ctx->swapchain))) {
        aether_renderer_destroy(ctx);
        return nullptr;
    }

    // Clear initial backbuffer to dark Aether background instead of white
    {
        ComPtr<ID3D11Texture2D> backbuf;
        ComPtr<ID3D11RenderTargetView> rtv;
        if (SUCCEEDED(ctx->swapchain->GetBuffer(0, IID_PPV_ARGS(&backbuf))) &&
            SUCCEEDED(ctx->device->CreateRenderTargetView(backbuf.Get(), nullptr, &rtv))) {
            const float clear_col[4] = { 0.043f, 0.055f, 0.078f, 1.0f };
            ctx->context->ClearRenderTargetView(rtv.Get(), clear_col);
            ctx->swapchain->Present(0, 0);
        }
    }

    if (SUCCEEDED(MFStartup(MF_VERSION))) {
        ctx->mf_started = true;
        if (SUCCEEDED(MFCreateDXGIDeviceManager(&ctx->reset_token, &ctx->dxgi_mgr)) &&
            SUCCEEDED(ctx->dxgi_mgr->ResetDevice(ctx->device.Get(), ctx->reset_token))) {
            MFT_REGISTER_TYPE_INFO in_info{ MFMediaType_Video, dec_subtype(codec) };
            IMFActivate** acts = nullptr;
            UINT32 count = 0;
            HRESULT ehr = MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                                    &in_info, nullptr, &acts, &count);
            if (FAILED(ehr) || count == 0) {
                ehr = MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER,
                                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                                &in_info, nullptr, &acts, &count);
            }
            if (SUCCEEDED(ehr) && count > 0) {
                acts[0]->ActivateObject(IID_PPV_ARGS(&ctx->decoder));
                for (UINT32 i = 0; i < count; ++i) acts[i]->Release();
                CoTaskMemFree(acts);
                if (ctx->decoder) {
                    ComPtr<IMFAttributes> attrs;
                    if (SUCCEEDED(ctx->decoder->GetAttributes(&attrs))) {
                        UINT32 is_async = 0;
                        if (SUCCEEDED(attrs->GetUINT32(MF_TRANSFORM_ASYNC, &is_async)) && is_async) {
                            attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
                            ctx->dec_is_async = true;
                            ctx->decoder.As(&ctx->dec_events);
                        }
                        attrs->SetUINT32(MF_LOW_LATENCY, TRUE);
                    }
                    ComPtr<ICodecAPI> dec_codec_api;
                    if (SUCCEEDED(ctx->decoder.As(&dec_codec_api))) {
                        VARIANT v{};
                        v.vt = VT_UI4;
                        v.ulVal = 1;
                        dec_codec_api->SetValue(&CODECAPI_AVLowLatencyMode, &v);
                    }
                    ctx->decoder->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(ctx->dxgi_mgr.Get()));
                    ComPtr<IMFMediaType> in_type;
                    if (FAILED(ctx->decoder->GetInputAvailableType(0, 0, &in_type))) {
                        MFCreateMediaType(&in_type);
                        in_type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
                        in_type->SetGUID(MF_MT_SUBTYPE, in_info.guidSubtype);
                    }
                    MFSetAttributeSize(in_type.Get(), MF_MT_FRAME_SIZE, width, height);
                    HRESULT ihr = ctx->decoder->SetInputType(0, in_type.Get(), 0);
                    if (FAILED(ihr)) {
                        std::fprintf(stderr, "[aether-client] Decoder SetInputType failed: 0x%08lX\n", ihr);
                    }
                    select_decoder_output_type(ctx->decoder.Get());
                    ctx->decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
                    ctx->decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
                }
            } else {
                std::fprintf(stderr, "[aether-client] No HW decoder MFT found for codec=%d\n", static_cast<int>(codec));
            }
        }
    }

    return ctx;
}

int32_t aether_renderer_present_frame(AetherRendererCtx* ctx, const uint8_t* data, uint32_t len) {
    if (!ctx || !ctx->swapchain) return -1;

    if (ctx->decoder && data && len > 0) {
        ComPtr<IMFMediaBuffer> buf;
        MFCreateMemoryBuffer(len, &buf);
        BYTE* ptr = nullptr;
        if (SUCCEEDED(buf->Lock(&ptr, nullptr, nullptr))) {
            std::memcpy(ptr, data, len);
            buf->Unlock();
            buf->SetCurrentLength(len);
        }
        static int64_t s_pts = 0;
        if (s_pts == 0 && len >= 8) {
            std::fprintf(stderr, "[aether-client] First bitstream packet len=%u bytes: %02X %02X %02X %02X %02X %02X %02X %02X\n",
                         len, data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]);
        }
        ComPtr<IMFSample> sample;
        MFCreateSample(&sample);
        sample->AddBuffer(buf.Get());
        sample->SetSampleTime(s_pts);
        sample->SetSampleDuration(166666);
        s_pts += 166666;

        if (ctx->dec_is_async && ctx->dec_events) {
            while (ctx->dec_need_input == 0) {
                ComPtr<IMFMediaEvent> ev;
                if (FAILED(ctx->dec_events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &ev))) break;
                MediaEventType met = MEUnknown;
                ev->GetType(&met);
                if (met == METransformNeedInput) ctx->dec_need_input++;
            }
            if (ctx->dec_need_input == 0) {
                ComPtr<IMFMediaEvent> ev;
                if (SUCCEEDED(ctx->dec_events->GetEvent(0, &ev))) {
                    MediaEventType met = MEUnknown;
                    ev->GetType(&met);
                    if (met == METransformNeedInput) ctx->dec_need_input++;
                }
            }
            if (ctx->dec_need_input > 0) ctx->dec_need_input--;
        }

        HRESULT phr = ctx->decoder->ProcessInput(0, sample.Get(), 0);
        if (FAILED(phr)) {
            static int in_errs = 0;
            if (in_errs++ < 5) {
                std::fprintf(stderr, "[aether-client] Decoder ProcessInput failed: 0x%08lX\n", phr);
            }
        }

        if (ctx->dec_is_async && ctx->dec_events) {
            for (int tries = 0; tries < 20; ++tries) {
                ComPtr<IMFMediaEvent> ev;
                HRESULT ehr = ctx->dec_events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &ev);
                if (ehr == MF_E_NO_EVENTS_AVAILABLE) {
                    Sleep(1);
                    continue;
                }
                if (FAILED(ehr)) break;
                MediaEventType met = MEUnknown;
                ev->GetType(&met);
                if (met == METransformNeedInput) {
                    ctx->dec_need_input++;
                } else if (met == METransformHaveOutput) {
                    break;
                }
            }
        }

        for (;;) {
            MFT_OUTPUT_STREAM_INFO stream_info{};
            ctx->decoder->GetOutputStreamInfo(0, &stream_info);
            MFT_OUTPUT_DATA_BUFFER out_data{};
            ComPtr<IMFSample> out_sample;
            if (!(stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)) {
                MFCreateSample(&out_sample);
                ComPtr<IMFMediaBuffer> obuf;
                DWORD alloc_sz = std::max<DWORD>(stream_info.cbSize, 3840u * 2160u * 2u);
                MFCreateMemoryBuffer(alloc_sz, &obuf);
                out_sample->AddBuffer(obuf.Get());
                out_data.pSample = out_sample.Get();
            }

            DWORD status = 0;
            HRESULT hr = ctx->decoder->ProcessOutput(0, 1, &out_data, &status);
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                select_decoder_output_type(ctx->decoder.Get());
                continue;
            }
            if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) {
                static int need_more = 0;
                if (++need_more == 30) {
                    std::fprintf(stderr, "[aether-client] Decoder returned MF_E_TRANSFORM_NEED_MORE_INPUT x30 (waiting for IDR/SPS/PPS)\n");
                }
                break;
            }
            if (FAILED(hr) || !out_data.pSample) {
                static int out_errs = 0;
                if (out_errs++ < 5) {
                    std::fprintf(stderr, "[aether-client] Decoder ProcessOutput failed: 0x%08lX (flags=0x%lX)\n", hr, stream_info.dwFlags);
                }
                break;
            }

            static bool logged_first_frame = false;
            ComPtr<IMFMediaBuffer> out_buf;
            if (SUCCEEDED(out_data.pSample->GetBufferByIndex(0, &out_buf))) {
                ComPtr<IMFDXGIBuffer> dxgi_buf;
                ComPtr<ID3D11Texture2D> dec_tex;
                ComPtr<ID3D11Texture2D> backbuf;
                UINT subresource_idx = 0;
                if (SUCCEEDED(out_buf.As(&dxgi_buf)) &&
                    SUCCEEDED(dxgi_buf->GetResource(IID_PPV_ARGS(&dec_tex))) &&
                    SUCCEEDED(ctx->swapchain->GetBuffer(0, IID_PPV_ARGS(&backbuf)))) {
                    dxgi_buf->GetSubresourceIndex(&subresource_idx);
                    D3D11_TEXTURE2D_DESC dec_desc{};
                    dec_tex->GetDesc(&dec_desc);

                    if (ensure_video_processor(ctx, dec_desc.Width, dec_desc.Height)) {
                        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd{};
                        ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
                        ivd.Texture2D.ArraySlice = subresource_idx;
                        ComPtr<ID3D11VideoProcessorInputView> vp_in;

                        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ovd{};
                        ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
                        ComPtr<ID3D11VideoProcessorOutputView> vp_out;

                        HRESULT iv_hr = ctx->video_dev->CreateVideoProcessorInputView(dec_tex.Get(), ctx->vp_enum.Get(), &ivd, &vp_in);
                        HRESULT ov_hr = ctx->video_dev->CreateVideoProcessorOutputView(backbuf.Get(), ctx->vp_enum.Get(), &ovd, &vp_out);
                        if (SUCCEEDED(iv_hr) && SUCCEEDED(ov_hr)) {
                            D3D11_VIDEO_PROCESSOR_STREAM stream{};
                            stream.Enable = TRUE;
                            stream.pInputSurface = vp_in.Get();
                            HRESULT blt_hr = ctx->video_ctx->VideoProcessorBlt(ctx->vp.Get(), vp_out.Get(), 0, 1, &stream);
                            if (!logged_first_frame) {
                                logged_first_frame = true;
                                std::fprintf(stderr, "[aether-client] First decoded frame presented! (%ux%u, blt=0x%08lX)\n",
                                             dec_desc.Width, dec_desc.Height, blt_hr);
                            }
                        } else if (!logged_first_frame) {
                            logged_first_frame = true;
                            std::fprintf(stderr, "[aether-client] VP view failed: iv=0x%08lX ov=0x%08lX\n", iv_hr, ov_hr);
                        }
                    }
                } else {
                    // Fallback: decoder returned a CPU NV12 buffer -> upload to GPU texture
                    ComPtr<IMFMediaType> cur_out;
                    UINT32 ow = ctx->width, oh = ctx->height;
                    if (SUCCEEDED(ctx->decoder->GetOutputCurrentType(0, &cur_out))) {
                        MFGetAttributeSize(cur_out.Get(), MF_MT_FRAME_SIZE, &ow, &oh);
                    }
                    if (!ctx->cpu_upload_tex) {
                        D3D11_TEXTURE2D_DESC td{};
                        td.Width = ow;
                        td.Height = oh;
                        td.MipLevels = 1;
                        td.ArraySize = 1;
                        td.Format = DXGI_FORMAT_NV12;
                        td.SampleDesc.Count = 1;
                        td.Usage = D3D11_USAGE_DEFAULT;
                        td.BindFlags = D3D11_BIND_SHADER_RESOURCE;
                        ctx->device->CreateTexture2D(&td, nullptr, &ctx->cpu_upload_tex);
                    }
                    BYTE* cpu_ptr = nullptr;
                    DWORD cpu_len = 0;
                    if (ctx->cpu_upload_tex && SUCCEEDED(out_buf->Lock(&cpu_ptr, nullptr, &cpu_len))) {
                        ctx->context->UpdateSubresource(ctx->cpu_upload_tex.Get(), 0, nullptr, cpu_ptr, ow, 0);
                        out_buf->Unlock();
                        ComPtr<ID3D11Texture2D> backbuf;
                        if (SUCCEEDED(ctx->swapchain->GetBuffer(0, IID_PPV_ARGS(&backbuf))) &&
                            ensure_video_processor(ctx, ow, oh)) {
                            D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd{};
                            ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
                            ComPtr<ID3D11VideoProcessorInputView> vp_in;
                            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ovd{};
                            ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
                            ComPtr<ID3D11VideoProcessorOutputView> vp_out;
                            if (SUCCEEDED(ctx->video_dev->CreateVideoProcessorInputView(ctx->cpu_upload_tex.Get(), ctx->vp_enum.Get(), &ivd, &vp_in)) &&
                                SUCCEEDED(ctx->video_dev->CreateVideoProcessorOutputView(backbuf.Get(), ctx->vp_enum.Get(), &ovd, &vp_out))) {
                                D3D11_VIDEO_PROCESSOR_STREAM stream{};
                                stream.Enable = TRUE;
                                stream.pInputSurface = vp_in.Get();
                                HRESULT blt_hr = ctx->video_ctx->VideoProcessorBlt(ctx->vp.Get(), vp_out.Get(), 0, 1, &stream);
                                if (!logged_first_frame) {
                                    logged_first_frame = true;
                                    std::fprintf(stderr, "[aether-client] First CPU-uploaded frame presented! (%ux%u, blt=0x%08lX)\n", ow, oh, blt_hr);
                                }
                            }
                        }
                    }
                }
            }
            if (stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) {
                out_data.pSample->Release();
            }
            ctx->swapchain->Present(0, DXGI_PRESENT_ALLOW_TEARING);
        }
    }

    return 0;
}

bool aether_renderer_pump_events(AetherRendererCtx* ctx) {
    if (!ctx || ctx->closed) return false;
    MSG msg{};
    while (PeekMessageA(&msg, nullptr, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) {
            ctx->closed = true;
            return false;
        }
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
    return !ctx->closed;
}

bool aether_renderer_pop_input(AetherRendererCtx* ctx, AetherClientInputEvent* out_ev) {
    if (!ctx || !out_ev || ctx->input_queue.empty()) return false;
    *out_ev = ctx->input_queue.front();
    ctx->input_queue.pop_front();
    return true;
}

void aether_renderer_destroy(AetherRendererCtx* ctx) {
    if (!ctx) return;
    ctx->decoder.Reset();
    ctx->dxgi_mgr.Reset();
    ctx->vp.Reset();
    ctx->vp_enum.Reset();
    ctx->video_ctx.Reset();
    ctx->video_dev.Reset();
    ctx->swapchain.Reset();
    ctx->context.Reset();
    ctx->device.Reset();
    if (ctx->hwnd) DestroyWindow(ctx->hwnd);
    if (ctx->mf_started) MFShutdown();
    delete ctx;
}

}
