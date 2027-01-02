#import "AetherIosMedia.h"
#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <mutex>
#include <vector>

struct OpusPacketFeed {
    const uint8_t* data;
    uint32_t len;
    AudioStreamPacketDescription desc;
    bool consumed;
};

static uint32_t opus_packet_frames_48k(const uint8_t* pkt, size_t len) {
    if (!pkt || len == 0) return 240;
    uint8_t toc = pkt[0];
    uint8_t cfg = (toc >> 3) & 0x1F;
    uint32_t frame_samples = 960;
    if (cfg < 12) {
        static const uint32_t silk[4] = {480, 960, 1920, 2880};
        frame_samples = silk[cfg & 3];
    } else if (cfg < 16) {
        frame_samples = (cfg & 1) ? 960 : 480;
    } else {
        static const uint32_t celt[4] = {120, 240, 480, 960};
        frame_samples = celt[cfg & 3];
    }
    uint8_t code = toc & 3;
    uint32_t count = 1;
    if (code == 1 || code == 2) {
        count = 2;
    } else if (code == 3 && len >= 2) {
        count = std::max<uint32_t>(1, pkt[1] & 0x3F);
    }
    return frame_samples * count;
}

static OSStatus opus_converter_input_cb(
    AudioConverterRef /*converter*/,
    UInt32* ioNumberDataPackets,
    AudioBufferList* ioData,
    AudioStreamPacketDescription** outDataPacketDescription,
    void* inUserData
) {
    auto* feed = reinterpret_cast<OpusPacketFeed*>(inUserData);
    if (!feed || feed->consumed || !feed->data || feed->len == 0) {
        *ioNumberDataPackets = 0;
        return noErr;
    }
    feed->consumed = true;
    *ioNumberDataPackets = 1;
    ioData->mNumberBuffers = 1;
    ioData->mBuffers[0].mNumberChannels = 2;
    ioData->mBuffers[0].mData = const_cast<uint8_t*>(feed->data);
    ioData->mBuffers[0].mDataByteSize = feed->len;
    if (outDataPacketDescription) {
        feed->desc.mStartOffset = 0;
        feed->desc.mVariableFramesInPacket = 0;
        feed->desc.mDataByteSize = feed->len;
        *outDataPacketDescription = &feed->desc;
    }
    return noErr;
}

struct AetherIosAudioState {
    AudioQueueRef queue = nullptr;
    AudioQueueBufferRef buffers[3]{};
    AudioConverterRef converter = nullptr;
    uint32_t sample_rate = 48000;
    uint16_t channels = 2;
    uint32_t conv_frames_per_pkt = 0;
    std::mutex mtx;
    std::vector<int16_t> ring;
    std::vector<int16_t> decode_pcm;
    size_t read_pos = 0;
    size_t write_pos = 0;
    size_t count = 0;
    std::atomic<bool> closed{false};
    std::atomic<bool> muted{false};
};

static void fill_ios_aq_buffer(AetherIosAudioState* st, AudioQueueBufferRef buf) {
    size_t samples_needed = buf->mAudioDataBytesCapacity / sizeof(int16_t);
    int16_t* dst = reinterpret_cast<int16_t*>(buf->mAudioData);
    std::lock_guard<std::mutex> lock(st->mtx);
    size_t cap = st->ring.size();
    size_t to_read = (cap > 0) ? std::min(samples_needed, st->count) : 0;
    for (size_t i = 0; i < to_read; ++i) {
        dst[i] = st->ring[st->read_pos];
        st->read_pos = (st->read_pos + 1) % cap;
    }
    st->count -= to_read;
    if (st->muted.load(std::memory_order_relaxed)) {
        std::memset(dst, 0, samples_needed * sizeof(int16_t));
    } else if (to_read < samples_needed) {
        std::memset(dst + to_read, 0, (samples_needed - to_read) * sizeof(int16_t));
    }
    buf->mAudioDataByteSize = static_cast<UInt32>(samples_needed * sizeof(int16_t));
}

static void ios_aq_callback(void* user_data, AudioQueueRef queue, AudioQueueBufferRef buf) {
    auto* st = reinterpret_cast<AetherIosAudioState*>(user_data);
    if (!st || st->closed.load(std::memory_order_relaxed)) return;
    fill_ios_aq_buffer(st, buf);
    AudioQueueEnqueueBuffer(queue, buf, 0, nullptr);
}

@interface AetherOpusAudioEngine () {
    AetherIosAudioState _st;
    BOOL _running;
}
@end

@implementation AetherOpusAudioEngine

- (instancetype)initWithSampleRate:(uint32_t)sampleRate channels:(uint16_t)channels {
    self = [super init];
    if (self) {
        _st.sample_rate = std::max<uint32_t>(8000, sampleRate);
        _st.channels = std::max<uint16_t>(1, channels);
        _st.decode_pcm.resize(5760 * _st.channels, 0);
    }
    return self;
}

- (void)dealloc {
    [self stop];
}

- (BOOL)muted {
    return _st.muted.load(std::memory_order_relaxed) ? YES : NO;
}

- (void)setMuted:(BOOL)muted {
    _st.muted.store(muted ? true : false, std::memory_order_relaxed);
}

- (BOOL)ensureConverterForFrames:(uint32_t)framesPerPacket {
    if (_st.converter && _st.conv_frames_per_pkt == framesPerPacket) return YES;
    if (_st.converter) {
        AudioConverterDispose(_st.converter);
        _st.converter = nullptr;
    }
    AudioStreamBasicDescription inDesc{};
    inDesc.mSampleRate = static_cast<Float64>(_st.sample_rate);
    inDesc.mFormatID = kAudioFormatOpus;
    inDesc.mChannelsPerFrame = _st.channels;
    inDesc.mFramesPerPacket = framesPerPacket;

    AudioStreamBasicDescription outDesc{};
    outDesc.mSampleRate = static_cast<Float64>(_st.sample_rate);
    outDesc.mFormatID = kAudioFormatLinearPCM;
    outDesc.mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked;
    outDesc.mBitsPerChannel = 16;
    outDesc.mChannelsPerFrame = _st.channels;
    outDesc.mBytesPerFrame = _st.channels * sizeof(int16_t);
    outDesc.mFramesPerPacket = 1;
    outDesc.mBytesPerPacket = outDesc.mBytesPerFrame;

    OSStatus err = AudioConverterNew(&inDesc, &outDesc, &_st.converter);
    if (err != noErr || !_st.converter) {
        _st.converter = nullptr;
        return NO;
    }
    _st.conv_frames_per_pkt = framesPerPacket;
    return YES;
}

- (BOOL)start {
    if (_running) return YES;
    _st.closed.store(false);

    AVAudioSession* session = [AVAudioSession sharedInstance];
    NSError* err = nil;
    [session setCategory:AVAudioSessionCategoryPlayback
             withOptions:AVAudioSessionCategoryOptionMixWithOthers
                   error:&err];
    [session setPreferredSampleRate:_st.sample_rate error:&err];
    [session setPreferredIOBufferDuration:0.005 error:&err];
    [session setActive:YES error:&err];

    size_t maxFrames = (_st.sample_rate * 12) / 100; // 120ms bounded jitter ring
    {
        std::lock_guard<std::mutex> lock(_st.mtx);
        _st.ring.assign(maxFrames * _st.channels, 0);
        _st.read_pos = _st.write_pos = _st.count = 0;
    }

    AudioStreamBasicDescription fmt{};
    fmt.mSampleRate = static_cast<Float64>(_st.sample_rate);
    fmt.mFormatID = kAudioFormatLinearPCM;
    fmt.mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked;
    fmt.mBitsPerChannel = 16;
    fmt.mChannelsPerFrame = _st.channels;
    fmt.mBytesPerFrame = _st.channels * sizeof(int16_t);
    fmt.mFramesPerPacket = 1;
    fmt.mBytesPerPacket = fmt.mBytesPerFrame;

    OSStatus st = AudioQueueNewOutput(
        &fmt, ios_aq_callback, &_st, nullptr, kCFRunLoopCommonModes, 0, &_st.queue
    );
    if (st != noErr || !_st.queue) return NO;

    uint32_t bufFrames = std::max<uint32_t>(240, _st.sample_rate / 100);
    UInt32 bufBytes = bufFrames * fmt.mBytesPerFrame;
    for (int i = 0; i < 3; ++i) {
        if (AudioQueueAllocateBuffer(_st.queue, bufBytes, &_st.buffers[i]) != noErr) {
            [self stop];
            return NO;
        }
        fill_ios_aq_buffer(&_st, _st.buffers[i]);
        AudioQueueEnqueueBuffer(_st.queue, _st.buffers[i], 0, nullptr);
    }
    AudioQueueStart(_st.queue, nullptr);
    _running = YES;
    return YES;
}

- (void)stop {
    _st.closed.store(true);
    _running = NO;
    if (_st.queue) {
        AudioQueueStop(_st.queue, true);
        AudioQueueDispose(_st.queue, true);
        _st.queue = nullptr;
    }
    if (_st.converter) {
        AudioConverterDispose(_st.converter);
        _st.converter = nullptr;
    }
    _st.conv_frames_per_pkt = 0;
}

- (BOOL)enqueueOpusPacket:(const uint8_t *)data length:(NSUInteger)length sampleRate:(uint32_t)sampleRate {
    (void)sampleRate;
    if (!_running || !data || length == 0) return NO;
    uint32_t framesPerPkt = opus_packet_frames_48k(data, length);
    if (![self ensureConverterForFrames:framesPerPkt]) return NO;

    OpusPacketFeed feed{data, static_cast<uint32_t>(length), {}, false};
    UInt32 outFrames = static_cast<UInt32>(_st.decode_pcm.size() / _st.channels);
    AudioBufferList outList{};
    outList.mNumberBuffers = 1;
    outList.mBuffers[0].mNumberChannels = _st.channels;
    outList.mBuffers[0].mData = _st.decode_pcm.data();
    outList.mBuffers[0].mDataByteSize = outFrames * _st.channels * sizeof(int16_t);

    OSStatus st = AudioConverterFillComplexBuffer(
        _st.converter, opus_converter_input_cb, &feed, &outFrames, &outList, nullptr
    );
    if ((st != noErr && st != 1) || outFrames == 0) return NO;

    size_t samples = static_cast<size_t>(outFrames) * _st.channels;
    const int16_t* pcm = _st.decode_pcm.data();
    std::lock_guard<std::mutex> lock(_st.mtx);
    size_t cap = _st.ring.size();
    if (cap == 0) return NO;
    if (samples >= cap) {
        pcm += (samples - cap);
        samples = cap;
        _st.read_pos = _st.write_pos = _st.count = 0;
    } else if (_st.count + samples > cap) {
        size_t drop = (_st.count + samples) - cap;
        _st.read_pos = (_st.read_pos + drop) % cap;
        _st.count -= drop;
    }
    for (size_t i = 0; i < samples; ++i) {
        _st.ring[_st.write_pos] = pcm[i];
        _st.write_pos = (_st.write_pos + 1) % cap;
    }
    _st.count += samples;
    return YES;
}

@end
