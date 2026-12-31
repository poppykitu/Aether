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

/// Returns `true` for Cloudflare WARP's fixed virtual tunnel IPv4 (`172.16.0.2`).
pub fn is_warp_tunnel_ipv4(ip: Ipv4Addr) -> bool {
    ip.octets() == [172, 16, 0, 2]
}

/// Returns `true` for Cloudflare WARP's shared public exit pool (`104.28.0.0/16`).
pub fn is_warp_exit_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 104 && o[1] == 28
}

fn route_local_ipv4(dest: &str) -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect(dest).ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// Discovers real local LAN IPv4 addresses via zero-traffic UDP routing lookups,
/// filtering out Cloudflare WARP's virtual tunnel address (`172.16.0.2`) so same-Wi-Fi
/// peers still advertise their real `192.168.x.x` / `10.x.x.x` addresses.
pub fn local_lan_ipv4s() -> Vec<Ipv4Addr> {
    const PROBE_TARGETS: &[&str] = &[
        "192.168.50.1:80",
        "192.168.1.1:80",
        "192.168.0.1:80",
        "192.168.2.1:80",
        "192.168.10.1:80",
        "192.168.31.1:80",
        "192.168.68.1:80",
        "192.168.100.1:80",
        "10.0.0.1:80",
        "10.1.1.1:80",
        "172.20.10.1:80",
        "8.8.8.8:80",
    ];
    let mut addrs = Vec::new();
    let mut fallback_warp = None;
    for target in PROBE_TARGETS {
        if let Some(ip) = route_local_ipv4(target) {
            if is_warp_tunnel_ipv4(ip) {
                if fallback_warp.is_none() {
                    fallback_warp = Some(ip);
                }
                continue;
            }
            if !addrs.contains(&ip) {
                addrs.push(ip);
            }
        }
    }
    if addrs.is_empty() {
        if let Some(ip) = fallback_warp {
            addrs.push(ip);
        }
    }
    addrs
}

pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    local_lan_ipv4s().into_iter().next()
}
