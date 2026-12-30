#include "mac_metal_view.hpp"
#import <Foundation/Foundation.h>
#include <algorithm>
#include <cstdio>

static const char* kNv12ShaderSource = R"(
#include <metal_stdlib>
using namespace metal;

struct VertexOut {
    float4 position [[position]];
    float2 texcoord;
};

vertex VertexOut vs_fullscreen(uint vid [[vertex_id]]) {
    float2 positions[4] = {
        float2(-1.0, -1.0),
        float2( 1.0, -1.0),
        float2(-1.0,  1.0),
        float2( 1.0,  1.0),
    };
    float2 uvs[4] = {
        float2(0.0, 1.0),
        float2(1.0, 1.0),
        float2(0.0, 0.0),
        float2(1.0, 0.0),
    };
    VertexOut out;
    out.position = float4(positions[vid], 0.0, 1.0);
    out.texcoord = uvs[vid];
    return out;
}

fragment float4 fs_nv12(
    VertexOut in [[stage_in]],
    texture2d<float, access::sample> tex_y [[texture(0)]],
    texture2d<float, access::sample> tex_cbcr [[texture(1)]],
    sampler samp [[sampler(0)]],
    constant float& is_full_range [[buffer(0)]]
) {
    float y_raw = tex_y.sample(samp, in.texcoord).r;
    float2 uv_raw = tex_cbcr.sample(samp, in.texcoord).rg;

    float y = is_full_range > 0.5 ? y_raw : (y_raw - (16.0 / 255.0)) * (255.0 / 219.0);
    float u = (uv_raw.x - 0.5) * (is_full_range > 0.5 ? 1.0 : (255.0 / 224.0));
    float v = (uv_raw.y - 0.5) * (is_full_range > 0.5 ? 1.0 : (255.0 / 224.0));

    // BT.709 YCbCr -> RGB
    float r = y + 1.5748 * v;
    float g = y - 0.187324 * u - 0.468124 * v;
    float b = y + 1.8556 * u;
    return float4(clamp(float3(r, g, b), 0.0, 1.0), 1.0);
}
)";

AetherMacMetalView::AetherMacMetalView() {
    device_ = MTLCreateSystemDefaultDevice();
    if (!device_) return;
    queue_ = [device_ newCommandQueue];
    CVMetalTextureCacheCreate(kCFAllocatorDefault, nullptr, device_, nullptr, &tex_cache_);
    build_pipeline();
}

AetherMacMetalView::~AetherMacMetalView() {
    if (tex_cache_) {
        CFRelease(tex_cache_);
        tex_cache_ = nullptr;
    }
    layer_ = nil;
    sampler_ = nil;
    pipeline_ = nil;
    queue_ = nil;
    device_ = nil;
}

bool AetherMacMetalView::build_pipeline() {
    if (!device_) return false;
    NSError* err = nil;
    NSString* src = [NSString stringWithUTF8String:kNv12ShaderSource];
    id<MTLLibrary> lib = [device_ newLibraryWithSource:src options:nil error:&err];
    if (!lib) {
        std::fprintf(stderr, "[aether-mac-native] Metal shader compile failed: %s\n",
                     err ? [[err localizedDescription] UTF8String] : "unknown");
        return false;
    }
    MTLRenderPipelineDescriptor* desc = [[MTLRenderPipelineDescriptor alloc] init];
    desc.vertexFunction = [lib newFunctionWithName:@"vs_fullscreen"];
    desc.fragmentFunction = [lib newFunctionWithName:@"fs_nv12"];
    desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;

    pipeline_ = [device_ newRenderPipelineStateWithDescriptor:desc error:&err];
    if (!pipeline_) {
        std::fprintf(stderr, "[aether-mac-native] Metal pipeline failed: %s\n",
                     err ? [[err localizedDescription] UTF8String] : "unknown");
        return false;
    }

    MTLSamplerDescriptor* sdesc = [[MTLSamplerDescriptor alloc] init];
    sdesc.minFilter = MTLSamplerMinMagFilterLinear;
    sdesc.magFilter = MTLSamplerMinMagFilterLinear;
    sdesc.sAddressMode = MTLSamplerAddressModeClampToEdge;
    sdesc.tAddressMode = MTLSamplerAddressModeClampToEdge;
    sampler_ = [device_ newSamplerStateWithDescriptor:sdesc];
    return sampler_ != nil;
}

bool AetherMacMetalView::attach_layer(CAMetalLayer* layer) {
    if (!device_ || !layer) return false;
    layer_ = layer;
    layer_.device = device_;
    layer_.pixelFormat = MTLPixelFormatBGRA8Unorm;
    layer_.framebufferOnly = YES;
    layer_.displaySyncEnabled = NO;
    return true;
}

void AetherMacMetalView::set_drawable_size(uint32_t width, uint32_t height) {
    if (!layer_ || width == 0 || height == 0) return;
    layer_.drawableSize = CGSizeMake(width, height);
}

static MTLViewport compute_video_viewport(
    double dw,
    double dh,
    uint32_t src_w,
    uint32_t src_h,
    bool keep_aspect
) {
    MTLViewport vp{0.0, 0.0, dw, dh, 0.0, 1.0};
    if (keep_aspect && src_w > 0 && src_h > 0 && dw > 0.0 && dh > 0.0) {
        double src_aspect = static_cast<double>(src_w) / static_cast<double>(src_h);
        double dst_aspect = dw / dh;
        if (dst_aspect > src_aspect) {
            vp.width = dh * src_aspect;
            vp.originX = (dw - vp.width) * 0.5;
        } else {
            vp.height = dw / src_aspect;
            vp.originY = (dh - vp.height) * 0.5;
        }
    }
    return vp;
}

void AetherMacMetalView::set_keep_aspect(bool keep) {
    keep_aspect_.store(keep, std::memory_order_relaxed);
}

bool AetherMacMetalView::map_backing_point(
    double bx,
    double by,
    double dw,
    double dh,
    double* out_nx,
    double* out_ny
) const {
    if (!out_nx || !out_ny || dw <= 0.0 || dh <= 0.0) return false;
    MTLViewport vp = compute_video_viewport(
        dw,
        dh,
        src_w_.load(std::memory_order_relaxed),
        src_h_.load(std::memory_order_relaxed),
        keep_aspect_.load(std::memory_order_relaxed)
    );
    if (vp.width <= 0.0 || vp.height <= 0.0) return false;
    double raw_x = (bx - vp.originX) / vp.width;
    double raw_y = (by - vp.originY) / vp.height;
    bool inside = (raw_x >= 0.0 && raw_x <= 1.0 && raw_y >= 0.0 && raw_y <= 1.0);
    *out_nx = std::clamp(raw_x, 0.0, 1.0);
    *out_ny = std::clamp(raw_y, 0.0, 1.0);
    return inside;
}

bool AetherMacMetalView::present_pixel_buffer(CVPixelBufferRef pixel_buf) {
    if (!layer_ || !queue_ || !pipeline_ || !tex_cache_ || !pixel_buf) return false;
    if (CVPixelBufferGetPlaneCount(pixel_buf) < 2) return false;

    size_t src_w = CVPixelBufferGetWidth(pixel_buf);
    size_t src_h = CVPixelBufferGetHeight(pixel_buf);
    size_t uv_w = CVPixelBufferGetWidthOfPlane(pixel_buf, 1);
    size_t uv_h = CVPixelBufferGetHeightOfPlane(pixel_buf, 1);
    if (src_w == 0 || src_h == 0 || uv_w == 0 || uv_h == 0) return false;
    src_w_.store(static_cast<uint32_t>(src_w), std::memory_order_relaxed);
    src_h_.store(static_cast<uint32_t>(src_h), std::memory_order_relaxed);

    CVMetalTextureRef y_ref = nullptr;
    CVMetalTextureRef uv_ref = nullptr;
    if (CVMetalTextureCacheCreateTextureFromImage(
            kCFAllocatorDefault, tex_cache_, pixel_buf, nullptr,
            MTLPixelFormatR8Unorm, src_w, src_h, 0, &y_ref) != kCVReturnSuccess ||
        CVMetalTextureCacheCreateTextureFromImage(
            kCFAllocatorDefault, tex_cache_, pixel_buf, nullptr,
            MTLPixelFormatRG8Unorm, uv_w, uv_h, 1, &uv_ref) != kCVReturnSuccess) {
        if (y_ref) CFRelease(y_ref);
        if (uv_ref) CFRelease(uv_ref);
        return false;
    }

    id<MTLTexture> tex_y = CVMetalTextureGetTexture(y_ref);
    id<MTLTexture> tex_uv = CVMetalTextureGetTexture(uv_ref);

    @autoreleasepool {
        id<CAMetalDrawable> drawable = [layer_ nextDrawable];
        if (!drawable) {
            CFRelease(y_ref);
            CFRelease(uv_ref);
            return false;
        }
        MTLRenderPassDescriptor* rpd = [MTLRenderPassDescriptor renderPassDescriptor];
        rpd.colorAttachments[0].texture = drawable.texture;
        rpd.colorAttachments[0].loadAction = MTLLoadActionClear;
        rpd.colorAttachments[0].storeAction = MTLStoreActionStore;
        rpd.colorAttachments[0].clearColor = MTLClearColorMake(0.043, 0.047, 0.059, 1.0);

        id<MTLCommandBuffer> cmd = [queue_ commandBuffer];
        id<MTLRenderCommandEncoder> enc = [cmd renderCommandEncoderWithDescriptor:rpd];

        // Compute viewport using the exact same helper used by mouse hit-testing.
        double dw = static_cast<double>(drawable.texture.width);
        double dh = static_cast<double>(drawable.texture.height);
        MTLViewport vp = compute_video_viewport(
            dw,
            dh,
            static_cast<uint32_t>(src_w),
            static_cast<uint32_t>(src_h),
            keep_aspect_.load(std::memory_order_relaxed)
        );
        [enc setViewport:vp];

        OSType pf = CVPixelBufferGetPixelFormatType(pixel_buf);
        float is_full = (pf == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange) ? 1.0f : 0.0f;

        [enc setRenderPipelineState:pipeline_];
        [enc setFragmentTexture:tex_y atIndex:0];
        [enc setFragmentTexture:tex_uv atIndex:1];
        [enc setFragmentSamplerState:sampler_ atIndex:0];
        [enc setFragmentBytes:&is_full length:sizeof(float) atIndex:0];
        [enc drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
        [enc endEncoding];

        [cmd presentDrawable:drawable];
        [cmd commit];
    }

    CFRelease(y_ref);
    CFRelease(uv_ref);
    return true;
}
