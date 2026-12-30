#include "mac_hud.hpp"
#include <cstdio>

@interface AetherMacHudOverlay ()
@property (nonatomic, strong) NSTextField* label;
@end

@implementation AetherMacHudOverlay

- (instancetype)initWithParentView:(NSView*)parent {
    self = [super initWithFrame:NSMakeRect(14, parent.bounds.size.height - 42, 260, 28)];
    if (!self) return nil;

    self.material = NSVisualEffectMaterialHUDWindow;
    self.blendingMode = NSVisualEffectBlendingModeWithinWindow;
    self.state = NSVisualEffectStateActive;
    self.wantsLayer = YES;
    self.layer.cornerRadius = 9.0;
    self.layer.masksToBounds = YES;
    self.layer.borderWidth = 1.0;
    self.layer.borderColor = [[NSColor colorWithWhite:1.0 alpha:0.14] CGColor];
    self.translatesAutoresizingMaskIntoConstraints = NO;
    self.hidden = YES;

    NSTextField* tf = [NSTextField labelWithString:@"Aether"];
    tf.font = [NSFont monospacedSystemFontOfSize:11.5 weight:NSFontWeightMedium];
    tf.textColor = [NSColor colorWithWhite:0.95 alpha:0.95];
    tf.backgroundColor = [NSColor clearColor];
    tf.bordered = NO;
    tf.editable = NO;
    tf.selectable = NO;
    tf.translatesAutoresizingMaskIntoConstraints = NO;
    self.label = tf;

    [self addSubview:tf];
    [parent addSubview:self];

    [NSLayoutConstraint activateConstraints:@[
        [self.leadingAnchor constraintEqualToAnchor:parent.leadingAnchor constant:14],
        [self.topAnchor constraintEqualToAnchor:parent.topAnchor constant:14],
        [tf.leadingAnchor constraintEqualToAnchor:self.leadingAnchor constant:11],
        [tf.trailingAnchor constraintEqualToAnchor:self.trailingAnchor constant:-11],
        [tf.topAnchor constraintEqualToAnchor:self.topAnchor constant:5],
        [tf.bottomAnchor constraintEqualToAnchor:self.bottomAnchor constant:-5],
    ]];
    return self;
}

- (NSView*)hitTest:(NSPoint)point {
    (void)point;
    // Always let mouse clicks pass through the HUD pill to the streamed Windows desktop.
    return nil;
}

- (void)applyHudData:(const AetherMacHudData*)data {
    if (!data || !data->visible) {
        self.hidden = YES;
        return;
    }
    NSMutableArray<NSString*>* parts = [NSMutableArray array];
    if (data->show_fps) {
        [parts addObject:[NSString stringWithFormat:@"%.0f FPS", data->fps]];
    }
    if (!data->collapsed && data->show_codec && data->codec_label[0] != '\0') {
        [parts addObject:[NSString stringWithUTF8String:data->codec_label]];
    }
    if (!data->collapsed && data->show_bitrate) {
        [parts addObject:[NSString stringWithFormat:@"%.1f Mbps", data->bitrate_kbps / 1000.0]];
    }
    if (data->show_rtt && data->rtt_ms >= 0.0f) {
        [parts addObject:[NSString stringWithFormat:@"%.0f ms", data->rtt_ms]];
    }
    if (!data->collapsed && data->show_jitter && data->jitter_ms >= 0.0f) {
        [parts addObject:[NSString stringWithFormat:@"J:%.1f", data->jitter_ms]];
    }
    if (!data->collapsed && data->show_loss) {
        [parts addObject:[NSString stringWithFormat:@"%.1f%% loss", data->loss_pct]];
    }
    if (parts.count == 0) {
        [parts addObject:[NSString stringWithFormat:@"%.0f FPS", data->fps]];
    }
    self.label.stringValue = [parts componentsJoinedByString:@"  ·  "];
    self.hidden = NO;
}

@end
