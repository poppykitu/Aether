use aether_proto::VideoCodec;

fn read_leb128(data: &[u8], pos: &mut usize) -> Option<usize> {
    let mut val = 0usize;
    for shift in (0..28).step_by(7) {
        let b = *data.get(*pos)?;
        *pos += 1;
        val |= ((b & 0x7F) as usize) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
    }
    None
}

fn is_annexb_keyframe(data: &[u8], is_hevc: bool) -> bool {
    let mut i = 0usize;
    while i + 3 < data.len() {
        let sc_len = if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            3
        } else if i + 4 < data.len()
            && data[i] == 0
            && data[i + 1] == 0
            && data[i + 2] == 0
            && data[i + 3] == 1
        {
            4
        } else {
            i += 1;
            continue;
        };
        let hdr_idx = i + sc_len;
        if hdr_idx >= data.len() {
            break;
        }
        let b = data[hdr_idx];
        if is_hevc {
            let nal_type = (b >> 1) & 0x3F;
            if matches!(nal_type, 19 | 20 | 21 | 32) {
                return true;
            }
        } else {
            let nal_type = b & 0x1F;
            if matches!(nal_type, 5 | 7) {
                return true;
            }
        }
        i = hdr_idx + 1;
    }
    false
}

pub(crate) fn is_keyframe_payload(codec: VideoCodec, data: &[u8]) -> bool {
    match codec {
        VideoCodec::Av1 => {
            let mut pos = 0usize;
            for _ in 0..6 {
                let Some(&hdr) = data.get(pos) else {
                    break;
                };
                pos += 1;
                let obu_type = (hdr >> 3) & 0x0F;
                if obu_type == 1 {
                    return true;
                }
                if (hdr & 0x04) != 0 {
                    pos += 1;
                }
                if (hdr & 0x02) == 0 {
                    break;
                }
                let Some(sz) = read_leb128(data, &mut pos) else {
                    break;
                };
                pos = pos.saturating_add(sz);
            }
            false
        }
        VideoCodec::Hevc => is_annexb_keyframe(data, true),
        VideoCodec::H264 => is_annexb_keyframe(data, false),
    }
}
