#include "aether_native.h"
#include "nvEncodeAPI.h"
#include <d3d11_1.h>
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
    uint32_t in_width = 0;
    uint32_t in_height = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    uint32_t fps = 60;
    uint32_t pending_need_input = 0;
    AetherCodec codec = AETHER_CODEC_H264;
    bool is_async = false;
    bool use_nv12_conversion = false;
    bool mf_started = false;
    bool pending_idr_header = true;
    std::vector<uint8_t> seq_header;

    // Direct NVIDIA NVENC SDK path (used for AV1)
    bool use_nvenc_direct = false;
    HMODULE nvenc_dll = nullptr;
    NV_ENCODE_API_FUNCTION_LIST nvenc{};
    void* nvenc_encoder = nullptr;
    NV_ENC_REGISTERED_PTR nvenc_reg_resource = nullptr;
    NV_ENC_OUTPUT_PTR nvenc_bitstream_buf = nullptr;
    NV_ENC_INITIALIZE_PARAMS nvenc_init_params{};
    NV_ENC_CONFIG nvenc_config{};
    std::mutex nvenc_mtx;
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
    content_desc.InputWidth = ctx->in_width > 0 ? ctx->in_width : ctx->width;
    content_desc.InputHeight = ctx->in_height > 0 ? ctx->in_height : ctx->height;
    content_desc.OutputWidth = ctx->width;
    content_desc.OutputHeight = ctx->height;
    content_desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;

    if (FAILED(ctx->video_dev->CreateVideoProcessorEnumerator(&content_desc, &ctx->vp_enum)) ||
        FAILED(ctx->video_dev->CreateVideoProcessor(ctx->vp_enum.Get(), 0, &ctx->vp))) {
        return false;
    }

    // Explicit source/dest rects so ID3D11VideoProcessor scales full-res Windows desktop
    // down to encode resolution in one single GPU pass (no CPU copy, Windows DPI stays native).
    RECT src_rect{ 0, 0, static_cast<LONG>(content_desc.InputWidth), static_cast<LONG>(content_desc.InputHeight) };
    RECT dst_rect{ 0, 0, static_cast<LONG>(ctx->width), static_cast<LONG>(ctx->height) };
    ctx->video_ctx->VideoProcessorSetStreamSourceRect(ctx->vp.Get(), 0, TRUE, &src_rect);
    ctx->video_ctx->VideoProcessorSetStreamDestRect(ctx->vp.Get(), 0, TRUE, &dst_rect);
    ctx->video_ctx->VideoProcessorSetOutputTargetRect(ctx->vp.Get(), TRUE, &dst_rect);

    // Disable driver auto-processing (dynamic contrast / video enhancement) which crushes
    // dark desktop grays to black, and lock Full-RGB (0-255) -> BT.709 Studio NV12 (16-235).
    ctx->video_ctx->VideoProcessorSetStreamAutoProcessingMode(ctx->vp.Get(), 0, FALSE);
    ComPtr<ID3D11VideoContext1> vc1;
    if (SUCCEEDED(ctx->video_ctx.As(&vc1))) {
        vc1->VideoProcessorSetStreamColorSpace1(ctx->vp.Get(), 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
        vc1->VideoProcessorSetOutputColorSpace1(ctx->vp.Get(), DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
    } else {
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE in_cs{};
        in_cs.Usage = 0;
        in_cs.RGB_Range = 0; // Full 0-255
        in_cs.YCbCr_Matrix = 1; // BT.709
        in_cs.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255;
        ctx->video_ctx->VideoProcessorSetStreamColorSpace(ctx->vp.Get(), 0, &in_cs);

        D3D11_VIDEO_PROCESSOR_COLOR_SPACE out_cs{};
        out_cs.Usage = 0;
        out_cs.RGB_Range = 1; // Studio 16-235
        out_cs.YCbCr_Matrix = 1; // BT.709
        out_cs.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_16_235;
        ctx->video_ctx->VideoProcessorSetOutputColorSpace(ctx->vp.Get(), &out_cs);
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

typedef NVENCSTATUS (NVENCAPI* PFN_NvEncodeAPICreateInstance)(NV_ENCODE_API_FUNCTION_LIST* functionList);

static void cleanup_nvenc_fields(AetherEncoderCtx* ctx) {
    if (!ctx) return;
    if (ctx->nvenc_encoder) {
        if (ctx->nvenc_bitstream_buf && ctx->nvenc.nvEncDestroyBitstreamBuffer) {
            ctx->nvenc.nvEncDestroyBitstreamBuffer(ctx->nvenc_encoder, ctx->nvenc_bitstream_buf);
        }
        if (ctx->nvenc_reg_resource && ctx->nvenc.nvEncUnregisterResource) {
            ctx->nvenc.nvEncUnregisterResource(ctx->nvenc_encoder, ctx->nvenc_reg_resource);
        }
        if (ctx->nvenc.nvEncDestroyEncoder) {
            ctx->nvenc.nvEncDestroyEncoder(ctx->nvenc_encoder);
        }
    }
    ctx->nvenc_bitstream_buf = nullptr;
    ctx->nvenc_reg_resource = nullptr;
    ctx->nvenc_encoder = nullptr;
    if (ctx->nvenc_dll) {
        FreeLibrary(ctx->nvenc_dll);
        ctx->nvenc_dll = nullptr;
    }
    ctx->use_nvenc_direct = false;
}

static bool try_init_nvenc_av1(AetherEncoderCtx* ctx, uint32_t bitrate_kbps) {
    HMODULE dll = LoadLibraryW(L"nvEncodeAPI64.dll");
    if (!dll) {
        std::fprintf(stderr, "[aether-host-native] nvEncodeAPI64.dll not found, falling back to MFT\n");
        return false;
    }
    auto create_fn = reinterpret_cast<PFN_NvEncodeAPICreateInstance>(
        GetProcAddress(dll, "NvEncodeAPICreateInstance")
    );
    if (!create_fn) {
        FreeLibrary(dll);
        return false;
    }

    ctx->nvenc_dll = dll;
    std::memset(&ctx->nvenc, 0, sizeof(ctx->nvenc));
    ctx->nvenc.version = NV_ENCODE_API_FUNCTION_LIST_VER;
    NVENCSTATUS st = create_fn(&ctx->nvenc);
    if (st != NV_ENC_SUCCESS) {
        std::fprintf(stderr, "[aether-host-native] NvEncodeAPICreateInstance failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }

    NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS session_params{};
    session_params.version = NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER;
    session_params.deviceType = NV_ENC_DEVICE_TYPE_DIRECTX;
    session_params.device = ctx->device.Get();
    session_params.apiVersion = NVENCAPI_VERSION;
    st = ctx->nvenc.nvEncOpenEncodeSessionEx(&session_params, &ctx->nvenc_encoder);
    if (st != NV_ENC_SUCCESS || !ctx->nvenc_encoder) {
        std::fprintf(stderr, "[aether-host-native] nvEncOpenEncodeSessionEx failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }

    // Verify AV1 GUID is supported on this GPU
    uint32_t guid_cnt = 0;
    ctx->nvenc.nvEncGetEncodeGUIDCount(ctx->nvenc_encoder, &guid_cnt);
    std::vector<GUID> guids(guid_cnt);
    if (guid_cnt > 0) {
        ctx->nvenc.nvEncGetEncodeGUIDs(ctx->nvenc_encoder, guids.data(), guid_cnt, &guid_cnt);
    }
    bool av1_ok = false;
    for (uint32_t i = 0; i < guid_cnt; ++i) {
        if (std::memcmp(&guids[i], &NV_ENC_CODEC_AV1_GUID, sizeof(GUID)) == 0) {
            av1_ok = true;
            break;
        }
    }
    if (!av1_ok) {
        std::fprintf(stderr, "[aether-host-native] GPU does not support NVENC AV1, falling back to MFT\n");
        cleanup_nvenc_fields(ctx);
        return false;
    }

    if (!init_gpu_bgra_to_nv12(ctx)) {
        std::fprintf(stderr, "[aether-host-native] init_gpu_bgra_to_nv12 failed for NVENC AV1\n");
        cleanup_nvenc_fields(ctx);
        return false;
    }
    ctx->use_nv12_conversion = true;

    NV_ENC_PRESET_CONFIG preset_cfg{};
    preset_cfg.version = NV_ENC_PRESET_CONFIG_VER;
    preset_cfg.presetCfg.version = NV_ENC_CONFIG_VER;
    st = ctx->nvenc.nvEncGetEncodePresetConfigEx(
        ctx->nvenc_encoder,
        NV_ENC_CODEC_AV1_GUID,
        NV_ENC_PRESET_P3_GUID,
        NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY,
        &preset_cfg
    );
    if (st != NV_ENC_SUCCESS) {
        std::fprintf(stderr, "[aether-host-native] nvEncGetEncodePresetConfigEx(P3/ULL) failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }

    uint32_t safe_fps = ctx->fps > 0 ? ctx->fps : 60;
    uint32_t bps = bitrate_kbps * 1000;
    // vbvBufferSize / vbvInitialDelay are in BITS. Give 6 frames of headroom (min 512 kbits)
    // so IDR keyframes & sudden motion bursts stay sharp instead of shattering into macroblocks.
    uint32_t vbv_bits = std::max<uint32_t>((bps / safe_fps) * 6, 524288u);

    ctx->nvenc_config = preset_cfg.presetCfg;
    ctx->nvenc_config.version = NV_ENC_CONFIG_VER;
    ctx->nvenc_config.profileGUID = NV_ENC_AV1_PROFILE_MAIN_GUID;
    ctx->nvenc_config.gopLength = NVENC_INFINITE_GOPLENGTH;
    ctx->nvenc_config.frameIntervalP = 1; // No B-frames

    // Low-latency CBR with Spatial AQ & proper keyframe budget (fixes blocky AV1 text/UI/IDR).
    ctx->nvenc_config.rcParams.rateControlMode = NV_ENC_PARAMS_RC_CBR;
    ctx->nvenc_config.rcParams.targetQuality = 0;
    ctx->nvenc_config.rcParams.averageBitRate = bps;
    ctx->nvenc_config.rcParams.maxBitRate = bps;
    ctx->nvenc_config.rcParams.vbvBufferSize = vbv_bits;
    ctx->nvenc_config.rcParams.vbvInitialDelay = vbv_bits;
    ctx->nvenc_config.rcParams.enableAQ = 1;
    ctx->nvenc_config.rcParams.aqStrength = 8;
    ctx->nvenc_config.rcParams.multiPass = NV_ENC_MULTI_PASS_DISABLED;
    ctx->nvenc_config.rcParams.zeroReorderDelay = 1;
    ctx->nvenc_config.rcParams.enableLookahead = 0;
    ctx->nvenc_config.rcParams.lowDelayKeyFrameScale = 0;

    auto& av1 = ctx->nvenc_config.encodeCodecConfig.av1Config;
    av1.chromaFormatIDC = 1;
    av1.inputBitDepth = NV_ENC_BIT_DEPTH_8;
    av1.outputBitDepth = NV_ENC_BIT_DEPTH_8;
    av1.idrPeriod = NVENC_INFINITE_GOPLENGTH;
    av1.repeatSeqHdr = 1;
    av1.disableSeqHdr = 0;
    av1.outputAnnexBFormat = 0; // Low-Overhead Bitstream Format OBUs for MediaCodec
    av1.maxNumRefFramesInDPB = 1;
    av1.numFwdRefs = NV_ENC_NUM_REF_FRAMES_1;
    av1.numBwdRefs = static_cast<NV_ENC_NUM_REF_FRAMES>(0);
    av1.tfLevel = static_cast<NV_ENC_TEMPORAL_FILTER_LEVEL>(0);
    av1.colorPrimaries = NV_ENC_VUI_COLOR_PRIMARIES_BT709;
    av1.transferCharacteristics = NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
    av1.matrixCoefficients = NV_ENC_VUI_MATRIX_COEFFS_BT709;
    av1.colorRange = 0;

    std::memset(&ctx->nvenc_init_params, 0, sizeof(ctx->nvenc_init_params));
    ctx->nvenc_init_params.version = NV_ENC_INITIALIZE_PARAMS_VER;
    ctx->nvenc_init_params.encodeGUID = NV_ENC_CODEC_AV1_GUID;
    ctx->nvenc_init_params.presetGUID = NV_ENC_PRESET_P3_GUID;
    ctx->nvenc_init_params.tuningInfo = NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY;
    ctx->nvenc_init_params.encodeWidth = ctx->width;
    ctx->nvenc_init_params.encodeHeight = ctx->height;
    ctx->nvenc_init_params.darWidth = ctx->width;
    ctx->nvenc_init_params.darHeight = ctx->height;
    ctx->nvenc_init_params.frameRateNum = safe_fps;
    ctx->nvenc_init_params.frameRateDen = 1;
    ctx->nvenc_init_params.enablePTD = 1;
    ctx->nvenc_init_params.enableEncodeAsync = 0;
    ctx->nvenc_init_params.encodeConfig = &ctx->nvenc_config;
    ctx->nvenc_init_params.maxEncodeWidth = ctx->width;
    ctx->nvenc_init_params.maxEncodeHeight = ctx->height;

    st = ctx->nvenc.nvEncInitializeEncoder(ctx->nvenc_encoder, &ctx->nvenc_init_params);
    if (st != NV_ENC_SUCCESS) {
        std::fprintf(stderr, "[aether-host-native] nvEncInitializeEncoder(AV1) failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }

    NV_ENC_REGISTER_RESOURCE reg{};
    reg.version = NV_ENC_REGISTER_RESOURCE_VER;
    reg.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
    reg.width = ctx->width;
    reg.height = ctx->height;
    reg.pitch = 0;
    reg.resourceToRegister = ctx->nv12_tex.Get();
    reg.bufferFormat = NV_ENC_BUFFER_FORMAT_NV12;
    reg.bufferUsage = NV_ENC_INPUT_IMAGE;
    st = ctx->nvenc.nvEncRegisterResource(ctx->nvenc_encoder, &reg);
    if (st != NV_ENC_SUCCESS) {
        std::fprintf(stderr, "[aether-host-native] nvEncRegisterResource failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }
    ctx->nvenc_reg_resource = reg.registeredResource;

    NV_ENC_CREATE_BITSTREAM_BUFFER bs_buf{};
    bs_buf.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER;
    st = ctx->nvenc.nvEncCreateBitstreamBuffer(ctx->nvenc_encoder, &bs_buf);
    if (st != NV_ENC_SUCCESS) {
        std::fprintf(stderr, "[aether-host-native] nvEncCreateBitstreamBuffer failed: %d\n", st);
        cleanup_nvenc_fields(ctx);
        return false;
    }
    ctx->nvenc_bitstream_buf = bs_buf.bitstreamBuffer;
    ctx->use_nvenc_direct = true;

    std::fprintf(stderr, "[aether-host-native] NVENC SDK AV1 ready: %ux%u@%u max=%u kbps vbv=%u bits (P3/ULL, AQ=8, DPB=1)\n",
                 ctx->width, ctx->height, safe_fps, bitrate_kbps, vbv_bits);
    return true;
}

static int32_t encode_nvenc_av1(
    AetherEncoderCtx* ctx,
    ID3D11Texture2D* src_tex,
    int64_t pts_100ns,
    bool force_keyframe,
    uint8_t* out_buf,
    uint32_t out_cap
) {
    std::lock_guard<std::mutex> lock_guard(ctx->nvenc_mtx);

    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd{};
    ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    ivd.Texture2D.MipSlice = 0;
    ComPtr<ID3D11VideoProcessorInputView> vp_in;
    if (FAILED(ctx->video_dev->CreateVideoProcessorInputView(src_tex, ctx->vp_enum.Get(), &ivd, &vp_in))) {
        return -2;
    }
    D3D11_VIDEO_PROCESSOR_STREAM stream{};
    stream.Enable = TRUE;
    stream.pInputSurface = vp_in.Get();
    if (FAILED(ctx->video_ctx->VideoProcessorBlt(ctx->vp.Get(), ctx->vp_out.Get(), 0, 1, &stream))) {
        return -2;
    }

    NV_ENC_MAP_INPUT_RESOURCE map_res{};
    map_res.version = NV_ENC_MAP_INPUT_RESOURCE_VER;
    map_res.registeredResource = ctx->nvenc_reg_resource;
    NVENCSTATUS st = ctx->nvenc.nvEncMapInputResource(ctx->nvenc_encoder, &map_res);
    if (st != NV_ENC_SUCCESS) {
        return -3;
    }

    NV_ENC_PIC_PARAMS pic{};
    pic.version = NV_ENC_PIC_PARAMS_VER;
    pic.inputBuffer = map_res.mappedResource;
    pic.bufferFmt = map_res.mappedBufferFmt;
    pic.inputWidth = ctx->width;
    pic.inputHeight = ctx->height;
    pic.outputBitstream = ctx->nvenc_bitstream_buf;
    pic.pictureStruct = NV_ENC_PIC_STRUCT_FRAME;
    pic.inputTimeStamp = static_cast<uint64_t>(pts_100ns);
    if (force_keyframe || ctx->pending_idr_header) {
        ctx->pending_idr_header = true;
        pic.encodePicFlags = NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS;
    }

    st = ctx->nvenc.nvEncEncodePicture(ctx->nvenc_encoder, &pic);
    int32_t copied = -4;
    if (st == NV_ENC_SUCCESS) {
        NV_ENC_LOCK_BITSTREAM bs_lock{};
        bs_lock.version = NV_ENC_LOCK_BITSTREAM_VER;
        bs_lock.outputBitstream = ctx->nvenc_bitstream_buf;
        bs_lock.doNotWait = 0;
        if (ctx->nvenc.nvEncLockBitstream(ctx->nvenc_encoder, &bs_lock) == NV_ENC_SUCCESS) {
            uint32_t copy_len = std::min<uint32_t>(bs_lock.bitstreamSizeInBytes, out_cap);
            std::memcpy(out_buf, bs_lock.bitstreamBufferPtr, copy_len);
            copied = static_cast<int32_t>(copy_len);
            ctx->nvenc.nvEncUnlockBitstream(ctx->nvenc_encoder, ctx->nvenc_bitstream_buf);
            if (copied > 0) {
                ctx->pending_idr_header = false;
            }

            static int nv_logs = 0;
            if (nv_logs++ < 5 && copied >= 8) {
                std::fprintf(stderr, "[aether-host-native] NVENC AV1 frame #%d: %d bytes (idr=%d, picType=%d) hdr=%02X %02X %02X %02X %02X %02X %02X %02X\n",
                             nv_logs, copied, force_keyframe ? 1 : 0, static_cast<int>(bs_lock.pictureType),
                             out_buf[0], out_buf[1], out_buf[2], out_buf[3],
                             out_buf[4], out_buf[5], out_buf[6], out_buf[7]);
            }
        }
    } else if (st == NV_ENC_ERR_NEED_MORE_INPUT) {
        copied = 0;
    }

    ctx->nvenc.nvEncUnmapInputResource(ctx->nvenc_encoder, map_res.mappedResource);
    return copied;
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
    return aether_encoder_create_scaled(d3d11_device, width, height, width, height, fps, bitrate_kbps, codec, ten_bit);
}

AetherEncoderCtx* aether_encoder_create_scaled(
    void* d3d11_device,
    uint32_t in_width,
    uint32_t in_height,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    uint32_t bitrate_kbps,
    AetherCodec codec,
    bool ten_bit
) {
    if (!d3d11_device || width == 0 || height == 0) return nullptr;
    auto* ctx = new AetherEncoderCtx();
    ctx->device = static_cast<ID3D11Device*>(d3d11_device);
    ctx->in_width = (in_width > 0) ? in_width : width;
    ctx->in_height = (in_height > 0) ? in_height : height;
    ctx->width = width;
    ctx->height = height;
    ctx->fps = fps;
    ctx->codec = codec;

    if (codec == AETHER_CODEC_AV1 && !ten_bit) {
        if (try_init_nvenc_av1(ctx, bitrate_kbps)) {
            return ctx;
        }
        // Reset VP objects in case partial init happened before fallback
        ctx->vp_out.Reset();
        ctx->nv12_tex.Reset();
        ctx->vp.Reset();
        ctx->vp_enum.Reset();
        ctx->video_ctx.Reset();
        ctx->video_dev.Reset();
        ctx->use_nv12_conversion = false;
    }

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
        v.ulVal = eAVEncCommonRateControlMode_PeakConstrainedVBR;
        if (FAILED(codec_api->SetValue(&CODECAPI_AVEncCommonRateControlMode, &v))) {
            v.ulVal = eAVEncCommonRateControlMode_CBR;
            codec_api->SetValue(&CODECAPI_AVEncCommonRateControlMode, &v);
        }
        v.ulVal = 1;
        codec_api->SetValue(&CODECAPI_AVEncVideoTemporalLayerCount, &v);
        v.ulVal = bitrate_kbps * 1000;
        codec_api->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &v);
        v.ulVal = 0;
        codec_api->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &v);
        v.ulVal = (fps > 0 ? fps * 10 : 600);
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
    out_type->SetUINT32(MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709);
    out_type->SetUINT32(MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709);
    out_type->SetUINT32(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709);
    out_type->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235);
    hr = ctx->encoder->SetOutputType(0, out_type.Get(), 0);
    if (FAILED(hr)) {
        std::fprintf(stderr, "[aether-native] SetOutputType failed: 0x%08lX\n", hr);
        aether_encoder_destroy(ctx);
        return nullptr;
    }

    // Enumerate input types supported by this MFT (preferring NV12; when scaling, skip ARGB32
    // so ID3D11VideoProcessor always performs the GPU downscale cleanly).
    const bool needs_scale = (ctx->in_width != ctx->width || ctx->in_height != ctx->height);
    bool input_set = false;
    GUID desired_in = ten_bit ? MFVideoFormat_P010 : MFVideoFormat_NV12;
    const int max_passes = needs_scale ? 1 : 2;
    for (int pass = 0; pass < max_passes && !input_set; ++pass) {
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
            if (sub == target_sub) {
                MFSetAttributeSize(avail.Get(), MF_MT_FRAME_SIZE, width, height);
                MFSetAttributeRatio(avail.Get(), MF_MT_FRAME_RATE, fps, 1);
                MFSetAttributeRatio(avail.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
                avail->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
                avail->SetUINT32(MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709);
                avail->SetUINT32(MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709);
                avail->SetUINT32(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709);
                avail->SetUINT32(
                    MF_MT_VIDEO_NOMINAL_RANGE,
                    (sub == MFVideoFormat_ARGB32) ? MFNominalRange_0_255 : MFNominalRange_16_235
                );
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
    if (!ctx || !d3d11_texture || !out_buf) return -1;
    if (ctx->use_nvenc_direct) {
        return encode_nvenc_av1(
            ctx,
            static_cast<ID3D11Texture2D*>(d3d11_texture),
            pts_100ns,
            force_keyframe,
            out_buf,
            out_cap
        );
    }
    if (!ctx->encoder) return -1;

    if (force_keyframe) {
        ctx->pending_idr_header = true;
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
        DWORD hdr_len = 0;
        const bool need_seq_hdr = force_keyframe || ctx->pending_idr_header;
        if (need_seq_hdr && !ctx->seq_header.empty()) {
            if (ctx->codec == AETHER_CODEC_AV1) {
                // AV1 Temporal Unit must start with OBU_TEMPORAL_DELIMITER (0x12 0x00).
                // Only insert seq_header AFTER 0x12 0x00 if not already present.
                bool has_td = (cur_len >= 2 && ptr[0] == 0x12 && ptr[1] == 0x00);
                bool has_seq = (has_td && cur_len >= 3 && ((ptr[2] & 0x78) >> 3) == 1)
                            || (cur_len >= 1 && ((ptr[0] & 0x78) >> 3) == 1);
                if (!has_seq && has_td && out_cap >= 2 + ctx->seq_header.size()) {
                    std::memcpy(out_buf, ptr, 2);
                    std::memcpy(out_buf + 2, ctx->seq_header.data(), ctx->seq_header.size());
                    DWORD rem_copy = std::min<DWORD>(cur_len - 2, out_cap - 2 - static_cast<DWORD>(ctx->seq_header.size()));
                    std::memcpy(out_buf + 2 + ctx->seq_header.size(), ptr + 2, rem_copy);
                    copied = static_cast<int32_t>(2 + ctx->seq_header.size() + rem_copy);
                    hdr_len = static_cast<DWORD>(ctx->seq_header.size());
                } else {
                    DWORD body_copy = std::min<DWORD>(cur_len, out_cap);
                    std::memcpy(out_buf, ptr, body_copy);
                    copied = static_cast<int32_t>(body_copy);
                }
            } else {
                hdr_len = static_cast<DWORD>(ctx->seq_header.size());
                DWORD body_copy = std::min<DWORD>(cur_len, out_cap > hdr_len ? out_cap - hdr_len : 0);
                if (out_cap >= hdr_len) {
                    std::memcpy(out_buf, ctx->seq_header.data(), hdr_len);
                }
                std::memcpy(out_buf + hdr_len, ptr, body_copy);
                copied = static_cast<int32_t>(hdr_len + body_copy);
            }
        } else {
            DWORD body_copy = std::min<DWORD>(cur_len, out_cap);
            std::memcpy(out_buf, ptr, body_copy);
            copied = static_cast<int32_t>(body_copy);
        }
        if (copied > 0) {
            ctx->pending_idr_header = false;
        }
        out_buf_mf->Unlock();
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

int32_t aether_encoder_set_bitrate(AetherEncoderCtx* ctx, uint32_t bitrate_kbps) {
    if (!ctx || bitrate_kbps == 0) return -1;
    if (ctx->use_nvenc_direct && ctx->nvenc_encoder) {
        std::lock_guard<std::mutex> lock_guard(ctx->nvenc_mtx);
        uint32_t safe_fps = ctx->fps > 0 ? ctx->fps : 60;
        uint32_t bps = bitrate_kbps * 1000;
        uint32_t vbv_bits = std::max<uint32_t>((bps / safe_fps) * 6, 524288u);
        ctx->nvenc_config.rcParams.averageBitRate = bps;
        ctx->nvenc_config.rcParams.maxBitRate = bps;
        ctx->nvenc_config.rcParams.vbvBufferSize = vbv_bits;
        ctx->nvenc_config.rcParams.vbvInitialDelay = vbv_bits;

        NV_ENC_RECONFIGURE_PARAMS reconf{};
        reconf.version = NV_ENC_RECONFIGURE_PARAMS_VER;
        reconf.reInitEncodeParams = ctx->nvenc_init_params;
        reconf.reInitEncodeParams.encodeConfig = &ctx->nvenc_config;
        return (ctx->nvenc.nvEncReconfigureEncoder(ctx->nvenc_encoder, &reconf) == NV_ENC_SUCCESS) ? 0 : -3;
    }
    if (!ctx->encoder) return -1;
    ComPtr<ICodecAPI> codec_api;
    if (FAILED(ctx->encoder.As(&codec_api))) return -2;
    VARIANT v{};
    v.vt = VT_UI4;
    v.ulVal = bitrate_kbps * 1000;
    return SUCCEEDED(codec_api->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &v)) ? 0 : -3;
}

void aether_encoder_destroy(AetherEncoderCtx* ctx) {
    if (!ctx) return;
    cleanup_nvenc_fields(ctx);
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
