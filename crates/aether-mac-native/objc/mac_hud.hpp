#pragma once
#include "aether_mac_native.h"
#import <AppKit/AppKit.h>

/// Translucent macOS HUD pill overlay placed top-left over the Metal viewport.
@interface AetherMacHudOverlay : NSVisualEffectView
- (instancetype)initWithParentView:(NSView*)parent;
- (void)applyHudData:(const AetherMacHudData*)data;
@end
