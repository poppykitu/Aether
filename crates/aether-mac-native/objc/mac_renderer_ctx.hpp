#pragma once
#include "aether_mac_native.h"
#include "mac_hud.hpp"
#include "mac_menu.hpp"
#include "mac_metal_view.hpp"
#include "mac_vt_decoder.hpp"
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <QuartzCore/CAMetalLayer.h>
#include <atomic>
#include <deque>
#include <mutex>

/// Shared mutable state for the native macOS stream window, renderer, input, menu, and HUD.
struct AetherMacRendererCtx {
    NSWindow* window = nil;
    NSView* view = nil;
    CAMetalLayer* metal_layer = nil;
    AetherMacMenuController* menu_ctrl = nil;
    AetherMacHudOverlay* hud_overlay = nil;
    AetherMacMetalView metal_renderer;
    AetherMacVtDecoder decoder;

    std::mutex input_mtx;
    std::deque<AetherMacInputEvent> input_queue;
    std::mutex menu_mtx;
    std::deque<AetherMacMenuAction> menu_queue;

    std::atomic<bool> closed{false};
    std::atomic<bool> mouse_locked{false};
    std::atomic<float> mouse_sens{1.0f};
    NSEventModifierFlags prev_mods = 0;
    uint32_t width = 1280;
    uint32_t height = 720;

    explicit AetherMacRendererCtx(AetherMacCodec codec) : decoder(codec) {}

    void push_input(const AetherMacInputEvent& ev) {
        std::lock_guard<std::mutex> lock(input_mtx);
        if (input_queue.size() < 512) {
            input_queue.push_back(ev);
        }
    }

    void push_menu_action(uint32_t action_id, int32_t value) {
        std::lock_guard<std::mutex> lock(menu_mtx);
        if (menu_queue.size() < 64) {
            menu_queue.push_back(AetherMacMenuAction{action_id, value});
        }
    }

    void set_mouse_lock(bool lock) {
        bool expected = !lock;
        if (!mouse_locked.compare_exchange_strong(expected, lock)) return;
        if (lock) {
            CGAssociateMouseAndMouseCursorPosition(false);
            CGDisplayHideCursor(CGMainDisplayID());
            if (window) [window setTitle:@"Aether Stream [Mouse Locked | F8: Unlock | F11: Fullscreen]"];
        } else {
            CGAssociateMouseAndMouseCursorPosition(true);
            CGDisplayShowCursor(CGMainDisplayID());
            if (window) [window setTitle:@"Aether Stream [F8: Mouse Lock | F11: Fullscreen | Ctrl+Opt+Shift+Q: Exit]"];
        }
    }
};
