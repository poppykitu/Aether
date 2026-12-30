#include "aether_mac_native.h"
#include "mac_renderer_ctx.hpp"
#include "mac_stream_view.hpp"
#include <algorithm>

static void on_vt_frame(void* user_data, CVPixelBufferRef pixel_buf) {
    auto* ctx = reinterpret_cast<AetherMacRendererCtx*>(user_data);
    if (ctx && pixel_buf) {
        ctx->metal_renderer.present_pixel_buffer(pixel_buf);
    }
}

static void on_menu_action(void* user_data, uint32_t action_id, int32_t value) {
    auto* ctx = reinterpret_cast<AetherMacRendererCtx*>(user_data);
    if (ctx) {
        ctx->push_menu_action(action_id, value);
    }
}

extern "C" {

AetherMacRendererCtx* aether_mac_renderer_create(
    const char* title,
    uint32_t width,
    uint32_t height,
    AetherMacCodec codec
) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp finishLaunching];

        auto* ctx = new AetherMacRendererCtx(codec);
        ctx->width = std::max<uint32_t>(320, width);
        ctx->height = std::max<uint32_t>(240, height);

        AetherMacMenuController* menuCtrl = [[AetherMacMenuController alloc]
            initWithCallback:on_menu_action
                    userData:ctx];
        [menuCtrl installMainMenu];
        ctx->menu_ctrl = menuCtrl;

        NSRect frame = NSMakeRect(0, 0, ctx->width, ctx->height);
        NSWindowStyleMask style = NSWindowStyleMaskTitled |
                                  NSWindowStyleMaskClosable |
                                  NSWindowStyleMaskMiniaturizable |
                                  NSWindowStyleMaskResizable;
        NSWindow* win = [[NSWindow alloc] initWithContentRect:frame
                                                    styleMask:style
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        NSString* ns_title = title
            ? [NSString stringWithUTF8String:title]
            : @"Aether Stream";
        [win setTitle:ns_title];
        [win setAcceptsMouseMovedEvents:YES];
        [win setCollectionBehavior:NSWindowCollectionBehaviorFullScreenPrimary];
        [win setBackgroundColor:[NSColor colorWithRed:0.043 green:0.047 blue:0.059 alpha:1.0]];
        [win center];

        AetherMacWindowDelegate* delegate = [[AetherMacWindowDelegate alloc] init];
        delegate.ctx = ctx;
        [win setDelegate:delegate];

        AetherMacStreamView* view = [[AetherMacStreamView alloc] initWithFrame:frame];
        view.ctx = ctx;
        [view setWantsLayer:YES];
        [win setContentView:view];
        [win makeFirstResponder:view];

        CAMetalLayer* layer = static_cast<CAMetalLayer*>(view.layer);
        if (!ctx->metal_renderer.attach_layer(layer)) {
            delete ctx;
            return nullptr;
        }
        layer.contentsScale = win.backingScaleFactor;
        NSRect backing = [view convertRectToBacking:view.bounds];
        ctx->metal_renderer.set_drawable_size(
            std::max<uint32_t>(1, static_cast<uint32_t>(backing.size.width)),
            std::max<uint32_t>(1, static_cast<uint32_t>(backing.size.height))
        );

        AetherMacHudOverlay* hud = [[AetherMacHudOverlay alloc] initWithParentView:view];
        ctx->hud_overlay = hud;
        ctx->window = win;
        ctx->view = view;
        ctx->metal_layer = layer;

        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        return ctx;
    }
}

int32_t aether_mac_renderer_present_frame(
    AetherMacRendererCtx* ctx,
    const uint8_t* data,
    uint32_t len
) {
    if (!ctx || !data || len == 0 || ctx->closed.load()) return -1;
    return ctx->decoder.decode_annexb(data, len, on_vt_frame, ctx);
}

bool aether_mac_renderer_pump_events(AetherMacRendererCtx* ctx) {
    if (!ctx) return false;
    @autoreleasepool {
        NSEvent* event = nil;
        while ((event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                           untilDate:[NSDate distantPast]
                                              inMode:NSDefaultRunLoopMode
                                             dequeue:YES]) != nil) {
            [NSApp sendEvent:event];
        }
        [NSApp updateWindows];
    }
    return !ctx->closed.load();
}

bool aether_mac_renderer_pop_input(
    AetherMacRendererCtx* ctx,
    AetherMacInputEvent* out_ev
) {
    if (!ctx || !out_ev) return false;
    std::lock_guard<std::mutex> lock(ctx->input_mtx);
    if (ctx->input_queue.empty()) return false;
    *out_ev = ctx->input_queue.front();
    ctx->input_queue.pop_front();
    return true;
}

bool aether_mac_renderer_pop_menu_action(
    AetherMacRendererCtx* ctx,
    AetherMacMenuAction* out_action
) {
    if (!ctx || !out_action) return false;
    std::lock_guard<std::mutex> lock(ctx->menu_mtx);
    if (ctx->menu_queue.empty()) return false;
    *out_action = ctx->menu_queue.front();
    ctx->menu_queue.pop_front();
    return true;
}

void aether_mac_renderer_set_menu_state(
    AetherMacRendererCtx* ctx,
    const AetherMacMenuState* state
) {
    if (!ctx || !ctx->menu_ctrl || !state) return;
    @autoreleasepool {
        [ctx->menu_ctrl applyState:state];
    }
}

void aether_mac_renderer_set_displays(
    AetherMacRendererCtx* ctx,
    const AetherMacDisplayInfo* items,
    uint32_t count
) {
    if (!ctx || !ctx->menu_ctrl) return;
    @autoreleasepool {
        [ctx->menu_ctrl setDisplays:items count:count];
    }
}

void aether_mac_renderer_update_hud(
    AetherMacRendererCtx* ctx,
    const AetherMacHudData* data
) {
    if (!ctx || !ctx->hud_overlay || !data) return;
    @autoreleasepool {
        [ctx->hud_overlay applyHudData:data];
    }
}

void aether_mac_renderer_set_mouse_sensitivity(AetherMacRendererCtx* ctx, float sens) {
    if (!ctx) return;
    ctx->mouse_sens.store(std::clamp(sens, 0.4f, 3.0f));
}

void aether_mac_renderer_set_mouse_lock(AetherMacRendererCtx* ctx, bool locked) {
    if (!ctx) return;
    @autoreleasepool {
        ctx->set_mouse_lock(locked);
    }
}

void aether_mac_renderer_set_keep_aspect(AetherMacRendererCtx* ctx, bool keep) {
    if (!ctx) return;
    ctx->metal_renderer.set_keep_aspect(keep);
}

void aether_mac_renderer_resize_window(AetherMacRendererCtx* ctx, uint32_t width, uint32_t height) {
    if (!ctx || !ctx->window || width < 320 || height < 240) return;
    @autoreleasepool {
        if ((ctx->window.styleMask & NSWindowStyleMaskFullScreen) != 0) {
            [ctx->window toggleFullScreen:nil];
        }
        [ctx->window setContentSize:NSMakeSize(width, height)];
        [ctx->window center];
    }
}

void aether_mac_renderer_toggle_fullscreen(AetherMacRendererCtx* ctx) {
    if (!ctx || !ctx->window) return;
    @autoreleasepool {
        [ctx->window toggleFullScreen:nil];
    }
}

void aether_mac_renderer_set_title(AetherMacRendererCtx* ctx, const char* title) {
    if (!ctx || !ctx->window || !title) return;
    @autoreleasepool {
        NSString* ns_title = [NSString stringWithUTF8String:title];
        if (ns_title) [ctx->window setTitle:ns_title];
    }
}

void aether_mac_renderer_set_codec(AetherMacRendererCtx* ctx, AetherMacCodec codec) {
    if (!ctx) return;
    ctx->decoder.reset_codec(codec);
}

void aether_mac_renderer_destroy(AetherMacRendererCtx* ctx) {
    if (!ctx) return;
    @autoreleasepool {
        ctx->set_mouse_lock(false);
        if (ctx->window) {
            [ctx->window setDelegate:nil];
            [ctx->window orderOut:nil];
            ctx->window = nil;
        }
        ctx->hud_overlay = nil;
        ctx->menu_ctrl = nil;
        ctx->view = nil;
        ctx->metal_layer = nil;
    }
    delete ctx;
}

} // extern "C"
