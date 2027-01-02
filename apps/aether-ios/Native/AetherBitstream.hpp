#pragma once

#include <CoreMedia/CoreMedia.h>
#include <cstddef>
#include <cstdint>
#include <vector>

struct AetherIosNalUnit {
    const uint8_t* data;
    size_t len;
};

class AetherIosBitstreamParser {
public:
    explicit AetherIosBitstreamParser(int codec_id);
    ~AetherIosBitstreamParser();

    bool parse_frame(
        const uint8_t* data,
        size_t len,
        std::vector<uint8_t>& out_avcc,
        bool* out_format_changed
    );

    CMVideoFormatDescriptionRef format_desc() const { return fmt_desc_; }
    int codec_id() const { return codec_id_; }

private:
    bool rebuild_h264_format();
    bool rebuild_hevc_format();

    int codec_id_;
    std::vector<uint8_t> vps_;
    std::vector<uint8_t> sps_;
    std::vector<uint8_t> pps_;
    CMVideoFormatDescriptionRef fmt_desc_ = nullptr;
};
