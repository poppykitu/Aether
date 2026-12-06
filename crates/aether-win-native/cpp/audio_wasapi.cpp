#include "aether_native.h"
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>
#include <algorithm>

using Microsoft::WRL::ComPtr;

struct AetherAudioCtx {
    ComPtr<IMMDeviceEnumerator> enumerator;
    ComPtr<IMMDevice> device;
    ComPtr<IAudioClient> audio_client;
    ComPtr<IAudioCaptureClient> capture_client;
    UINT32 sample_rate = 48000;
    UINT32 channels = 2;
    bool is_float = true;
    UINT32 bits_per_sample = 32;
};

struct AetherAudioRenderCtx {
    ComPtr<IMMDeviceEnumerator> enumerator;
    ComPtr<IMMDevice> device;
    ComPtr<IAudioClient> audio_client;
    ComPtr<IAudioRenderClient> render_client;
    UINT32 buffer_frames = 0;
    UINT32 channels = 2;
};

extern "C" {

AetherAudioCtx* aether_audio_loopback_create(void) {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    auto* ctx = new AetherAudioCtx();

    if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                IID_PPV_ARGS(&ctx->enumerator))) ||
        FAILED(ctx->enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &ctx->device)) ||
        FAILED(ctx->device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                     reinterpret_cast<void**>(ctx->audio_client.GetAddressOf())))) {
        delete ctx;
        return nullptr;
    }

    WAVEFORMATEX* pwfx = nullptr;
    if (FAILED(ctx->audio_client->GetMixFormat(&pwfx))) {
        delete ctx;
        return nullptr;
    }
    ctx->sample_rate = pwfx->nSamplesPerSec;
    ctx->channels = pwfx->nChannels;
    ctx->bits_per_sample = pwfx->wBitsPerSample;
    ctx->is_float = (pwfx->wFormatTag == WAVE_FORMAT_IEEE_FLOAT);
    if (pwfx->wFormatTag == WAVE_FORMAT_EXTENSIBLE && pwfx->cbSize >= 22) {
        auto* ext = reinterpret_cast<WAVEFORMATEXTENSIBLE*>(pwfx);
        ctx->is_float = (ext->SubFormat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);
    }

    HRESULT hr = ctx->audio_client->Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        200000, // 20ms buffer
        0,
        pwfx,
        nullptr
    );
    CoTaskMemFree(pwfx);
    if (FAILED(hr) ||
        FAILED(ctx->audio_client->GetService(IID_PPV_ARGS(&ctx->capture_client))) ||
        FAILED(ctx->audio_client->Start())) {
        delete ctx;
        return nullptr;
    }

    std::fprintf(stderr, "[aether-host-audio] WASAPI loopback started (%u Hz, %u ch, float=%d)\n",
                 ctx->sample_rate, ctx->channels, ctx->is_float ? 1 : 0);
    return ctx;
}

uint32_t aether_audio_loopback_sample_rate(AetherAudioCtx* ctx) {
    return ctx ? ctx->sample_rate : 48000;
}

int32_t aether_audio_loopback_read_i16(AetherAudioCtx* ctx, int16_t* out_pcm, uint32_t max_frames) {
    if (!ctx || !ctx->capture_client || !out_pcm) return -1;

    UINT32 packet_len = 0;
    if (FAILED(ctx->capture_client->GetNextPacketSize(&packet_len)) || packet_len == 0) {
        return 0;
    }

    BYTE* data = nullptr;
    UINT32 frames = 0;
    DWORD flags = 0;
    if (FAILED(ctx->capture_client->GetBuffer(&data, &frames, &flags, nullptr, nullptr))) {
        return -2;
    }

    UINT32 copy_frames = std::min(frames, max_frames);
    if (flags & AUDCLNT_BUFFERFLAGS_SILENT) {
        std::memset(out_pcm, 0, copy_frames * 2 * sizeof(int16_t));
    } else if (ctx->is_float && ctx->bits_per_sample == 32) {
        const float* src = reinterpret_cast<const float*>(data);
        for (UINT32 i = 0; i < copy_frames; ++i) {
            float l = src[i * ctx->channels];
            float r = (ctx->channels >= 2) ? src[i * ctx->channels + 1] : l;
            l = std::clamp(l, -1.0f, 1.0f);
            r = std::clamp(r, -1.0f, 1.0f);
            out_pcm[i * 2]     = static_cast<int16_t>(l * 32767.0f);
            out_pcm[i * 2 + 1] = static_cast<int16_t>(r * 32767.0f);
        }
    } else {
        const int16_t* src = reinterpret_cast<const int16_t*>(data);
        for (UINT32 i = 0; i < copy_frames; ++i) {
            out_pcm[i * 2]     = src[i * ctx->channels];
            out_pcm[i * 2 + 1] = (ctx->channels >= 2) ? src[i * ctx->channels + 1] : out_pcm[i * 2];
        }
    }

    ctx->capture_client->ReleaseBuffer(frames);
    return static_cast<int32_t>(copy_frames);
}

void aether_audio_loopback_destroy(AetherAudioCtx* ctx) {
    if (!ctx) return;
    if (ctx->audio_client) ctx->audio_client->Stop();
    delete ctx;
}

AetherAudioRenderCtx* aether_audio_render_create(uint32_t sample_rate, uint16_t channels) {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    auto* ctx = new AetherAudioRenderCtx();
    ctx->channels = channels;

    if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                IID_PPV_ARGS(&ctx->enumerator))) ||
        FAILED(ctx->enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &ctx->device)) ||
        FAILED(ctx->device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                     reinterpret_cast<void**>(ctx->audio_client.GetAddressOf())))) {
        delete ctx;
        return nullptr;
    }

    WAVEFORMATEX wfx{};
    wfx.wFormatTag = WAVE_FORMAT_PCM;
    wfx.nChannels = channels;
    wfx.nSamplesPerSec = sample_rate;
    wfx.wBitsPerSample = 16;
    wfx.nBlockAlign = (channels * 16) / 8;
    wfx.nAvgBytesPerSec = sample_rate * wfx.nBlockAlign;

    HRESULT hr = ctx->audio_client->Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        400000, // 40ms jitter buffer
        0,
        &wfx,
        nullptr
    );
    if (FAILED(hr) ||
        FAILED(ctx->audio_client->GetBufferSize(&ctx->buffer_frames)) ||
        FAILED(ctx->audio_client->GetService(IID_PPV_ARGS(&ctx->render_client))) ||
        FAILED(ctx->audio_client->Start())) {
        std::fprintf(stderr, "[aether-client-audio] WASAPI render init failed: 0x%08lX\n", hr);
        delete ctx;
        return nullptr;
    }

    std::fprintf(stderr, "[aether-client-audio] WASAPI render started (%u Hz, %u ch, buf=%u frames)\n",
                 sample_rate, channels, ctx->buffer_frames);
    return ctx;
}

int32_t aether_audio_render_write_i16(AetherAudioRenderCtx* ctx, const int16_t* pcm, uint32_t frames) {
    if (!ctx || !ctx->render_client || !pcm || frames == 0) return -1;

    UINT32 padding = 0;
    if (FAILED(ctx->audio_client->GetCurrentPadding(&padding))) return -2;
    UINT32 avail = (ctx->buffer_frames > padding) ? (ctx->buffer_frames - padding) : 0;
    UINT32 to_write = std::min(frames, avail);
    if (to_write == 0) return 0;

    BYTE* dst = nullptr;
    if (FAILED(ctx->render_client->GetBuffer(to_write, &dst))) return -3;
    std::memcpy(dst, pcm, to_write * ctx->channels * sizeof(int16_t));
    ctx->render_client->ReleaseBuffer(to_write, 0);
    return static_cast<int32_t>(to_write);
}

void aether_audio_render_destroy(AetherAudioRenderCtx* ctx) {
    if (!ctx) return;
    if (ctx->audio_client) ctx->audio_client->Stop();
    delete ctx;
}

AetherAudioCtx* aether_audio_mic_create(void) {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    auto* ctx = new AetherAudioCtx();

    if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                IID_PPV_ARGS(&ctx->enumerator))) ||
        FAILED(ctx->enumerator->GetDefaultAudioEndpoint(eCapture, eCommunications, &ctx->device)) ||
        FAILED(ctx->device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                     reinterpret_cast<void**>(ctx->audio_client.GetAddressOf())))) {
        delete ctx;
        return nullptr;
    }

    WAVEFORMATEX* pwfx = nullptr;
    if (FAILED(ctx->audio_client->GetMixFormat(&pwfx))) {
        delete ctx;
        return nullptr;
    }
    ctx->sample_rate = pwfx->nSamplesPerSec;
    ctx->channels = pwfx->nChannels;
    ctx->bits_per_sample = pwfx->wBitsPerSample;
    ctx->is_float = (pwfx->wFormatTag == WAVE_FORMAT_IEEE_FLOAT || pwfx->wFormatTag == WAVE_FORMAT_EXTENSIBLE);

    HRESULT hr = ctx->audio_client->Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 100000, 0, pwfx, nullptr);
    CoTaskMemFree(pwfx);
    if (FAILED(hr) ||
        FAILED(ctx->audio_client->GetService(IID_PPV_ARGS(&ctx->capture_client))) ||
        FAILED(ctx->audio_client->Start())) {
        delete ctx;
        return nullptr;
    }
    return ctx;
}

int32_t aether_clipboard_get_text(char* out_utf8, uint32_t cap) {
    if (!out_utf8 || cap == 0) return -1;
    if (!OpenClipboard(nullptr)) return -2;
    HANDLE hData = GetClipboardData(CF_UNICODETEXT);
    int32_t written = 0;
    if (hData) {
        const wchar_t* wstr = static_cast<const wchar_t*>(GlobalLock(hData));
        if (wstr) {
            int bytes = WideCharToMultiByte(CP_UTF8, 0, wstr, -1, out_utf8, static_cast<int>(cap), nullptr, nullptr);
            if (bytes > 1) written = bytes - 1;
            GlobalUnlock(hData);
        }
    }
    CloseClipboard();
    return written;
}

int32_t aether_clipboard_set_text(const char* utf8_text) {
    if (!utf8_text) return -1;
    int wlen = MultiByteToWideChar(CP_UTF8, 0, utf8_text, -1, nullptr, 0);
    if (wlen <= 0) return -2;
    HGLOBAL hMem = GlobalAlloc(GMEM_MOVEABLE, static_cast<SIZE_T>(wlen) * sizeof(wchar_t));
    if (!hMem) return -3;
    wchar_t* dst = static_cast<wchar_t*>(GlobalLock(hMem));
    MultiByteToWideChar(CP_UTF8, 0, utf8_text, -1, dst, wlen);
    GlobalUnlock(hMem);

    if (!OpenClipboard(nullptr)) {
        GlobalFree(hMem);
        return -4;
    }
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, hMem);
    CloseClipboard();
    return 0;
}

}
