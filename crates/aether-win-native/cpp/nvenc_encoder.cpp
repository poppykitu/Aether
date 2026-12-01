#include "aether_native.h"
#include <d3d11.h>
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
#include <mutex>
#include <vector>

using Microsoft::WRL::ComPtr;

static void ensure_mf_startup() {
    static std::once_flag once;
    std::call_once(once, []() { MFStartup(MF_VERSION); });
}

struct AetherEncoderCtx {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11VideoDevice> video_dev;
    ComPtr<ID3D11VideoContext> video_ctx;
    ComPtr<ID3D11VideoProcessorEnumerator> vp_enum;
    ComPtr<ID3D11VideoProcessor> vp;
    ComPtr<ID3D11Texture2D> nv12_tex;
    ComPtr<ID3D11VideoProcessorOutputView> vp_out;

    ComPtr<IMFDXGIDeviceManager> dxgi_mgr;
    ComPtr<IMFTransform> encoder;
    ComPtr<IMFMediaEventGenerator> event_gen;
    UINT reset_token = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    uint32_t fps = 60;
    uint32_t pending_need_input = 0;
    bool is_async = false;
    bool use_nv12_conversion = false;
    bool mf_started = false;
    std::vector<uint8_t> seq_header;
};

static GUID codec_to_mf_subtype(AetherCodec codec) {
    switch (codec) {
        case AETHER_CODEC_AV1:  return MFVideoFormat_AV1;
        case AETHER_CODEC_HEVC: return MFVideoFormat_HEVC;
        case AETHER_CODEC_H264:
        default:                return MFVideoFormat_H264;
    }
}

static bool init_gpu_bgra_to_nv12(AetherEncoderCtx* ctx) {
    ComPtr<ID3D11DeviceContext> imm;
    ctx->device->GetImmediateContext(&imm);
    if (FAILED(ctx->device.As(&ctx->video_dev)) || FAILED(imm.As(&ctx->video_ctx))) {
        return false;
    }

    D3D11_VIDEO_PROCESSOR_CONTENT_DESC content_desc{};
    content_desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    content_desc.InputWidth = ctx->width;
    content_desc.InputHeight = ctx->height;
    content_desc.OutputWidth = ctx->width;
    content_desc.OutputHeight = ctx->height;
    content_desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;

    if (FAILED(ctx->video_dev->CreateVideoProcessorEnumerator(&content_desc, &ctx->vp_enum)) ||
        FAILED(ctx->video_dev->CreateVideoProcessor(ctx->vp_enum.Get(), 0, &ctx->vp))) {
        return false;
    }

    D3D11_TEXTURE2D_DESC td{};
    td.Width = ctx->width;
    td.Height = ctx->height;
    td.MipLevels = 1;
    td.ArraySize = 1;
    td.Format = DXGI_FORMAT_NV12;
    td.SampleDesc.Count = 1;
    td.Usage = D3D11_USAGE_DEFAULT;
    td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    if (FAILED(ctx->device->CreateTexture2D(&td, nullptr, &ctx->nv12_tex))) {
        return false;
    }

    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ovd{};
    ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    ovd.Texture2D.MipSlice = 0;
    if (FAILED(ctx->video_dev->CreateVideoProcessorOutputView(ctx->nv12_tex.Get(), ctx->vp_enum.Get(), &ovd, &ctx->vp_out))) {
        return false;
    }
    return true;
}

extern "C" {

bool aether_encoder_is_supported(AetherCodec codec) {
    ensure_mf_startup();
    MFT_REGISTER_TYPE_INFO out_info{ MFMediaType_Video, codec_to_mf_subtype(codec) };
    IMFActivate** activates = nullptr;
    UINT32 count = 0;
    UINT32 flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
    HRESULT hr = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, nullptr, &out_info, &activates, &count);
    for (UINT32 i = 0; i < count; ++i) activates[i]->Release();
    if (activates) CoTaskMemFree(activates);
    return SUCCEEDED(hr) && count > 0;
}

AetherEncoderCtx* aether_encoder_create(
    void* d3d11_device,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    uint32_t bitrate_kbps,
    AetherCodec codec,
    bool ten_bit
) {
    if (!d3d11_device) return nullptr;
    auto* ctx = new AetherEncoderCtx();
    ctx->device = static_cast<ID3D11Device*>(d3d11_device);
    ctx->width = width;
    ctx->height = height;
    ctx->fps = fps;

    ensure_mf_startup();
    ctx->mf_started = true;

    if (FAILED(MFCreateDXGIDeviceManager(&ctx->reset_token, &ctx->dxgi_mgr)) ||
        FAILED(ctx->dxgi_mgr->ResetDevice(ctx->device.Get(), ctx->reset_token))) {
        std::fprintf(stderr, "[aether-native] MFCreateDXGIDeviceManager failed\n");
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    MFT_REGISTER_TYPE_INFO out_info{ MFMediaType_Video, codec_to_mf_subtype(codec) };
    IMFActivate** activates = nullptr;
    UINT32 count = 0;
    UINT32 flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
    if (FAILED(MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, nullptr, &out_info, &activates, &count)) || count == 0) {
        std::fprintf(stderr, "[aether-native] MFTEnumEx found 0 hardware encoders for codec=%d\n", static_cast<int>(codec));
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    HRESULT hr = activates[0]->ActivateObject(IID_PPV_ARGS(&ctx->encoder));
    for (UINT32 i = 0; i < count; ++i) activates[i]->Release();
    CoTaskMemFree(activates);
    if (FAILED(hr) || !ctx->encoder) {
        std::fprintf(stderr, "[aether-native] ActivateObject failed: 0x%08lX\n", hr);
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    ComPtr<IMFAttributes> attrs;
    if (SUCCEEDED(ctx->encoder->GetAttributes(&attrs))) {
        UINT32 is_async = 0;
        if (SUCCEEDED(attrs->GetUINT32(MF_TRANSFORM_ASYNC, &is_async)) && is_async) {
            attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
            ctx->is_async = true;
            ctx->encoder.As(&ctx->event_gen);
        }
        attrs->SetUINT32(MF_LOW_LATENCY, TRUE);
    }
    ctx->encoder->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(ctx->dxgi_mgr.Get()));

    ComPtr<ICodecAPI> codec_api;
    if (SUCCEEDED(ctx->encoder.As(&codec_api))) {
        VARIANT v{};
        v.vt = VT_UI4;
        v.ulVal = 1;
        codec_api->SetValue(&CODECAPI_AVLowLatencyMode, &v);
        v.ulVal = bitrate_kbps * 1000;
        codec_api->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &v);
        v.ulVal = 0;
        codec_api->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &v);
        v.ulVal = 600;
        codec_api->SetValue(&CODECAPI_AVEncMPVGOPSize, &v);
    }

    ComPtr<IMFMediaType> out_type;
    if (FAILED(ctx->encoder->GetOutputAvailableType(0, 0, &out_type))) {
        MFCreateMediaType(&out_type);
        out_type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
        out_type->SetGUID(MF_MT_SUBTYPE, out_info.guidSubtype);
    }
    out_type->SetUINT32(MF_MT_AVG_BITRATE, bitrate_kbps * 1000);
    MFSetAttributeSize(out_type.Get(), MF_MT_FRAME_SIZE, width, height);
    MFSetAttributeRatio(out_type.Get(), MF_MT_FRAME_RATE, fps, 1);
    MFSetAttributeRatio(out_type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
    out_type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    hr = ctx->encoder->SetOutputType(0, out_type.Get(), 0);
    if (FAILED(hr)) {
        std::fprintf(stderr, "[aether-native] SetOutputType failed: 0x%08lX\n", hr);
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    // Enumerate input types supported by this MFT (preferring NV12, then ARGB32)
    bool input_set = false;
    GUID desired_in = ten_bit ? MFVideoFormat_P010 : MFVideoFormat_NV12;
    for (int pass = 0; pass < 2 && !input_set; ++pass) {
        GUID target_sub = (pass == 0) ? desired_in : MFVideoFormat_ARGB32;
        for (DWORD i = 0; ; ++i) {
            ComPtr<IMFMediaType> avail;
            HRESULT ghr = ctx->encoder->GetInputAvailableType(0, i, &avail);
            if (FAILED(ghr)) {
                if (i == 0 && pass == 0) {
                    std::fprintf(stderr, "[aether-native] GetInputAvailableType(0,0) failed: 0x%08lX\n", ghr);
                }
                break;
            }
            GUID sub{};
            avail->GetGUID(MF_MT_SUBTYPE, &sub);
            if (pass == 0) {
                std::fprintf(stderr, "[aether-native] avail input[%lu]: %08lX-%04X-%04X\n", i, sub.Data1, sub.Data2, sub.Data3);
            }
            if (sub == target_sub) {
                MFSetAttributeSize(avail.Get(), MF_MT_FRAME_SIZE, width, height);
                MFSetAttributeRatio(avail.Get(), MF_MT_FRAME_RATE, fps, 1);
                MFSetAttributeRatio(avail.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
                avail->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
                hr = ctx->encoder->SetInputType(0, avail.Get(), 0);
                if (SUCCEEDED(hr)) {
                    ctx->use_nv12_conversion = (sub == MFVideoFormat_NV12 || sub == MFVideoFormat_P010);
                    input_set = true;
                    break;
                }
            }
        }
    }
    if (!input_set) {
        std::fprintf(stderr, "[aether-native] SetInputType failed for all enumerated types (last hr=0x%08lX)\n", hr);
        aether_encoder_destroy(ctx);
        return nullptr;
    }
    if (ctx->use_nv12_conversion && !init_gpu_bgra_to_nv12(ctx)) {
        std::fprintf(stderr, "[aether-native] init_gpu_bgra_to_nv12 failed\n");
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    ctx->encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    ctx->encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

    // Extract out-of-band SPS/PPS sequence header if provided by the MFT
    ComPtr<IMFMediaType> cur_out_type;
    if (SUCCEEDED(ctx->encoder->GetOutputCurrentType(0, &cur_out_type))) {
        UINT32 blob_sz = 0;
        if (SUCCEEDED(cur_out_type->GetBlobSize(MF_MT_MPEG_SEQUENCE_HEADER, &blob_sz)) && blob_sz > 0) {
            ctx->seq_header.resize(blob_sz);
            if (FAILED(cur_out_type->GetBlob(MF_MT_MPEG_SEQUENCE_HEADER, ctx->seq_header.data(), blob_sz, nullptr))) {
                ctx->seq_header.clear();
            }
        }
    }

    std::fprintf(stderr, "[aether-host-native] Encoder ready: %ux%u codec=%d async=%d nv12_conv=%d seq_hdr=%zu\n",
                 width, height, static_cast<int>(codec), ctx->is_async ? 1 : 0,
                 ctx->use_nv12_conversion ? 1 : 0, ctx->seq_header.size());
    return ctx;
}

int32_t aether_encoder_encode_d3d11(
    AetherEncoderCtx* ctx,
    void* d3d11_texture,
    int64_t pts_100ns,
    bool force_keyframe,
    uint8_t* out_buf,
    uint32_t out_cap
) {
    if (!ctx || !ctx->encoder || !d3d11_texture || !out_buf) return -1;

    if (force_keyframe) {
        ComPtr<ICodecAPI> codec_api;
        if (SUCCEEDED(ctx->encoder.As(&codec_api))) {
            VARIANT v{};
            v.vt = VT_UI4;
            v.ulVal = 1;
            codec_api->SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &v);
        }
    }

    ID3D11Texture2D* encode_tex = static_cast<ID3D11Texture2D*>(d3d11_texture);
    if (ctx->use_nv12_conversion) {
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd{};
        ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        ivd.Texture2D.MipSlice = 0;
        ComPtr<ID3D11VideoProcessorInputView> vp_in;
        if (FAILED(ctx->video_dev->CreateVideoProcessorInputView(encode_tex, ctx->vp_enum.Get(), &ivd, &vp_in))) {
            return -2;
        }
        D3D11_VIDEO_PROCESSOR_STREAM stream{};
        stream.Enable = TRUE;
        stream.pInputSurface = vp_in.Get();
        if (FAILED(ctx->video_ctx->VideoProcessorBlt(ctx->vp.Get(), ctx->vp_out.Get(), 0, 1, &stream))) {
            return -2;
        }
        encode_tex = ctx->nv12_tex.Get();
    }

    ComPtr<IMFMediaBuffer> dxgi_buf;
    if (FAILED(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), encode_tex, 0, FALSE, &dxgi_buf))) {
        return -2;
    }

    ComPtr<IMFSample> in_sample;
    MFCreateSample(&in_sample);
    in_sample->AddBuffer(dxgi_buf.Get());
    in_sample->SetSampleTime(pts_100ns);
    in_sample->SetSampleDuration(10000000LL / (ctx->fps > 0 ? ctx->fps : 60));

    if (ctx->is_async && ctx->event_gen) {
        while (ctx->pending_need_input == 0) {
            ComPtr<IMFMediaEvent> ev;
            if (FAILED(ctx->event_gen->GetEvent(0, &ev))) return -3;
            MediaEventType met = MEUnknown;
            ev->GetType(&met);
            if (met == METransformNeedInput) {
                ctx->pending_need_input++;
            }
        }
        ctx->pending_need_input--;
    }

    HRESULT hr = ctx->encoder->ProcessInput(0, in_sample.Get(), 0);
    if (FAILED(hr) && hr != MF_E_NOTACCEPTING) {
        return -3;
    }

    if (ctx->is_async && ctx->event_gen) {
        for (;;) {
            ComPtr<IMFMediaEvent> ev;
            if (FAILED(ctx->event_gen->GetEvent(0, &ev))) return -4;
            MediaEventType met = MEUnknown;
            ev->GetType(&met);
            if (met == METransformNeedInput) {
                ctx->pending_need_input++;
            } else if (met == METransformHaveOutput) {
                break;
            }
        }
    }

    MFT_OUTPUT_DATA_BUFFER out_data{};
    MFT_OUTPUT_STREAM_INFO stream_info{};
    ctx->encoder->GetOutputStreamInfo(0, &stream_info);

    ComPtr<IMFSample> out_sample;
    if (!(stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)) {
        MFCreateSample(&out_sample);
        ComPtr<IMFMediaBuffer> buf;
        MFCreateMemoryBuffer(std::max<DWORD>(stream_info.cbSize, 1024 * 1024), &buf);
        out_sample->AddBuffer(buf.Get());
        out_data.pSample = out_sample.Get();
    }

    DWORD status = 0;
    hr = ctx->encoder->ProcessOutput(0, 1, &out_data, &status);
    if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) {
        return 0;
    }
    if (FAILED(hr) || !out_data.pSample) {
        return -4;
    }

    ComPtr<IMFMediaBuffer> out_buf_mf;
    out_data.pSample->ConvertToContiguousBuffer(&out_buf_mf);
    BYTE* ptr = nullptr;
    DWORD cur_len = 0;
    int32_t copied = -5;
    if (out_buf_mf && SUCCEEDED(out_buf_mf->Lock(&ptr, nullptr, &cur_len))) {
        DWORD hdr_len = (force_keyframe && !ctx->seq_header.empty()) ? static_cast<DWORD>(ctx->seq_header.size()) : 0;
        DWORD body_copy = std::min<DWORD>(cur_len, out_cap > hdr_len ? out_cap - hdr_len : 0);
        if (hdr_len > 0 && out_cap >= hdr_len) {
            std::memcpy(out_buf, ctx->seq_header.data(), hdr_len);
        }
        std::memcpy(out_buf + hdr_len, ptr, body_copy);
        out_buf_mf->Unlock();
        copied = static_cast<int32_t>(hdr_len + body_copy);
        static int enc_logs = 0;
        if (enc_logs++ < 5 && copied >= 8) {
            std::fprintf(stderr, "[aether-host-native] Encoded frame #%d: %d bytes (idr=%d, seq_hdr=%lu) hdr=%02X %02X %02X %02X %02X %02X %02X %02X\n",
                         enc_logs, copied, force_keyframe ? 1 : 0, hdr_len,
                         out_buf[0], out_buf[1], out_buf[2], out_buf[3],
                         out_buf[4], out_buf[5], out_buf[6], out_buf[7]);
        }
    }

    if (stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) {
        out_data.pSample->Release();
    }
    return copied;
}

void aether_encoder_destroy(AetherEncoderCtx* ctx) {
    if (!ctx) return;
    ctx->event_gen.Reset();
    ctx->encoder.Reset();
    ctx->vp_out.Reset();
    ctx->nv12_tex.Reset();
    ctx->vp.Reset();
    ctx->vp_enum.Reset();
    ctx->video_ctx.Reset();
    ctx->video_dev.Reset();
    ctx->dxgi_mgr.Reset();
    ctx->device.Reset();
    delete ctx;
}

}
