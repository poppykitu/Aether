#include "aether_mac_native.h"
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#include <algorithm>
#include <cstring>

extern "C" {

void aether_mac_client_screen_size(uint32_t* out_w, uint32_t* out_h) {
    uint32_t w = 1920;
    uint32_t h = 1080;
    CGDirectDisplayID main_id = CGMainDisplayID();
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(main_id);
    if (mode) {
        size_t pw = CGDisplayModeGetPixelWidth(mode);
        size_t ph = CGDisplayModeGetPixelHeight(mode);
        if (pw > 0 && ph > 0) {
            w = static_cast<uint32_t>(pw);
            h = static_cast<uint32_t>(ph);
        }
        CGDisplayModeRelease(mode);
    } else {
        size_t pw = CGDisplayPixelsWide(main_id);
        size_t ph = CGDisplayPixelsHigh(main_id);
        if (pw > 0 && ph > 0) {
            w = static_cast<uint32_t>(pw);
            h = static_cast<uint32_t>(ph);
        }
    }
    if (out_w) *out_w = w;
    if (out_h) *out_h = h;
}

int32_t aether_mac_clipboard_get_text(char* out_utf8, uint32_t cap) {
    if (!out_utf8 || cap == 0) return -1;
    @autoreleasepool {
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        NSString* str = [pb stringForType:NSPasteboardTypeString];
        if (!str) return 0;
        const char* utf8 = [str UTF8String];
        if (!utf8) return 0;
        size_t len = std::strlen(utf8);
        size_t to_copy = std::min(len, static_cast<size_t>(cap));
        std::memcpy(out_utf8, utf8, to_copy);
        return static_cast<int32_t>(to_copy);
    }
}

int32_t aether_mac_clipboard_set_text(const char* utf8_text) {
    if (!utf8_text) return -1;
    @autoreleasepool {
        NSString* str = [NSString stringWithUTF8String:utf8_text];
        if (!str) return -1;
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        BOOL ok = [pb setString:str forType:NSPasteboardTypeString];
        return ok ? 0 : -1;
    }
}

void aether_mac_gamepad_rumble(uint8_t player_idx, uint16_t left_motor, uint16_t right_motor) {
    (void)player_idx;
    (void)left_motor;
    (void)right_motor;
}

} // extern "C"
