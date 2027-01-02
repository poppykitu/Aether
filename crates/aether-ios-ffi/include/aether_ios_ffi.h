#ifndef AETHER_IOS_FFI_H
#define AETHER_IOS_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void (*AetherIosLogFn)(void* user_data, const char* message);
typedef void (*AetherIosLanEndpointFn)(void* user_data, const char* lan_addr);
typedef void (*AetherIosNegotiatedFn)(
    void* user_data,
    int32_t codec_id,
    int32_t width,
    int32_t height,
    const char* displays_json
);
typedef void (*AetherIosVideoFrameFn)(void* user_data, const uint8_t* data, size_t len);
typedef void (*AetherIosAudioFrameFn)(
    void* user_data,
    const uint8_t* opus_data,
    size_t len,
    int32_t sample_rate
);
typedef void (*AetherIosRumbleFn)(void* user_data, int32_t left_motor, int32_t right_motor);
typedef void (*AetherIosMetricsFn)(
    void* user_data,
    float rtt_ms,
    float video_ms,
    float jitter_ms,
    float loss_pct,
    int32_t bitrate_kbps
);
typedef void (*AetherIosStageFn)(void* user_data, int32_t stage);

typedef struct AetherIosCallbacks {
    void* user_data;
    AetherIosLogFn on_log;
    AetherIosLanEndpointFn on_lan_endpoint;
    AetherIosNegotiatedFn on_negotiated;
    AetherIosVideoFrameFn on_video_frame;
    AetherIosAudioFrameFn on_audio_frame;
    AetherIosRumbleFn on_rumble;
    AetherIosMetricsFn on_metrics;
    AetherIosStageFn on_stage;
} AetherIosCallbacks;

void aether_ios_free_string(char* ptr);

char* aether_ios_build_caps_json(
    bool has_hw_hevc,
    bool has_hw_h264,
    bool supports_10bit,
    bool supports_hdr,
    int32_t max_width,
    int32_t max_height,
    int32_t max_fps,
    bool use_vdd,
    int32_t max_bitrate_kbps,
    int32_t encode_scale_pct,
    int32_t display_index
);

char* aether_ios_discover_devices(const char* signal_ws_url, const char* auth_token);

char* aether_ios_claim_pair_qr(
    const char* signal_ws_url,
    const char* pair_token,
    const char* device_id,
    const char* device_name
);

char* aether_ios_approve_login_qr(
    const char* signal_ws_url,
    const char* auth_token,
    const char* login_token
);

bool aether_ios_start_session(
    const char* direct_host_ip,
    const char* signal_ws_url,
    const char* stun_addr_str,
    const char* auth_token,
    const char* target_device_id,
    const char* invite_code,
    const char* caps_json,
    const AetherIosCallbacks* callbacks
);

void aether_ios_stop_session(void);
void aether_ios_request_idr(void);
void aether_ios_switch_display(int32_t target_display);

void aether_ios_send_mouse_rel(int32_t dx, int32_t dy);
void aether_ios_send_mouse_abs(float x_norm, float y_norm);
void aether_ios_send_mouse_btn(int32_t button, bool pressed);
void aether_ios_send_mouse_wheel(int32_t delta_x, int32_t delta_y);
void aether_ios_send_touch(int32_t pointer_id, float x_norm, float y_norm, int32_t phase);
void aether_ios_send_key_scancode(uint16_t scancode, bool extended, bool pressed);
void aether_ios_send_gamepad(
    int32_t buttons,
    int32_t lt,
    int32_t rt,
    int32_t lx,
    int32_t ly,
    int32_t rx,
    int32_t ry
);
void aether_ios_send_mic_pcm(
    const uint8_t* pcm_bytes,
    size_t len,
    int32_t sample_rate,
    int32_t channels
);

#ifdef __cplusplus
}
#endif

#endif // AETHER_IOS_FFI_H
