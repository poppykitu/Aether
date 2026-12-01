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

// --- Virtual Display Driver (IddCx / SudoVDA) ---
int32_t aether_vdd_attach(const AetherDisplaySpec* spec);
int32_t aether_vdd_detach(uint32_t display_id);
int32_t aether_vdd_set_physical_monitors(bool enabled);

// --- DXGI Desktop Duplication Capture (Zero-Copy ID3D11Texture2D) ---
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
void aether_encoder_destroy(AetherEncoderCtx* ctx);

typedef struct {
    uint8_t kind;     // 1=MouseAbs, 2=MouseRel, 3=MouseBtn, 4=MouseWheel, 5=KeyScancode
    uint8_t button;
    bool pressed;
    bool extended;
    uint16_t scancode;
    int32_t x;
    int32_t y;
} AetherClientInputEvent;

// --- Windows Client: Native Window + D3D11VA + DXGI SwapChain ---
bool aether_decoder_is_supported(AetherCodec codec);
AetherRendererCtx* aether_renderer_create(const char* title, uint32_t width, uint32_t height, AetherCodec codec);
/// Submits an encoded bitstream frame and presents to the DXGI SwapChain.
int32_t aether_renderer_present_frame(AetherRendererCtx* ctx, const uint8_t* data, uint32_t len);
/// Pumps Win32 window messages; returns false if user closed the window.
bool aether_renderer_pump_events(AetherRendererCtx* ctx);
bool aether_renderer_pop_input(AetherRendererCtx* ctx, AetherClientInputEvent* out_ev);
void aether_renderer_destroy(AetherRendererCtx* ctx);

// --- Input Injection (SendInput + ViGEmBus) ---
int32_t aether_input_init(void);
void aether_input_mouse_rel(int32_t dx, int32_t dy);
void aether_input_mouse_abs(uint16_t x_norm, uint16_t y_norm);
void aether_input_mouse_button(uint8_t button, bool pressed);
void aether_input_mouse_wheel(int16_t delta_x, int16_t delta_y);
void aether_input_key_scancode(uint16_t scancode, bool extended, bool pressed);
void aether_input_shutdown(void);

// --- WASAPI Loopback Audio Capture & Render (48kHz stereo i16 PCM) ---
typedef struct AetherAudioRenderCtx AetherAudioRenderCtx;

AetherAudioCtx* aether_audio_loopback_create(void);
uint32_t aether_audio_loopback_sample_rate(AetherAudioCtx* ctx);
int32_t aether_audio_loopback_read_i16(AetherAudioCtx* ctx, int16_t* out_pcm, uint32_t max_frames);
void aether_audio_loopback_destroy(AetherAudioCtx* ctx);

AetherAudioRenderCtx* aether_audio_render_create(uint32_t sample_rate, uint16_t channels);
int32_t aether_audio_render_write_i16(AetherAudioRenderCtx* ctx, const int16_t* pcm, uint32_t frames);
void aether_audio_render_destroy(AetherAudioRenderCtx* ctx);

#ifdef __cplusplus
}
#endif
