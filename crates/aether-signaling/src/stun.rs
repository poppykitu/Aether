use aether_nat::stun::build_stun_binding_response;
use std::net::SocketAddr;
use tokio::net::UdpSocket;
use tracing::warn;

pub async fn run_stun_server(addr: SocketAddr) {
    let Ok(sock) = UdpSocket::bind(addr).await else {
        warn!("Failed to bind STUN UDP socket on {addr}");
        return;
    };
    let mut buf = [0u8; 2048];
    loop {
        if let Ok((len, peer)) = sock.recv_from(&mut buf).await {
            if len >= 20 && buf[0] == 0x00 && buf[1] == 0x01 {
                let mut tx_id = [0u8; 12];
                tx_id.copy_from_slice(&buf[8..20]);
                let resp = build_stun_binding_response(&tx_id, peer);
                let _ = sock.send_to(&resp, peer).await;
            }
        }
    }
}
