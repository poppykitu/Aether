#import "AetherIosMedia.h"
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#include <algorithm>
#include <atomic>

static NSString* const kIosNv12ShaderSource = @R"(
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

    float r = y + 1.5748 * v;
    float g = y - 0.187324 * u - 0.468124 * v;
    float b = y + 1.8556 * u;
    return float4(clamp(float3(r, g, b), 0.0, 1.0), 1.0);
}
)";

static MTLViewport compute_ios_viewport(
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

@interface AetherMetalVideoView () {
    id<MTLDevice> _device;
    id<MTLCommandQueue> _queue;
    id<MTLRenderPipelineState> _pipeline;
    id<MTLSamplerState> _sampler;
    __weak CAMetalLayer* _metalLayer;
    CVMetalTextureCacheRef _texCache;
    std::atomic<uint32_t> _srcW;
    std::atomic<uint32_t> _srcH;
    std::atomic<bool> _keepAspect;
}
@end

@implementation AetherMetalVideoView

+ (Class)layerClass {
    return [CAMetalLayer class];
}

- (instancetype)initWithFrame:(CGRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.backgroundColor = [UIColor colorWithRed:0.02 green:0.024 blue:0.031 alpha:1.0];
        self.opaque = YES;
        self.multipleTouchEnabled = YES;
        _srcW.store(0);
        _srcH.store(0);
        _keepAspect.store(true);
        [self setupMetal];
    }
    return self;
}

- (void)dealloc {
    if (_texCache) {
        CFRelease(_texCache);
        _texCache = nullptr;
    }
}

- (BOOL)keepAspect {
    return _keepAspect.load(std::memory_order_relaxed) ? YES : NO;
}

- (void)setKeepAspect:(BOOL)keepAspect {
    _keepAspect.store(keepAspect ? true : false, std::memory_order_relaxed);
}

- (NSUInteger)videoWidth {
    return _srcW.load(std::memory_order_relaxed);
}

- (NSUInteger)videoHeight {
    return _srcH.load(std::memory_order_relaxed);
}

- (void)setupMetal {
    _device = MTLCreateSystemDefaultDevice();
    if (!_device) return;
    _queue = [_device newCommandQueue];
    CVMetalTextureCacheCreate(kCFAllocatorDefault, nullptr, _device, nullptr, &_texCache);

    CAMetalLayer* metalLayer = (CAMetalLayer*)self.layer;
    _metalLayer = metalLayer;
    metalLayer.device = _device;
    metalLayer.pixelFormat = MTLPixelFormatBGRA8Unorm;
    metalLayer.framebufferOnly = YES;
    metalLayer.presentsWithTransaction = NO;

    NSError* err = nil;
    id<MTLLibrary> lib = [_device newLibraryWithSource:kIosNv12ShaderSource options:nil error:&err];
    if (!lib) return;

    MTLRenderPipelineDescriptor* desc = [[MTLRenderPipelineDescriptor alloc] init];
    desc.vertexFunction = [lib newFunctionWithName:@"vs_fullscreen"];
    desc.fragmentFunction = [lib newFunctionWithName:@"fs_nv12"];
    desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
    _pipeline = [_device newRenderPipelineStateWithDescriptor:desc error:&err];

    MTLSamplerDescriptor* sdesc = [[MTLSamplerDescriptor alloc] init];
    sdesc.minFilter = MTLSamplerMinMagFilterLinear;
    sdesc.magFilter = MTLSamplerMinMagFilterLinear;
    sdesc.sAddressMode = MTLSamplerAddressModeClampToEdge;
    sdesc.tAddressMode = MTLSamplerAddressModeClampToEdge;
    _sampler = [_device newSamplerStateWithDescriptor:sdesc];
}

- (void)layoutSubviews {
    [super layoutSubviews];
    CGFloat scale = self.window.screen.nativeScale > 0 ? self.window.screen.nativeScale : UIScreen.mainScreen.nativeScale;
    self.contentScaleFactor = scale;
    CAMetalLayer* metalLayer = (CAMetalLayer*)self.layer;
    CGSize sz = self.bounds.size;
    if (sz.width > 0 && sz.height > 0) {
        metalLayer.drawableSize = CGSizeMake(round(sz.width * scale), round(sz.height * scale));
    }
}

- (void)clearFrame {
    CAMetalLayer* metalLayer = (CAMetalLayer*)self.layer;
    if (!_queue || !metalLayer) return;
    @autoreleasepool {
        id<CAMetalDrawable> drawable = [metalLayer nextDrawable];
        if (!drawable) return;
        MTLRenderPassDescriptor* rpd = [MTLRenderPassDescriptor renderPassDescriptor];
        rpd.colorAttachments[0].texture = drawable.texture;
        rpd.colorAttachments[0].loadAction = MTLLoadActionClear;
        rpd.colorAttachments[0].storeAction = MTLStoreActionStore;
        rpd.colorAttachments[0].clearColor = MTLClearColorMake(0.02, 0.024, 0.031, 1.0);
        id<MTLCommandBuffer> cmd = [_queue commandBuffer];
        id<MTLRenderCommandEncoder> enc = [cmd renderCommandEncoderWithDescriptor:rpd];
        [enc endEncoding];
        [cmd presentDrawable:drawable];
        [cmd commit];
    }
}

- (BOOL)presentPixelBuffer:(CVPixelBufferRef)pixelBuffer {
    CAMetalLayer* metalLayer = _metalLayer;
    if (!_queue || !_pipeline || !_texCache || !metalLayer || !pixelBuffer) return NO;
    if (CVPixelBufferGetPlaneCount(pixelBuffer) < 2) return NO;

    size_t srcW = CVPixelBufferGetWidth(pixelBuffer);
    size_t srcH = CVPixelBufferGetHeight(pixelBuffer);
    size_t uvW = CVPixelBufferGetWidthOfPlane(pixelBuffer, 1);
    size_t uvH = CVPixelBufferGetHeightOfPlane(pixelBuffer, 1);
    if (srcW == 0 || srcH == 0 || uvW == 0 || uvH == 0) return NO;
    _srcW.store(static_cast<uint32_t>(srcW), std::memory_order_relaxed);
    _srcH.store(static_cast<uint32_t>(srcH), std::memory_order_relaxed);

    CVMetalTextureRef yRef = nullptr;
    CVMetalTextureRef uvRef = nullptr;
    if (CVMetalTextureCacheCreateTextureFromImage(
            kCFAllocatorDefault, _texCache, pixelBuffer, nullptr,
            MTLPixelFormatR8Unorm, srcW, srcH, 0, &yRef) != kCVReturnSuccess ||
        CVMetalTextureCacheCreateTextureFromImage(
            kCFAllocatorDefault, _texCache, pixelBuffer, nullptr,
            MTLPixelFormatRG8Unorm, uvW, uvH, 1, &uvRef) != kCVReturnSuccess) {
        if (yRef) CFRelease(yRef);
        if (uvRef) CFRelease(uvRef);
        return NO;
    }

    id<MTLTexture> texY = CVMetalTextureGetTexture(yRef);
    id<MTLTexture> texUV = CVMetalTextureGetTexture(uvRef);

    @autoreleasepool {
        id<CAMetalDrawable> drawable = [metalLayer nextDrawable];
        if (!drawable) {
            CFRelease(yRef);
            CFRelease(uvRef);
            return NO;
        }
        MTLRenderPassDescriptor* rpd = [MTLRenderPassDescriptor renderPassDescriptor];
        rpd.colorAttachments[0].texture = drawable.texture;
        rpd.colorAttachments[0].loadAction = MTLLoadActionClear;
        rpd.colorAttachments[0].storeAction = MTLStoreActionStore;
        rpd.colorAttachments[0].clearColor = MTLClearColorMake(0.02, 0.024, 0.031, 1.0);

        id<MTLCommandBuffer> cmd = [_queue commandBuffer];
        id<MTLRenderCommandEncoder> enc = [cmd renderCommandEncoderWithDescriptor:rpd];

        double dw = static_cast<double>(drawable.texture.width);
        double dh = static_cast<double>(drawable.texture.height);
        MTLViewport vp = compute_ios_viewport(
            dw, dh, static_cast<uint32_t>(srcW), static_cast<uint32_t>(srcH),
            _keepAspect.load(std::memory_order_relaxed)
        );
        [enc setViewport:vp];

        OSType pf = CVPixelBufferGetPixelFormatType(pixelBuffer);
        float isFull = (pf == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange) ? 1.0f : 0.0f;

        [enc setRenderPipelineState:_pipeline];
        [enc setFragmentTexture:texY atIndex:0];
        [enc setFragmentTexture:texUV atIndex:1];
        [enc setFragmentSamplerState:_sampler atIndex:0];
        [enc setFragmentBytes:&isFull length:sizeof(float) atIndex:0];
        [enc drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
        [enc endEncoding];

        [cmd presentDrawable:drawable];
        [cmd commit];
    }

    CFRelease(yRef);
    CFRelease(uvRef);
    return YES;
}

- (BOOL)mapViewPoint:(CGPoint)point toNormX:(float *)outX normY:(float *)outY {
    if (!outX || !outY) return NO;
    CGSize sz = self.bounds.size;
    if (sz.width <= 0 || sz.height <= 0) return NO;
    MTLViewport vp = compute_ios_viewport(
        static_cast<double>(sz.width),
        static_cast<double>(sz.height),
        _srcW.load(std::memory_order_relaxed),
        _srcH.load(std::memory_order_relaxed),
        _keepAspect.load(std::memory_order_relaxed)
    );
    if (vp.width <= 0.0 || vp.height <= 0.0) return NO;
    double rx = (static_cast<double>(point.x) - vp.originX) / vp.width;
    double ry = (static_cast<double>(point.y) - vp.originY) / vp.height;
    BOOL inside = (rx >= 0.0 && rx <= 1.0 && ry >= 0.0 && ry <= 1.0);
    *outX = static_cast<float>(std::clamp(rx, 0.0, 1.0));
    *outY = static_cast<float>(std::clamp(ry, 0.0, 1.0));
    return inside;
}

@end

extern "C" bool aether_ios_metal_present_pb(AetherMetalVideoView *view, CVPixelBufferRef pixelBuffer) {
    if (!view || !pixelBuffer) return false;
    return [view presentPixelBuffer:pixelBuffer] ? true : false;
}
