#import "AetherIosMedia.h"
#include "AetherBitstream.hpp"
#import <VideoToolbox/VideoToolbox.h>
#include <memory>
#include <vector>

@implementation AetherIosHardwareCaps

+ (BOOL)supportsHEVC {
    return VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC) ? YES : NO;
}

+ (BOOL)supports10BitHEVC {
    // Modern Apple Silicon iPhones (A11+) support hardware 10-bit HEVC decoding.
    return [self supportsHEVC];
}

@end

@interface AetherVideoDecoder () {
    std::unique_ptr<AetherIosBitstreamParser> _parser;
    VTDecompressionSessionRef _session;
    std::vector<uint8_t> _avccBuf;
    int64_t _framePts;
    void (^_activeCallback)(CVPixelBufferRef);
}
@end

static void aether_ios_vt_callback(
    void* refcon,
    void* /*sourceRefCon*/,
    OSStatus status,
    VTDecodeInfoFlags /*flags*/,
    CVImageBufferRef imageBuffer,
    CMTime /*pts*/,
    CMTime /*duration*/
) {
    if (status != noErr || !imageBuffer || !refcon) return;
    auto* blockPtr = reinterpret_cast<void (^__unsafe_unretained *)(CVPixelBufferRef)>(refcon);
    if (blockPtr && *blockPtr) {
        (*blockPtr)(static_cast<CVPixelBufferRef>(imageBuffer));
    }
}

@implementation AetherVideoDecoder

- (instancetype)initWithCodec:(AetherIosCodec)codec {
    self = [super init];
    if (self) {
        _parser = std::make_unique<AetherIosBitstreamParser>(static_cast<int>(codec));
        _session = nullptr;
        _framePts = 0;
    }
    return self;
}

- (void)dealloc {
    [self invalidate];
}

- (void)invalidate {
    if (_session) {
        VTDecompressionSessionWaitForAsynchronousFrames(_session);
        VTDecompressionSessionInvalidate(_session);
        CFRelease(_session);
        _session = nullptr;
    }
}

- (void)resetCodec:(AetherIosCodec)codec {
    if (_parser && _parser->codec_id() == static_cast<int>(codec)) return;
    [self invalidate];
    _parser = std::make_unique<AetherIosBitstreamParser>(static_cast<int>(codec));
    _framePts = 0;
}

- (BOOL)ensureSession {
    CMVideoFormatDescriptionRef fmt = _parser ? _parser->format_desc() : nullptr;
    if (!fmt) return NO;
    if (_session) {
        if (VTDecompressionSessionCanAcceptFormatDescription(_session, fmt)) {
            return YES;
        }
        [self invalidate];
    }

    NSDictionary* attrs = @{
        (__bridge NSString*)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange),
        (__bridge NSString*)kCVPixelBufferMetalCompatibilityKey: @YES,
        (__bridge NSString*)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };

    VTDecompressionOutputCallbackRecord cb{};
    cb.decompressionOutputCallback = &aether_ios_vt_callback;
    cb.decompressionOutputRefCon = &_activeCallback;

    OSStatus st = VTDecompressionSessionCreate(
        kCFAllocatorDefault,
        fmt,
        nullptr,
        (__bridge CFDictionaryRef)attrs,
        &cb,
        &_session
    );
    if (st != noErr || !_session) {
        _session = nullptr;
        return NO;
    }
    VTSessionSetProperty(_session, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    return YES;
}

- (int32_t)decodeAnnexB:(const uint8_t *)data
                 length:(NSUInteger)length
                onFrame:(void (^)(CVPixelBufferRef pixelBuffer))onFrame {
    if (!_parser || !data || length == 0) return -1;
    bool fmtChanged = false;
    if (!_parser->parse_frame(data, length, _avccBuf, &fmtChanged)) {
        return 1; // Waiting for SPS/PPS/VPS
    }
    if (fmtChanged && _session) {
        [self invalidate];
    }
    if (![self ensureSession]) {
        return -2;
    }

    CMBlockBufferRef blockBuf = nullptr;
    OSStatus st = CMBlockBufferCreateWithMemoryBlock(
        kCFAllocatorDefault,
        _avccBuf.data(),
        _avccBuf.size(),
        kCFAllocatorNull,
        nullptr,
        0,
        _avccBuf.size(),
        0,
        &blockBuf
    );
    if (st != noErr || !blockBuf) return -3;

    size_t sampleSize = _avccBuf.size();
    CMSampleTimingInfo timing{};
    timing.duration = kCMTimeInvalid;
    timing.presentationTimeStamp = CMTimeMake(_framePts++, 120);
    timing.decodeTimeStamp = kCMTimeInvalid;

    CMSampleBufferRef sampleBuf = nullptr;
    st = CMSampleBufferCreateReady(
        kCFAllocatorDefault,
        blockBuf,
        _parser->format_desc(),
        1,
        1,
        &timing,
        1,
        &sampleSize,
        &sampleBuf
    );
    CFRelease(blockBuf);
    if (st != noErr || !sampleBuf) return -4;

    _activeCallback = onFrame;
    VTDecodeInfoFlags flags = 0;
    st = VTDecompressionSessionDecodeFrame(_session, sampleBuf, 0, nullptr, &flags);
    CFRelease(sampleBuf);
    _activeCallback = nil;

    // If iOS backgrounding invalidated the VT hardware decoder, drop and rebuild next keyframe.
    if (st == kVTInvalidSessionErr) {
        [self invalidate];
    }
    return (st == noErr) ? 0 : -5;
}

@end
