use crate::state::AppState;
use aether_proto::{recommend_bitrate_for_link, NetworkProbeResult};
use tauri::State;

fn extract_host_port_from_url(url: &str) -> Option<(String, u16)> {
    let stripped = url
        .trim()
        .strip_prefix("wss://")
        .or_else(|| url.trim().strip_prefix("ws://"))
        .or_else(|| url.trim().strip_prefix("https://"))
        .or_else(|| url.trim().strip_prefix("http://"))
        .unwrap_or(url.trim());
    let default_port = if url.starts_with("wss://") || url.starts_with("https://") {
        443
    } else {
        80
    };
    let authority = stripped.split('/').next()?.trim();
    if authority.is_empty() {
        return None;
    }
    if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Some((h.to_string(), port));
        }
    }
    Some((authority.to_string(), default_port))
}

fn is_private_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1" {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        return a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168);
    }
    false
}

#[tauri::command]
pub async fn probe_network_quality(
    state: State<'_, AppState>,
) -> Result<NetworkProbeResult, String> {
    let (signal_url, live_stats, is_live_lan) = {
        let st = state.inner.lock().await;
        let lan = st
            .active_session
            .as_ref()
            .is_some_and(|s| s.route.to_lowercase().contains("lan"));
        (st.signal_url.clone(), st.session_stats.clone(), lan)
    };

    if let Some(stats) = live_stats {
        let loss_pct = (stats.loss_ppm as f32) / 10_000.0;
        let est_mbps = (stats.bitrate_kbps as f32) / 1000.0;
        let jitter = (stats.rtt_ms / 5).max(1);
        return Ok(recommend_bitrate_for_link(
            stats.rtt_ms,
            jitter,
            loss_pct,
            Some(est_mbps.max(if is_live_lan { 120.0 } else { 40.0 })),
            is_live_lan,
        ));
    }

    let (host, port) = extract_host_port_from_url(&signal_url)
        .ok_or_else(|| "Địa chỉ Signaling URL không hợp lệ để đo đường truyền".to_string())?;
    let is_lan = is_private_host(&host);
    let addr = format!("{host}:{port}");

    let mut samples_ms: Vec<u32> = Vec::with_capacity(5);
    let mut failed = 0u32;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        let res = tokio::time::timeout(
            std::time::Duration::from_millis(1500),
            tokio::net::TcpStream::connect(&addr),
        )
        .await;
        match res {
            Ok(Ok(_)) => samples_ms.push(start.elapsed().as_millis().max(1) as u32),
            _ => failed += 1,
        }
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }

    if samples_ms.is_empty() {
        return Ok(recommend_bitrate_for_link(
            150,
            40,
            100.0,
            Some(5.0),
            is_lan,
        ));
    }

    let avg_rtt = samples_ms.iter().sum::<u32>() / (samples_ms.len() as u32);
    let jitter_ms = if samples_ms.len() > 1 {
        samples_ms.windows(2).map(|w| w[0].abs_diff(w[1])).sum::<u32>()
            / ((samples_ms.len() - 1) as u32)
    } else {
        1
    };
    let loss_pct = (failed as f32 / 5.0) * 100.0;
    let est_bw = if is_lan {
        Some(200.0)
    } else if avg_rtt <= 25 && loss_pct == 0.0 {
        Some(80.0)
    } else if avg_rtt <= 55 && loss_pct < 1.0 {
        Some(35.0)
    } else {
        Some(12.0)
    };

    Ok(recommend_bitrate_for_link(
        avg_rtt, jitter_ms, loss_pct, est_bw, is_lan,
    ))
}
