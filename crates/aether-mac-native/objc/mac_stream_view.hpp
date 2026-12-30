#pragma once
#include "mac_renderer_ctx.hpp"

@interface AetherMacWindowDelegate : NSObject <NSWindowDelegate>
@property (nonatomic, assign) AetherMacRendererCtx* ctx;
@end

@interface AetherMacStreamView : NSView
@property (nonatomic, assign) AetherMacRendererCtx* ctx;
@end
