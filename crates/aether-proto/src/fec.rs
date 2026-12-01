use crate::packets::ProtoError;
use reed_solomon_erasure::galois_8::ReedSolomon;

/// Encodes a video frame into `data_shards + parity_shards` equal-sized shards
/// so the receiver can recover from up to `parity_shards` lost UDP packets.
pub struct FecEncoder {
    rs: ReedSolomon,
    data_shards: usize,
    parity_shards: usize,
}

impl FecEncoder {
    pub fn new(data_shards: usize, parity_shards: usize) -> Result<Self, ProtoError> {
        let rs = ReedSolomon::new(data_shards, parity_shards)
            .map_err(|e| ProtoError::Fec(e.to_string()))?;
        Ok(Self {
            rs,
            data_shards,
            parity_shards,
        })
    }

    /// Splits `frame_bytes` (prepended with 4-byte original length) into shards.
    pub fn encode_frame(&self, frame_bytes: &[u8]) -> Result<Vec<Vec<u8>>, ProtoError> {
        let total_payload = 4 + frame_bytes.len();
        let shard_size = total_payload.div_ceil(self.data_shards).max(1);

        let mut combined = Vec::with_capacity(self.data_shards * shard_size);
        combined.extend_from_slice(&(frame_bytes.len() as u32).to_be_bytes());
        combined.extend_from_slice(frame_bytes);
        combined.resize(self.data_shards * shard_size, 0);

        let mut shards: Vec<Vec<u8>> = combined
            .chunks(shard_size)
            .map(|c| c.to_vec())
            .collect();
        for _ in 0..self.parity_shards {
            shards.push(vec![0u8; shard_size]);
        }

        self.rs
            .encode(&mut shards)
            .map_err(|e| ProtoError::Fec(e.to_string()))?;
        Ok(shards)
    }
}

pub struct FecDecoder {
    rs: ReedSolomon,
    data_shards: usize,
    parity_shards: usize,
}

impl FecDecoder {
    pub fn new(data_shards: usize, parity_shards: usize) -> Result<Self, ProtoError> {
        let rs = ReedSolomon::new(data_shards, parity_shards)
            .map_err(|e| ProtoError::Fec(e.to_string()))?;
        Ok(Self {
            rs,
            data_shards,
            parity_shards,
        })
    }

    pub fn decode_frame(
        &self,
        mut shards: Vec<Option<Vec<u8>>>,
    ) -> Result<Vec<u8>, ProtoError> {
        if shards.len() != self.data_shards + self.parity_shards {
            return Err(ProtoError::Fec(format!(
                "expected {} shards, got {}",
                self.data_shards + self.parity_shards,
                shards.len()
            )));
        }

        self.rs
            .reconstruct(&mut shards)
            .map_err(|e| ProtoError::Fec(e.to_string()))?;

        let mut reconstructed = Vec::new();
        for shard in shards.into_iter().take(self.data_shards) {
            let bytes = shard.ok_or_else(|| ProtoError::Fec("missing shard after reconstruct".into()))?;
            reconstructed.extend_from_slice(&bytes);
        }

        if reconstructed.len() < 4 {
            return Err(ProtoError::Fec("reconstructed frame too short".into()));
        }
        let orig_len = u32::from_be_bytes([
            reconstructed[0],
            reconstructed[1],
            reconstructed[2],
            reconstructed[3],
        ]) as usize;

        if 4 + orig_len > reconstructed.len() {
            return Err(ProtoError::Fec(format!(
                "invalid original frame length {orig_len}"
            )));
        }

        Ok(reconstructed[4..4 + orig_len].to_vec())
    }
}
