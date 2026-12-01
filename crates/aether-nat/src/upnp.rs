use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use tracing::{debug, warn};

/// Attempts automatic UPnP IGD port mapping so users never need manual router port forwarding.
pub async fn try_upnp_map(local_addr: SocketAddr, lease_seconds: u32) -> Option<SocketAddr> {
    let SocketAddr::V4(local_v4) = local_addr else {
        return None;
    };

    let search_opts = igd_next::SearchOptions::default();
    let gateway = match igd_next::aio::tokio::search_gateway(search_opts).await {
        Ok(gw) => gw,
        Err(e) => {
            debug!("UPnP gateway not found (falling back to STUN/ICE): {e}");
            return None;
        }
    };

    let external_ip = match gateway.get_external_ip().await {
        Ok(IpAddr::V4(ip)) => ip,
        Ok(IpAddr::V6(_)) => return None,
        Err(e) => {
            warn!("UPnP failed to query external IP: {e}");
            return None;
        }
    };

    match gateway
        .add_port(
            igd_next::PortMappingProtocol::UDP,
            local_v4.port(),
            SocketAddr::V4(local_v4),
            lease_seconds,
            "Aether P2P Stream",
        )
        .await
    {
        Ok(()) => {
            let mapped = SocketAddr::V4(SocketAddrV4::new(external_ip, local_v4.port()));
            debug!("UPnP mapped {local_v4} -> {mapped}");
            Some(mapped)
        }
        Err(e) => {
            // Try any port if preferred port is taken
            match gateway
                .add_any_port(
                    igd_next::PortMappingProtocol::UDP,
                    SocketAddr::V4(local_v4),
                    lease_seconds,
                    "Aether P2P Stream",
                )
                .await
            {
                Ok(ext_port) => {
                    let mapped = SocketAddr::V4(SocketAddrV4::new(external_ip, ext_port));
                    debug!("UPnP mapped {local_v4} -> {mapped} (any port)");
                    Some(mapped)
                }
                Err(e2) => {
                    debug!("UPnP port mapping unavailable ({e}; {e2})");
                    None
                }
            }
        }
    }
}

pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}
