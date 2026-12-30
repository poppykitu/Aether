#include "mac_stream_view.hpp"
#include "mac_keymap.hpp"
#include <algorithm>
#include <cmath>

@implementation AetherMacWindowDelegate
- (void)windowWillClose:(NSNotification*)notification {
    (void)notification;
    if (self.ctx) {
        self.ctx->set_mouse_lock(false);
        self.ctx->closed.store(true);
    }
}
- (void)windowDidResignKey:(NSNotification*)notification {
    (void)notification;
    if (self.ctx) {
        bool was_locked = self.ctx->mouse_locked.load();
        self.ctx->set_mouse_lock(false);
        if (was_locked) {
            self.ctx->push_menu_action(AETHER_ACT_TOGGLE_MOUSE_LOCK, 2); // explicit unlock
        }
    }
}
- (void)windowDidResize:(NSNotification*)notification {
    (void)notification;
    if (!self.ctx || !self.ctx->view) return;
    NSRect backing = [self.ctx->view convertRectToBacking:self.ctx->view.bounds];
    self.ctx->width = std::max<uint32_t>(1, static_cast<uint32_t>(backing.size.width));
    self.ctx->height = std::max<uint32_t>(1, static_cast<uint32_t>(backing.size.height));
    self.ctx->metal_renderer.set_drawable_size(self.ctx->width, self.ctx->height);
}
@end

@implementation AetherMacStreamView
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)wantsUpdateLayer { return YES; }
- (CALayer*)makeBackingLayer { return [CAMetalLayer layer]; }

- (void)pushAbsMouse:(NSEvent*)event {
    if (!self.ctx || self.ctx->mouse_locked.load()) return;
    NSPoint pt = [self convertPoint:[event locationInWindow] fromView:nil];
    NSRect bounds = self.bounds;
    if (bounds.size.width <= 0 || bounds.size.height <= 0) return;
    double nx = std::clamp(pt.x / bounds.size.width, 0.0, 1.0);
    // AppKit Y=0 is bottom; Windows Y=0 is top.
    double ny = std::clamp(1.0 - (pt.y / bounds.size.height), 0.0, 1.0);
    AetherMacInputEvent ev{};
    ev.kind = 1;
    ev.x = static_cast<int32_t>(nx * 65535.0);
    ev.y = static_cast<int32_t>(ny * 65535.0);
    self.ctx->push_input(ev);
}

- (void)pushRelMouse:(NSEvent*)event {
    if (!self.ctx || !self.ctx->mouse_locked.load()) return;
    float sens = self.ctx->mouse_sens.load();
    int32_t dx = static_cast<int32_t>(std::lround(event.deltaX * sens));
    int32_t dy = static_cast<int32_t>(std::lround(event.deltaY * sens));
    if (dx == 0 && dy == 0) return;
    AetherMacInputEvent ev{};
    ev.kind = 2;
    ev.x = dx;
    ev.y = dy;
    self.ctx->push_input(ev);
}

- (void)pushButton:(uint8_t)btn pressed:(BOOL)pressed {
    if (!self.ctx) return;
    AetherMacInputEvent ev{};
    ev.kind = 3;
    ev.button = btn;
    ev.pressed = pressed;
    self.ctx->push_input(ev);
}

- (void)mouseMoved:(NSEvent*)e {
    if (self.ctx && self.ctx->mouse_locked.load()) [self pushRelMouse:e];
    else [self pushAbsMouse:e];
}
- (void)mouseDragged:(NSEvent*)e { [self mouseMoved:e]; }
- (void)rightMouseDragged:(NSEvent*)e { [self mouseMoved:e]; }
- (void)otherMouseDragged:(NSEvent*)e { [self mouseMoved:e]; }

- (void)mouseDown:(NSEvent*)e { [self pushAbsMouse:e]; [self pushButton:0 pressed:YES]; }
- (void)mouseUp:(NSEvent*)e   { [self pushAbsMouse:e]; [self pushButton:0 pressed:NO]; }
- (void)rightMouseDown:(NSEvent*)e { [self pushAbsMouse:e]; [self pushButton:1 pressed:YES]; }
- (void)rightMouseUp:(NSEvent*)e   { [self pushAbsMouse:e]; [self pushButton:1 pressed:NO]; }
- (void)otherMouseDown:(NSEvent*)e { [self pushAbsMouse:e]; [self pushButton:2 pressed:YES]; }
- (void)otherMouseUp:(NSEvent*)e   { [self pushAbsMouse:e]; [self pushButton:2 pressed:NO]; }

- (void)scrollWheel:(NSEvent*)e {
    if (!self.ctx) return;
    double dy = e.hasPreciseScrollingDeltas ? e.scrollingDeltaY * 4.0 : e.deltaY * 120.0;
    int32_t wheel_y = static_cast<int32_t>(dy);
    if (wheel_y == 0) return;
    AetherMacInputEvent ev{};
    ev.kind = 4;
    ev.y = wheel_y;
    self.ctx->push_input(ev);
}

- (void)handleKey:(NSEvent*)e pressed:(BOOL)pressed {
    if (!self.ctx) return;
    if (pressed && !e.isARepeat) {
        if (e.keyCode == 100) { // F8
            bool next = !self.ctx->mouse_locked.load();
            self.ctx->set_mouse_lock(next);
            self.ctx->push_menu_action(AETHER_ACT_TOGGLE_MOUSE_LOCK, next ? 1 : 2);
            return;
        }
        if (e.keyCode == 103) { // F11
            [self.ctx->window toggleFullScreen:nil];
            return;
        }
        NSEventModifierFlags flags = e.modifierFlags;
        if (e.keyCode == 12 &&
            (flags & NSEventModifierFlagControl) &&
            (flags & NSEventModifierFlagOption) &&
            (flags & NSEventModifierFlagShift)) {
            self.ctx->set_mouse_lock(false);
            [self.ctx->window close];
            return;
        }
    }
    AetherPs2Key key = aether_mac_keycode_to_ps2(e.keyCode);
    if (key.scancode == 0) return;
    AetherMacInputEvent ev{};
    ev.kind = 5;
    ev.scancode = key.scancode;
    ev.extended = key.extended;
    ev.pressed = pressed;
    self.ctx->push_input(ev);
}

- (void)keyDown:(NSEvent*)e { [self handleKey:e pressed:YES]; }
- (void)keyUp:(NSEvent*)e   { [self handleKey:e pressed:NO]; }

- (void)flagsChanged:(NSEvent*)e {
    if (!self.ctx) return;
    NSEventModifierFlags curr = e.modifierFlags;
    NSEventModifierFlags changed = curr ^ self.ctx->prev_mods;
    self.ctx->prev_mods = curr;
    AetherPs2Key key = aether_mac_keycode_to_ps2(e.keyCode);
    if (key.scancode == 0) return;

    NSEventModifierFlags mask = 0;
    if (e.keyCode == 56 || e.keyCode == 60) mask = NSEventModifierFlagShift;
    else if (e.keyCode == 59 || e.keyCode == 62) mask = NSEventModifierFlagControl;
    else if (e.keyCode == 58 || e.keyCode == 61) mask = NSEventModifierFlagOption;
    else if (e.keyCode == 55 || e.keyCode == 54) mask = NSEventModifierFlagCommand;
    else if (e.keyCode == 57) mask = NSEventModifierFlagCapsLock;
    if (mask == 0 || (changed & mask) == 0) return;

    AetherMacInputEvent ev{};
    ev.kind = 5;
    ev.scancode = key.scancode;
    ev.extended = key.extended;
    ev.pressed = (curr & mask) != 0;
    self.ctx->push_input(ev);
}
@end
