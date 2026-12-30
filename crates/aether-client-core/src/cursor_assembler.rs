use crate::session::ClientEvent;

pub(crate) struct CursorShapeAssembler {
    shape_id: u32,
    width: u16,
    height: u16,
    hotspot_x: u16,
    hotspot_y: u16,
    chunk_count: u16,
    received: Vec<bool>,
    chunks: Vec<Vec<u8>>,
}

impl CursorShapeAssembler {
    pub(crate) fn new() -> Self {
        Self {
            shape_id: 0,
            width: 0,
            height: 0,
            hotspot_x: 0,
            hotspot_y: 0,
            chunk_count: 0,
            received: Vec::new(),
            chunks: Vec::new(),
        }
    }

    pub(crate) fn push_chunk(&mut self, pt: &[u8]) -> Option<ClientEvent> {
        if pt.len() < 16 {
            return None;
        }
        let shape_id = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
        let width = u16::from_le_bytes([pt[4], pt[5]]);
        let height = u16::from_le_bytes([pt[6], pt[7]]);
        let hotspot_x = u16::from_le_bytes([pt[8], pt[9]]);
        let hotspot_y = u16::from_le_bytes([pt[10], pt[11]]);
        let chunk_idx = u16::from_le_bytes([pt[12], pt[13]]);
        let chunk_count = u16::from_le_bytes([pt[14], pt[15]]);
        if width == 0
            || height == 0
            || width > 128
            || height > 128
            || chunk_count == 0
            || chunk_count > 64
            || chunk_idx >= chunk_count
        {
            return None;
        }
        if shape_id != self.shape_id || chunk_count != self.chunk_count {
            self.shape_id = shape_id;
            self.width = width;
            self.height = height;
            self.hotspot_x = hotspot_x;
            self.hotspot_y = hotspot_y;
            self.chunk_count = chunk_count;
            self.received = vec![false; chunk_count as usize];
            self.chunks = vec![Vec::new(); chunk_count as usize];
        }
        let idx = chunk_idx as usize;
        self.received[idx] = true;
        self.chunks[idx] = pt[16..].to_vec();
        if self.received.iter().all(|r| *r) {
            let expected = (self.width as usize) * (self.height as usize) * 4;
            let mut rgba = Vec::with_capacity(expected);
            for c in &self.chunks {
                rgba.extend_from_slice(c);
            }
            self.received.fill(false);
            if rgba.len() == expected {
                return Some(ClientEvent::CursorShape {
                    width: self.width,
                    height: self.height,
                    hotspot_x: self.hotspot_x.min(self.width.saturating_sub(1)),
                    hotspot_y: self.hotspot_y.min(self.height.saturating_sub(1)),
                    rgba,
                });
            }
        }
        None
    }
}
