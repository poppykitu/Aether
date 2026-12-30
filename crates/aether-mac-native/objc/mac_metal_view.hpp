#pragma once
#import <CoreVideo/CoreVideo.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#include <cstdint>

/// Zero-copy Metal renderer for CVPixelBufferRef (NV12 BT.709 video/full range).
class AetherMacMetalView {
public:
    AetherMacMetalView();
    ~AetherMacMetalView();

    AetherMacMetalView(const AetherMacMetalView&) = delete;
    AetherMacMetalView& operator=(const AetherMacMetalView&) = delete;

    bool attach_layer(CAMetalLayer* layer);
    void set_drawable_size(uint32_t width, uint32_t height);
    void set_keep_aspect(bool keep);
    bool present_pixel_buffer(CVPixelBufferRef pixel_buf);

private:
    bool build_pipeline();

    id<MTLDevice> device_ = nil;
    id<MTLCommandQueue> queue_ = nil;
    id<MTLRenderPipelineState> pipeline_ = nil;
    id<MTLSamplerState> sampler_ = nil;
    CAMetalLayer* layer_ = nil;
    CVMetalTextureCacheRef tex_cache_ = nullptr;
    bool keep_aspect_ = true;
};
