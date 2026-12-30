#pragma once
#include "aether_mac_native.h"
#include "mac_bitstream.hpp"
#include <CoreVideo/CoreVideo.h>
#include <VideoToolbox/VideoToolbox.h>
#include <cstdint>
#include <vector>

using AetherMacFrameCallback = void (*)(void* user_data, CVPixelBufferRef pixel_buf);

/// Hardware-accelerated VideoToolbox decoder (H.264 & HEVC).
class AetherMacVtDecoder {
public:
    explicit AetherMacVtDecoder(AetherMacCodec codec);
    ~AetherMacVtDecoder();

    AetherMacVtDecoder(const AetherMacVtDecoder&) = delete;
    AetherMacVtDecoder& operator=(const AetherMacVtDecoder&) = delete;

    /// Decodes an Annex-B frame and invokes `callback` synchronously with the output CVPixelBuffer.
    /// Returns 0 on success, 1 if waiting for parameter sets (SPS/PPS/VPS), negative on error.
    int32_t decode_annexb(
        const uint8_t* data,
        size_t len,
        AetherMacFrameCallback callback,
        void* user_data
    );
    void reset_codec(AetherMacCodec codec);

private:
    bool ensure_session();
    void destroy_session();

    AetherMacBitstreamParser parser_;
    VTDecompressionSessionRef session_ = nullptr;
    std::vector<uint8_t> avcc_buf_;
    AetherMacFrameCallback active_cb_ = nullptr;
    void* active_user_ = nullptr;
    int64_t frame_pts_ = 0;

    static void vt_output_callback(
        void* decompression_output_refcon,
        void* source_frame_refcon,
        OSStatus status,
        VTDecodeInfoFlags info_flags,
        CVImageBufferRef image_buffer,
        CMTime presentation_time_stamp,
        CMTime presentation_duration
    );
};
