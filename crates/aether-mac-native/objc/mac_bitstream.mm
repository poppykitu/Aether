#include "mac_bitstream.hpp"
#include <cstring>

static size_t find_start_code(const uint8_t* data, size_t len, size_t pos, size_t* out_sc_len) {
    for (size_t i = pos; i + 3 <= len; ++i) {
        if (data[i] == 0 && data[i + 1] == 0) {
            if (data[i + 2] == 1) {
                *out_sc_len = 3;
                return i;
            }
            if (i + 4 <= len && data[i + 2] == 0 && data[i + 3] == 1) {
                *out_sc_len = 4;
                return i;
            }
        }
    }
    *out_sc_len = 0;
    return len;
}

std::vector<AetherMacNalUnit> aether_mac_split_annexb(const uint8_t* data, size_t len) {
    std::vector<AetherMacNalUnit> nals;
    if (!data || len < 4) return nals;

    size_t sc_len = 0;
    size_t pos = find_start_code(data, len, 0, &sc_len);
    while (pos < len && sc_len > 0) {
        size_t nal_start = pos + sc_len;
        size_t next_sc_len = 0;
        size_t next_pos = find_start_code(data, len, nal_start, &next_sc_len);
        size_t nal_end = next_pos;
        while (nal_end > nal_start && data[nal_end - 1] == 0) {
            --nal_end;
        }
        if (nal_end > nal_start) {
            nals.push_back({data + nal_start, nal_end - nal_start});
        }
        pos = next_pos;
        sc_len = next_sc_len;
    }
    return nals;
}

static void append_length_prefixed(std::vector<uint8_t>& out, const uint8_t* data, size_t len) {
    uint32_t be_len = static_cast<uint32_t>(len);
    out.push_back(static_cast<uint8_t>((be_len >> 24) & 0xFF));
    out.push_back(static_cast<uint8_t>((be_len >> 16) & 0xFF));
    out.push_back(static_cast<uint8_t>((be_len >> 8) & 0xFF));
    out.push_back(static_cast<uint8_t>(be_len & 0xFF));
    out.insert(out.end(), data, data + len);
}

static bool assign_if_changed(std::vector<uint8_t>& dst, const uint8_t* src, size_t len) {
    if (dst.size() == len && (len == 0 || std::memcmp(dst.data(), src, len) == 0)) {
        return false;
    }
    dst.assign(src, src + len);
    return true;
}

AetherMacBitstreamParser::AetherMacBitstreamParser(AetherMacCodec codec) : codec_(codec) {}

AetherMacBitstreamParser::~AetherMacBitstreamParser() {
    if (fmt_desc_) {
        CFRelease(fmt_desc_);
        fmt_desc_ = nullptr;
    }
}

bool AetherMacBitstreamParser::rebuild_h264_format() {
    if (sps_.empty() || pps_.empty()) return false;
    const uint8_t* sets[2] = {sps_.data(), pps_.data()};
    size_t sizes[2] = {sps_.size(), pps_.size()};
    CMVideoFormatDescriptionRef new_desc = nullptr;
    OSStatus status = CMVideoFormatDescriptionCreateFromH264ParameterSets(
        kCFAllocatorDefault,
        2,
        sets,
        sizes,
        4,
        &new_desc
    );
    if (status != noErr || !new_desc) return false;
    if (fmt_desc_) CFRelease(fmt_desc_);
    fmt_desc_ = new_desc;
    return true;
}

bool AetherMacBitstreamParser::rebuild_hevc_format() {
    if (vps_.empty() || sps_.empty() || pps_.empty()) return false;
    const uint8_t* sets[3] = {vps_.data(), sps_.data(), pps_.data()};
    size_t sizes[3] = {vps_.size(), sps_.size(), pps_.size()};
    CMVideoFormatDescriptionRef new_desc = nullptr;
    OSStatus status = CMVideoFormatDescriptionCreateFromHEVCParameterSets(
        kCFAllocatorDefault,
        3,
        sets,
        sizes,
        4,
        nullptr,
        &new_desc
    );
    if (status != noErr || !new_desc) return false;
    if (fmt_desc_) CFRelease(fmt_desc_);
    fmt_desc_ = new_desc;
    return true;
}

bool AetherMacBitstreamParser::parse_frame(
    const uint8_t* data,
    size_t len,
    std::vector<uint8_t>& out_avcc,
    bool* out_format_changed
) {
    out_avcc.clear();
    if (out_format_changed) *out_format_changed = false;
    if (!data || len == 0) return false;

    auto nals = aether_mac_split_annexb(data, len);
    if (nals.empty()) return false;

    bool ps_changed = false;
    for (const auto& nal : nals) {
        if (nal.len == 0) continue;
        if (codec_ == AETHER_MAC_CODEC_H264) {
            uint8_t nal_type = nal.data[0] & 0x1F;
            if (nal_type == 7) {
                ps_changed |= assign_if_changed(sps_, nal.data, nal.len);
            } else if (nal_type == 8) {
                ps_changed |= assign_if_changed(pps_, nal.data, nal.len);
            } else if (nal_type == 9 || nal_type == 12) {
                continue; // skip AUD / filler
            } else {
                append_length_prefixed(out_avcc, nal.data, nal.len);
            }
        } else if (codec_ == AETHER_MAC_CODEC_HEVC) {
            uint8_t nal_type = (nal.data[0] >> 1) & 0x3F;
            if (nal_type == 32) {
                ps_changed |= assign_if_changed(vps_, nal.data, nal.len);
            } else if (nal_type == 33) {
                ps_changed |= assign_if_changed(sps_, nal.data, nal.len);
            } else if (nal_type == 34) {
                ps_changed |= assign_if_changed(pps_, nal.data, nal.len);
            } else if (nal_type == 35 || nal_type == 38) {
                continue; // skip AUD / filler
            } else {
                append_length_prefixed(out_avcc, nal.data, nal.len);
            }
        }
    }

    if (ps_changed || !fmt_desc_) {
        bool ok = (codec_ == AETHER_MAC_CODEC_HEVC)
            ? rebuild_hevc_format()
            : rebuild_h264_format();
        if (ok && out_format_changed) {
            *out_format_changed = true;
        }
    }
    return fmt_desc_ != nullptr && !out_avcc.empty();
}
