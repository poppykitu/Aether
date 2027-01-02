#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>
#import <CoreVideo/CoreVideo.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, AetherIosCodec) {
    AetherIosCodecHEVC = 1,
    AetherIosCodecH264 = 2,
};

@interface AetherIosHardwareCaps : NSObject
+ (BOOL)supportsHEVC;
+ (BOOL)supports10BitHEVC;
@end

@interface AetherVideoDecoder : NSObject
- (instancetype)initWithCodec:(AetherIosCodec)codec;
- (void)resetCodec:(AetherIosCodec)codec;
- (void)invalidate;
/// Decodes one Annex-B frame; invokes `onFrame` synchronously on the caller's thread when ready.
- (int32_t)decodeAnnexB:(const uint8_t *)data
                 length:(NSUInteger)length
                onFrame:(void (^)(CVPixelBufferRef pixelBuffer))onFrame;
@end

@interface AetherMetalVideoView : UIView
@property (nonatomic, assign) BOOL keepAspect;
@property (nonatomic, readonly) NSUInteger videoWidth;
@property (nonatomic, readonly) NSUInteger videoHeight;
- (BOOL)presentPixelBuffer:(CVPixelBufferRef)pixelBuffer;
- (void)clearFrame;
- (BOOL)mapViewPoint:(CGPoint)point toNormX:(float *)outX normY:(float *)outY;
@end

#ifdef __cplusplus
extern "C" {
#endif
/// Thread-safe Metal presenter callable from the decode queue without MainActor hopping.
bool aether_ios_metal_present_pb(AetherMetalVideoView *view, CVPixelBufferRef pixelBuffer);
#ifdef __cplusplus
}
#endif

@interface AetherOpusAudioEngine : NSObject
@property (nonatomic, assign) BOOL muted;
- (instancetype)initWithSampleRate:(uint32_t)sampleRate channels:(uint16_t)channels;
- (BOOL)start;
- (void)stop;
- (BOOL)enqueueOpusPacket:(const uint8_t *)data length:(NSUInteger)length sampleRate:(uint32_t)sampleRate;
@end

NS_ASSUME_NONNULL_END
