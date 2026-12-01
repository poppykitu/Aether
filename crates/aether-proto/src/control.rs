use crate::packets::{ControlMessage, ProtoError};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
struct PendingControl {
    seq: u32,
    payload: Vec<u8>,
    last_sent: Instant,
}

/// Reliable ordered control channel over UDP (ACK + selective retransmission)
/// for VDD configuration RPCs, Clipboard sync, and Permission updates.
pub struct ReliableControlChannel {
    next_send_seq: u32,
    next_recv_seq: u32,
    in_flight: BTreeMap<u32, PendingControl>,
    reorder_buf: BTreeMap<u32, ControlMessage>,
    ready_queue: VecDeque<ControlMessage>,
    rto: Duration,
}

impl ReliableControlChannel {
    pub fn new(rto: Duration) -> Self {
        Self {
            next_send_seq: 1,
            next_recv_seq: 1,
            in_flight: BTreeMap::new(),
            reorder_buf: BTreeMap::new(),
            ready_queue: VecDeque::new(),
            rto,
        }
    }

    /// Enqueues an outgoing control message and returns `(seq, serialized_bytes)` to transmit.
    pub fn queue_send(&mut self, msg: &ControlMessage) -> Result<(u32, Vec<u8>), ProtoError> {
        let seq = self.next_send_seq;
        self.next_send_seq = self.next_send_seq.wrapping_add(1);
        let payload = serde_json::to_vec(msg)?;
        self.in_flight.insert(
            seq,
            PendingControl {
                seq,
                payload: payload.clone(),
                last_sent: Instant::now(),
            },
        );
        Ok((seq, payload))
    }

    /// Marks `seq` as acknowledged by the remote peer.
    pub fn on_ack(&mut self, seq: u32) {
        self.in_flight.remove(&seq);
    }

    /// Returns any unacknowledged packets whose retransmission timeout has elapsed.
    pub fn poll_retransmits(&mut self, now: Instant) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        for item in self.in_flight.values_mut() {
            if now.duration_since(item.last_sent) >= self.rto {
                item.last_sent = now;
                out.push((item.seq, item.payload.clone()));
            }
        }
        out
    }

    /// Processes an incoming control packet, buffering out-of-order messages
    /// and returning the `seq` to ACK.
    pub fn on_receive(&mut self, seq: u32, payload: &[u8]) -> Result<u32, ProtoError> {
        let msg: ControlMessage = serde_json::from_slice(payload)?;
        if seq == self.next_recv_seq {
            self.ready_queue.push_back(msg);
            self.next_recv_seq = self.next_recv_seq.wrapping_add(1);
            while let Some(buffered) = self.reorder_buf.remove(&self.next_recv_seq) {
                self.ready_queue.push_back(buffered);
                self.next_recv_seq = self.next_recv_seq.wrapping_add(1);
            }
        } else if seq > self.next_recv_seq {
            self.reorder_buf.entry(seq).or_insert(msg);
        }
        Ok(seq)
    }

    pub fn pop_ready(&mut self) -> Option<ControlMessage> {
        self.ready_queue.pop_front()
    }

    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }
}
