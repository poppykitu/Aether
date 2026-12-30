#include "mac_vt_decoder.hpp"
#import <Foundation/Foundation.h>
#include <cstdio>
#include <new>

static void ensure_vt_callback(
    AetherMacVtDecoder* self,
    OSStatus status,
    CVImageBufferRef image_buffer,
    AetherMacFrameCallback cb,
    void* user
) {
    (void)self;
    if (status == noErr && image_buffer && cb) {
        cb(user, static_cast<CVPixelBufferRef>(image_buffer));
    }
}

void AetherMacVtDecoder::vt_output_callback(
    void* decompression_output_refcon,
    void* /*source_frame_refcon*/,
    OSStatus status,
    VTDecodeInfoFlags /*info_flags*/,
    CVImageBufferRef image_buffer,
    CMTime /*pts*/,
    CMTime /*duration*/
) {
    auto* self = reinterpret_cast<AetherMacVtDecoder*>(decompression_output_refcon);
    if (!self) return;
    ensure_vt_callback(self, status, image_buffer, self->active_cb_, self->active_user_);
}

AetherMacVtDecoder::AetherMacVtDecoder(AetherMacCodec codec) : parser_(codec) {}

AetherMacVtDecoder::~AetherMacVtDecoder() {
    destroy_session();
}

void AetherMacVtDecoder::reset_codec(AetherMacCodec codec) {
    if (parser_.codec() == codec) return;
    destroy_session();
    parser_.~AetherMacBitstreamParser();
    new (&parser_) AetherMacBitstreamParser(codec);
    frame_pts_ = 0;
}

void AetherMacVtDecoder::destroy_session() {
    if (session_) {
        VTDecompressionSessionWaitForAsynchronousFrames(session_);
        VTDecompressionSessionInvalidate(session_);
        CFRelease(session_);
        session_ = nullptr;
    }
}

bool AetherMacVtDecoder::ensure_session() {
    CMVideoFormatDescriptionRef fmt = parser_.format_desc();
    if (!fmt) return false;
    if (session_) {
        if (VTDecompressionSessionCanAcceptFormatDescription(session_, fmt)) {
            return true;
        }
        destroy_session();
    }

    NSDictionary* spec = @{
        (__bridge NSString*)kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: @YES,
    };
    NSDictionary* attrs = @{
        (__bridge NSString*)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange),
        (__bridge NSString*)kCVPixelBufferMetalCompatibilityKey: @YES,
        (__bridge NSString*)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };

    VTDecompressionOutputCallbackRecord cb{};
    cb.decompressionOutputCallback = &AetherMacVtDecoder::vt_output_callback;
    cb.decompressionOutputRefCon = this;

    OSStatus status = VTDecompressionSessionCreate(
        kCFAllocatorDefault,
        fmt,
        (__bridge CFDictionaryRef)spec,
        (__bridge CFDictionaryRef)attrs,
        &cb,
        &session_
    );
    if (status != noErr || !session_) {
        std::fprintf(stderr, "[aether-mac-native] VTDecompressionSessionCreate failed: %d\n", static_cast<int>(status));
        session_ = nullptr;
        return false;
    }
    VTSessionSetProperty(session_, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    return true;
}

int32_t AetherMacVtDecoder::decode_annexb(
    const uint8_t* data,
    size_t len,
    AetherMacFrameCallback callback,
    void* user_data
) {
    bool fmt_changed = false;
    if (!parser_.parse_frame(data, len, avcc_buf_, &fmt_changed)) {
        return 1; // Waiting for SPS/PPS/VPS or empty frame
    }
    if (fmt_changed && session_) {
        destroy_session();
    }
    if (!ensure_session()) {
        return -1;
    }

    CMBlockBufferRef block_buf = nullptr;
    OSStatus status = CMBlockBufferCreateWithMemoryBlock(
        kCFAllocatorDefault,
        avcc_buf_.data(),
        avcc_buf_.size(),
        kCFAllocatorNull,
        nullptr,
        0,
        avcc_buf_.size(),
        0,
        &block_buf
    );
    if (status != noErr || !block_buf) {
        return -2;
    }

    size_t sample_size = avcc_buf_.size();
    CMSampleTimingInfo timing{};
    timing.duration = kCMTimeInvalid;
    timing.presentationTimeStamp = CMTimeMake(frame_pts_++, 60);
    timing.decodeTimeStamp = kCMTimeInvalid;

    CMSampleBufferRef sample_buf = nullptr;
    status = CMSampleBufferCreateReady(
        kCFAllocatorDefault,
        block_buf,
        parser_.format_desc(),
        1,
        1,
        &timing,
        1,
        &sample_size,
        &sample_buf
    );
    CFRelease(block_buf);
    if (status != noErr || !sample_buf) {
        return -3;
    }

    active_cb_ = callback;
    active_user_ = user_data;
    VTDecodeInfoFlags info_flags = 0;
    status = VTDecompressionSessionDecodeFrame(session_, sample_buf, 0, nullptr, &info_flags);
    CFRelease(sample_buf);
    active_cb_ = nullptr;
    active_user_ = nullptr;

    return (status == noErr) ? 0 : -4;
}

extern "C" {

bool aether_mac_decoder_is_supported(AetherMacCodec codec) {
    switch (codec) {
        case AETHER_MAC_CODEC_H264:
            return true;
        case AETHER_MAC_CODEC_HEVC:
            return VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC);
        case AETHER_MAC_CODEC_AV1:
            // Advertise false until OBU av1C muxing is wired so Windows host selects HEVC/H.264.
            return false;
        default:
            return false;
    }
}

} // extern "C"
