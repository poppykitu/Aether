#include "aether_mac_native.h"
#import <AudioToolbox/AudioToolbox.h>
#include <algorithm>
#include <cstring>
#include <mutex>
#include <vector>

struct AetherMacAudioRenderCtx {
    AudioQueueRef queue = nullptr;
    AudioQueueBufferRef buffers[3]{};
    uint32_t sample_rate = 48000;
    uint16_t channels = 2;
    uint32_t buffer_frames = 480; // 10ms @ 48kHz
    std::mutex mtx;
    std::vector<int16_t> ring;
    size_t read_pos = 0;
    size_t write_pos = 0;
    size_t count = 0;
    bool closed = false;
};

static void fill_queue_buffer(AetherMacAudioRenderCtx* ctx, AudioQueueBufferRef buf) {
    if (!ctx || !buf) return;
    size_t samples_needed = buf->mAudioDataBytesCapacity / sizeof(int16_t);
    int16_t* dst = reinterpret_cast<int16_t*>(buf->mAudioData);

    std::lock_guard<std::mutex> lock(ctx->mtx);
    size_t cap = ctx->ring.size();
    size_t to_read = std::min(samples_needed, ctx->count);
    for (size_t i = 0; i < to_read; ++i) {
        dst[i] = ctx->ring[ctx->read_pos];
        ctx->read_pos = (ctx->read_pos + 1) % cap;
    }
    ctx->count -= to_read;
    if (to_read < samples_needed) {
        std::memset(dst + to_read, 0, (samples_needed - to_read) * sizeof(int16_t));
    }
    buf->mAudioDataByteSize = static_cast<UInt32>(samples_needed * sizeof(int16_t));
}

static void aq_output_callback(void* user_data, AudioQueueRef queue, AudioQueueBufferRef buf) {
    auto* ctx = reinterpret_cast<AetherMacAudioRenderCtx*>(user_data);
    if (!ctx || ctx->closed) return;
    fill_queue_buffer(ctx, buf);
    AudioQueueEnqueueBuffer(queue, buf, 0, nullptr);
}

extern "C" {

AetherMacAudioRenderCtx* aether_mac_audio_render_create(uint32_t sample_rate, uint16_t channels) {
    if (sample_rate < 8000 || channels == 0) return nullptr;
    auto* ctx = new AetherMacAudioRenderCtx();
    ctx->sample_rate = sample_rate;
    ctx->channels = channels;
    ctx->buffer_frames = std::max<uint32_t>(240, sample_rate / 100); // ~10ms buffer
    // Cap ring buffer at ~120ms so audio never builds multi-second latency.
    size_t max_frames = (sample_rate * 12) / 100;
    ctx->ring.assign(max_frames * channels, 0);

    AudioStreamBasicDescription fmt{};
    fmt.mSampleRate = static_cast<Float64>(sample_rate);
    fmt.mFormatID = kAudioFormatLinearPCM;
    fmt.mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked;
    fmt.mBitsPerChannel = 16;
    fmt.mChannelsPerFrame = channels;
    fmt.mBytesPerFrame = channels * sizeof(int16_t);
    fmt.mFramesPerPacket = 1;
    fmt.mBytesPerPacket = fmt.mBytesPerFrame;

    OSStatus status = AudioQueueNewOutput(
        &fmt,
        aq_output_callback,
        ctx,
        nullptr,
        kCFRunLoopCommonModes,
        0,
        &ctx->queue
    );
    if (status != noErr || !ctx->queue) {
        delete ctx;
        return nullptr;
    }

    UInt32 buf_bytes = ctx->buffer_frames * fmt.mBytesPerFrame;
    for (int i = 0; i < 3; ++i) {
        status = AudioQueueAllocateBuffer(ctx->queue, buf_bytes, &ctx->buffers[i]);
        if (status != noErr || !ctx->buffers[i]) {
            aether_mac_audio_render_destroy(ctx);
            return nullptr;
        }
        fill_queue_buffer(ctx, ctx->buffers[i]);
        AudioQueueEnqueueBuffer(ctx->queue, ctx->buffers[i], 0, nullptr);
    }

    AudioQueueStart(ctx->queue, nullptr);
    return ctx;
}

int32_t aether_mac_audio_render_write_i16(
    AetherMacAudioRenderCtx* ctx,
    const int16_t* pcm,
    uint32_t frames
) {
    if (!ctx || !pcm || frames == 0) return -1;
    size_t samples = static_cast<size_t>(frames) * ctx->channels;

    std::lock_guard<std::mutex> lock(ctx->mtx);
    size_t cap = ctx->ring.size();
    if (cap == 0) return -1;

    // Drop oldest samples on overflow to stay real-time.
    if (samples >= cap) {
        pcm += (samples - cap);
        samples = cap;
        ctx->read_pos = 0;
        ctx->write_pos = 0;
        ctx->count = 0;
    } else if (ctx->count + samples > cap) {
        size_t drop = (ctx->count + samples) - cap;
        ctx->read_pos = (ctx->read_pos + drop) % cap;
        ctx->count -= drop;
    }

    for (size_t i = 0; i < samples; ++i) {
        ctx->ring[ctx->write_pos] = pcm[i];
        ctx->write_pos = (ctx->write_pos + 1) % cap;
    }
    ctx->count += samples;
    return static_cast<int32_t>(frames);
}

void aether_mac_audio_render_destroy(AetherMacAudioRenderCtx* ctx) {
    if (!ctx) return;
    ctx->closed = true;
    if (ctx->queue) {
        AudioQueueStop(ctx->queue, true);
        AudioQueueDispose(ctx->queue, true);
        ctx->queue = nullptr;
    }
    delete ctx;
}

} // extern "C"
