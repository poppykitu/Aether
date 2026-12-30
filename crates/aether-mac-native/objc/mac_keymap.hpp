#pragma once
#include <stdint.h>

struct AetherPs2Key {
    uint16_t scancode;
    bool extended;
};

/// Maps a macOS Carbon virtual keycode (`kVK_*`) to a Windows PS/2 Set-1 scancode.
/// Returns `{0, false}` if the key has no mapped scancode.
AetherPs2Key aether_mac_keycode_to_ps2(uint16_t keycode);
