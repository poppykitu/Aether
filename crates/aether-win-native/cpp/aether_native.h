#pragma once
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint32_t width;
    uint32_t height;
    uint32_t refresh_num;
    uint32_t refresh_den;
    bool hdr;
} AetherDisplaySpec;

/// Codec IDs matching aether-proto VideoCodec (0=AV1, 1=HEVC, 2=H264)
typedef enum {
    AETHER_CODEC_AV1 = 0,
    AETHER_CODEC_HEVC = 1,
    AETHER_CODEC_H264 = 2,
} AetherCodec;

typedef struct AetherCaptureCtx AetherCaptureCtx;
typedef struct AetherEncoderCtx AetherEncoderCtx;
typedef struct AetherRendererCtx AetherRendererCtx;
typedef struct AetherAudioCtx AetherAudioCtx;

// --- Shared Touch/Cursor Visibility State ---
void aether_set_cursor_hidden_by_touch(bool hidden);
bool aether_get_cursor_hidden_by_touch(void);

// --- Virtual Display Driver (IddCx / SudoVDA) ---
int32_t aether_vdd_attach(const AetherDisplaySpec* spec);
int32_t aether_vdd_get_dxgi_output_index(void);
bool aether_vdd_get_desktop_rect(int32_t* left, int32_t* top, int32_t* right, int32_t* bottom);
void aether_vdd_ping(void);
int32_t aether_vdd_detach(uint32_t display_id);
int32_t aether_vdd_set_physical_monitors(bool enabled);
/// Enables or disables a single physical monitor identified by "<adapterLow>_<adapterHigh>_<targetId>".
int32_t aether_display_set_enabled(const char* id_utf8, bool enabled);
/// Appends JSON objects for saved physical monitors not currently listed in `active_ids_csv`.
int32_t aether_display_get_saved_disabled_json(const char* active_ids_csv, char* out_json_utf8, uint32_t out_cap);

// --- DXGI Desktop Duplication Capture (Zero-Copy ID3D11Texture2D) ---
/// Enumerates active DXGI display outputs as UTF-8 JSON array.
int32_t aether_list_displays(char* out_json_utf8, uint32_t out_cap);
AetherCaptureCtx* aether_capture_create(uint32_t output_index);
/// Acquires the next desktop frame into an internal GPU ID3D11Texture2D.
/// Returns 0 on new frame, 1 on timeout (no change), negative on error/access lost.
int32_t aether_capture_acquire_frame(
    AetherCaptureCtx* ctx,
    uint32_t timeout_ms,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
);
void aether_capture_release_frame(AetherCaptureCtx* ctx);
int32_t aether_capture_rebind(AetherCaptureCtx* ctx);
int32_t aether_capture_repeat_last_frame(
    AetherCaptureCtx* ctx,
    void** out_d3d11_device,
    void** out_d3d11_texture,
    uint32_t* out_width,
    uint32_t* out_height
);
bool aether_capture_get_desktop_rect(
    AetherCaptureCtx* ctx,
    int32_t* left,
    int32_t* top,
    int32_t* right,
    int32_t* bottom
);
/// Copies the latest captured cursor shape as RGBA32 if its generation > `*last_gen`.
/// Returns 1 when a new shape was written, 0 if unchanged, negative if buffer too small.
int32_t aether_capture_take_cursor_shape(
    AetherCaptureCtx* ctx,
    uint64_t* in_out_gen,
    uint32_t* out_width,
    uint32_t* out_height,
    uint32_t* out_hotspot_x,
    uint32_t* out_hotspot_y,
    uint8_t* out_rgba,
    uint32_t out_rgba_cap
);
void aether_capture_destroy(AetherCaptureCtx* ctx);

// --- Hardware Video Encoder (D3D11 Zero-Copy -> NVENC/HW MFT) ---
bool aether_encoder_is_supported(AetherCodec codec);
AetherEncoderCtx* aether_encoder_create(
    void* d3d11_device,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    uint32_t bitrate_kbps,
    AetherCodec codec,
    bool ten_bit
);
AetherEncoderCtx* aether_encoder_create_scaled(
    void* d3d11_device,
    uint32_t in_width,
    uint32_t in_height,
    uint32_t out_width,
    uint32_t out_height,
    uint32_t fps,
    uint32_t bitrate_kbps,
    AetherCodec codec,
    bool ten_bit
);
/// Encodes a GPU ID3D11Texture2D into Annex-B / OBU bitstream.
/// Returns encoded byte count (>= 0) or negative error.
int32_t aether_encoder_encode_d3d11(
    AetherEncoderCtx* ctx,
    void* d3d11_texture,
    int64_t pts_100ns,
    bool force_keyframe,
    uint8_t* out_buf,
    uint32_t out_cap
);
/// Dynamically updates encoder target bitrate (kbps) for ABR congestion control.
int32_t aether_encoder_set_bitrate(AetherEncoderCtx* ctx, uint32_t bitrate_kbps);
void aether_encoder_destroy(AetherEncoderCtx* ctx);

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
} AetherClientInputEvent;

// --- Windows Client: Native Window + D3D11VA + DXGI SwapChain ---
bool aether_decoder_is_supported(AetherCodec codec);
void aether_client_screen_size(uint32_t* out_w, uint32_t* out_h);
AetherRendererCtx* aether_renderer_create(const char* title, uint32_t width, uint32_t height, AetherCodec codec);
/// Submits an encoded bitstream frame and presents to the DXGI SwapChain.
int32_t aether_renderer_present_frame(AetherRendererCtx* ctx, const uint8_t* data, uint32_t len);
/// Pumps Win32 window messages; returns false if user closed the window.
bool aether_renderer_pump_events(AetherRendererCtx* ctx);
bool aether_renderer_pop_input(AetherRendererCtx* ctx, AetherClientInputEvent* out_ev);
void aether_renderer_destroy(AetherRendererCtx* ctx);

typedef struct {
    uint32_t buttons;
    uint16_t left_trigger;
    uint16_t right_trigger;
    int16_t thumb_lx;
    int16_t thumb_ly;
    int16_t thumb_rx;
    int16_t thumb_ry;
} AetherGamepadState;

// --- Input Injection (SendInput + ViGEmBus) ---
int32_t aether_input_init(void);
void aether_input_set_display_rect(int32_t left, int32_t top, int32_t right, int32_t bottom);
void aether_input_reset_display_rect(void);
void aether_input_mouse_rel(int32_t dx, int32_t dy);
void aether_input_mouse_abs(uint16_t x_norm, uint16_t y_norm);
void aether_input_touch(uint32_t pointer_id, uint16_t x_norm, uint16_t y_norm, uint8_t phase);
void aether_input_mouse_button(uint8_t button, bool pressed);
void aether_input_mouse_wheel(int16_t delta_x, int16_t delta_y);
void aether_input_key_scancode(uint16_t scancode, bool extended, bool pressed);
void aether_input_shutdown(void);

// --- Client Gamepad Poll & Rumble (XInput) ---
bool aether_client_gamepad_poll(uint8_t player_idx, AetherGamepadState* out_state);
void aether_client_gamepad_rumble(uint8_t player_idx, uint16_t left_motor, uint16_t right_motor);

// --- WASAPI Loopback Audio Capture & Render (48kHz stereo i16 PCM) ---
typedef struct AetherAudioRenderCtx AetherAudioRenderCtx;

AetherAudioCtx* aether_audio_loopback_create(void);
uint32_t aether_audio_loopback_sample_rate(AetherAudioCtx* ctx);
int32_t aether_audio_loopback_read_i16(AetherAudioCtx* ctx, int16_t* out_pcm, uint32_t max_frames);
void aether_audio_loopback_destroy(AetherAudioCtx* ctx);

AetherAudioRenderCtx* aether_audio_render_create(uint32_t sample_rate, uint16_t channels);
AetherAudioRenderCtx* aether_audio_render_create_for_device(
    uint32_t sample_rate,
    uint16_t channels,
    const char* preferred_name_utf8,
    bool virtual_cable_only,
    char* out_selected_name_utf8,
    uint32_t out_name_cap
);
int32_t aether_audio_list_render_devices(char* out_json_utf8, uint32_t out_cap);
int32_t aether_audio_render_write_i16(AetherAudioRenderCtx* ctx, const int16_t* pcm, uint32_t frames);
void aether_audio_render_destroy(AetherAudioRenderCtx* ctx);

// --- WASAPI Microphone Capture (Client -> Host MicFrame) ---
AetherAudioCtx* aether_audio_mic_create(void);

// --- Windows Clipboard UTF-8 Text ---
int32_t aether_clipboard_get_text(char* out_utf8, uint32_t cap);
int32_t aether_clipboard_set_text(const char* utf8_text);

// --- Windows Tablet Mode Registry Override (Backup & Restore) ---
bool aether_tablet_mode_apply(void);
void aether_tablet_mode_restore(void);
void aether_tablet_mode_recover_if_orphaned(void);

#ifdef __cplusplus
}
#endif
