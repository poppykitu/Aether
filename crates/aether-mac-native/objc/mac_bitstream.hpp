#pragma once
#include "aether_mac_native.h"
#include <CoreMedia/CoreMedia.h>
#include <cstdint>
#include <vector>

struct AetherMacNalUnit {
    const uint8_t* data;
    size_t len;
};

/// Splits an Annex-B byte stream (3-byte or 4-byte start codes) into raw NAL units.
std::vector<AetherMacNalUnit> aether_mac_split_annexb(const uint8_t* data, size_t len);

/// Tracks H.264/HEVC parameter sets (VPS/SPS/PPS), builds CMVideoFormatDescriptionRef,
/// and repacks Annex-B VCL NAL units into 4-byte big-endian AVCC/HVCC length-prefixed buffers.
class AetherMacBitstreamParser {
public:
    explicit AetherMacBitstreamParser(AetherMacCodec codec);
    ~AetherMacBitstreamParser();

    AetherMacBitstreamParser(const AetherMacBitstreamParser&) = delete;
    AetherMacBitstreamParser& operator=(const AetherMacBitstreamParser&) = delete;

    /// Parses one Annex-B frame. Returns `true` if `out_avcc` contains decodable slice data
    /// and `format_desc()` is valid. Sets `*out_format_changed = true` when SPS/PPS/VPS updated.
    bool parse_frame(
        const uint8_t* data,
        size_t len,
        std::vector<uint8_t>& out_avcc,
        bool* out_format_changed
    );

    CMVideoFormatDescriptionRef format_desc() const { return fmt_desc_; }
    AetherMacCodec codec() const { return codec_; }

private:
    bool rebuild_h264_format();
    bool rebuild_hevc_format();

    AetherMacCodec codec_;
    CMVideoFormatDescriptionRef fmt_desc_ = nullptr;
    std::vector<uint8_t> vps_;
    std::vector<uint8_t> sps_;
    std::vector<uint8_t> pps_;
};
