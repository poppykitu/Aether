#pragma once
#include "aether_mac_native.h"
#import <AppKit/AppKit.h>

// Menu action IDs (matching Rust MenuAction)
enum : uint32_t {
    AETHER_ACT_RECONNECT = 1,
    AETHER_ACT_REQUEST_IDR = 2,
    AETHER_ACT_TOGGLE_MUTE = 3,
    AETHER_ACT_DISCONNECT = 4,

    AETHER_ACT_SET_FPS = 10,
    AETHER_ACT_SET_CODEC = 11,
    AETHER_ACT_SET_BITRATE = 12,
    AETHER_ACT_SET_RESOLUTION = 13,
    AETHER_ACT_SET_SCALE = 14,
    AETHER_ACT_TOGGLE_VDD = 15,
    AETHER_ACT_SELECT_DISPLAY = 16, // -1=VDD, >=0=Host DXGI output_index

    AETHER_ACT_TOGGLE_HUD = 20,
    AETHER_ACT_TOGGLE_HUD_COLLAPSE = 21,
    AETHER_ACT_TOGGLE_HUD_METRIC = 22, // 0=fps,1=codec,2=bitrate,3=rtt,4=jitter,5=loss
    AETHER_ACT_TOGGLE_FULLSCREEN = 23,
    AETHER_ACT_TOGGLE_KEEP_ASPECT = 24,

    AETHER_ACT_TOGGLE_MOUSE_LOCK = 30,
    AETHER_ACT_SET_MOUSE_SENS = 31,
    AETHER_ACT_SEND_KEY_COMBO = 32,    // 1=CAD,2=AltTab,3=WinD,4=WinL,5=WinShiftS,6=PrtSc
    AETHER_ACT_SYNC_CLIPBOARD = 33,

    AETHER_ACT_RESIZE_PRESET = 40,     // 1=1280x720, 2=1920x1080, 3=fit
    AETHER_ACT_COPY_LOG = 41,
};

using AetherMacMenuCallback = void (*)(void* user_data, uint32_t action_id, int32_t value);

/// Installs and updates the native macOS Menu Bar for the Aether stream window.
@interface AetherMacMenuController : NSObject
- (instancetype)initWithCallback:(AetherMacMenuCallback)cb userData:(void*)userData;
- (void)installMainMenu;
- (void)applyState:(const AetherMacMenuState*)state;
- (void)setDisplays:(const AetherMacDisplayInfo*)items count:(uint32_t)count;
@end
