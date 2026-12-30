#pragma once
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Codec IDs matching aether-proto VideoCodec (0=AV1, 1=HEVC, 2=H264)
typedef enum {
    AETHER_MAC_CODEC_AV1 = 0,
    AETHER_MAC_CODEC_HEVC = 1,
    AETHER_MAC_CODEC_H264 = 2,
} AetherMacCodec;

typedef struct AetherMacRendererCtx AetherMacRendererCtx;
typedef struct AetherMacAudioRenderCtx AetherMacAudioRenderCtx;

typedef struct {
    uint8_t kind;     // 1=MouseAbs, 2=MouseRel, 3=MouseBtn, 4=MouseWheel, 5=KeyScancode, 6=Gamepad
    uint8_t button;
    bool pressed;
    bool extended;
    uint16_t scancode;
    int32_t x;
    int32_t y;
    uint32_t gp_buttons;
    uint16_t gp_lt;
    uint16_t gp_rt;
    int16_t gp_lx;
    int16_t gp_ly;
    int16_t gp_rx;
    int16_t gp_ry;
} AetherMacInputEvent;

/// Action emitted by the native macOS Menu Bar (`NSApp.mainMenu`).
typedef struct {
    uint32_t action_id;
    int32_t value;
} AetherMacMenuAction;

/// Physical monitor reported by the Windows Host during handshake.
typedef struct {
    uint32_t output_index;
    uint32_t width;
    uint32_t height;
    bool is_primary;
    char name[64];
} AetherMacDisplayInfo;

/// State mirrored to native macOS menu checkmarks.
typedef struct {
    uint32_t fps;             // 60 / 90 / 120
    uint8_t codec_pref;       // 0=auto, 1=hevc, 2=h264
    uint32_t bitrate_kbps;    // 0=auto, else kbps
    uint8_t resolution;       // 0=native, 1=1440p, 2=1080p, 3=720p
    uint32_t encode_scale_pct;// 0=auto, else 100/75/50
    bool use_vdd;
    int32_t selected_display; // -1=VDD, >=0=Host DXGI output_index
    bool audio_muted;
    bool mouse_locked;
    uint32_t mouse_sens_pct;  // 60..250 (100 = 1.0x)
    bool show_hud;
    bool hud_collapsed;
    bool hud_show_fps;
    bool hud_show_codec;
    bool hud_show_bitrate;
    bool hud_show_rtt;
    bool hud_show_jitter;
    bool hud_show_loss;
    bool keep_aspect;
} AetherMacMenuState;

/// Live performance metrics drawn in the translucent macOS HUD overlay.
typedef struct {
    bool visible;
    bool collapsed;
    bool show_fps;
    bool show_codec;
    bool show_bitrate;
    bool show_rtt;
    bool show_jitter;
    bool show_loss;
    float fps;
    uint32_t bitrate_kbps;
    float rtt_ms;
    float jitter_ms;
    float loss_pct;
    char codec_label[16];
} AetherMacHudData;

bool aether_mac_decoder_is_supported(AetherMacCodec codec);
void aether_mac_client_screen_size(uint32_t* out_w, uint32_t* out_h);

AetherMacRendererCtx* aether_mac_renderer_create(
    const char* title,
    uint32_t width,
    uint32_t height,
    AetherMacCodec codec
);
int32_t aether_mac_renderer_present_frame(
    AetherMacRendererCtx* ctx,
    const uint8_t* data,
    uint32_t len
);
bool aether_mac_renderer_pump_events(AetherMacRendererCtx* ctx);
bool aether_mac_renderer_pop_input(
    AetherMacRendererCtx* ctx,
    AetherMacInputEvent* out_ev
);
bool aether_mac_renderer_pop_menu_action(
    AetherMacRendererCtx* ctx,
    AetherMacMenuAction* out_action
);
void aether_mac_renderer_set_menu_state(
    AetherMacRendererCtx* ctx,
    const AetherMacMenuState* state
);
void aether_mac_renderer_set_displays(
    AetherMacRendererCtx* ctx,
    const AetherMacDisplayInfo* items,
    uint32_t count
);
void aether_mac_renderer_update_hud(
    AetherMacRendererCtx* ctx,
    const AetherMacHudData* data
);
void aether_mac_renderer_set_mouse_sensitivity(AetherMacRendererCtx* ctx, float sens);
void aether_mac_renderer_set_mouse_lock(AetherMacRendererCtx* ctx, bool locked);
void aether_mac_renderer_set_keep_aspect(AetherMacRendererCtx* ctx, bool keep);
void aether_mac_renderer_resize_window(AetherMacRendererCtx* ctx, uint32_t width, uint32_t height);
void aether_mac_renderer_toggle_fullscreen(AetherMacRendererCtx* ctx);
void aether_mac_renderer_set_title(AetherMacRendererCtx* ctx, const char* title);
void aether_mac_renderer_set_codec(AetherMacRendererCtx* ctx, AetherMacCodec codec);
void aether_mac_renderer_destroy(AetherMacRendererCtx* ctx);

AetherMacAudioRenderCtx* aether_mac_audio_render_create(
    uint32_t sample_rate,
    uint16_t channels
);
int32_t aether_mac_audio_render_write_i16(
    AetherMacAudioRenderCtx* ctx,
    const int16_t* pcm,
    uint32_t frames
);
void aether_mac_audio_render_destroy(AetherMacAudioRenderCtx* ctx);

int32_t aether_mac_clipboard_get_text(char* out_utf8, uint32_t cap);
int32_t aether_mac_clipboard_set_text(const char* utf8_text);
void aether_mac_gamepad_rumble(uint8_t player_idx, uint16_t left_motor, uint16_t right_motor);

#ifdef __cplusplus
}
#endif
