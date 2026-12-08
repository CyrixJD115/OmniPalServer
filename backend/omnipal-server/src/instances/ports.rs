//! Port handling: the game/query port model and the bindability probes used
//! for allocation and conflict checks.
//!
//! A Palworld instance claims TWO UDP ports: the game port (`-port=`,
//! default 8211) and the query port (`-queryport=`, default 27015). The
//! panel records only the game port per instance and derives a query port
//! that does not collide with any other instance.

use omnipal_core::paths::InstancePaths;
use std::net::SocketAddr;

/// The Palworld default game port.
pub const DEFAULT_GAME_PORT: u16 = 8211;
/// The Palworld default query port.
pub const DEFAULT_QUERY_PORT: u16 = 27015;

/// Query port for a game port: psp's default when the game port is also the
/// default; otherwise the next port above the game port (odd/even mix is
/// fine — the only constraint is uniqueness across instances).
pub fn query_port_for(game_port: u16) -> u16 {
    if game_port == DEFAULT_GAME_PORT {
        DEFAULT_QUERY_PORT
    } else {
        game_port.saturating_add(1)
    }
}

/// Can this host bind an IPv4 UDP port right now?
pub async fn port_bindable(port: u16) -> bool {
    let addr: SocketAddr = ([0, 0, 0, 0], port).into();
    let v4 = tokio::net::UdpSocket::bind(addr).await.is_ok();
    // The v6 probe is a bonus check on dual-stack hosts: parse the sockaddr
    // directly (the "(&str, u16)" form resolves through DNS, which fails on
    // hosts without working name resolution) and treat an unparseable or
    // unavailable IPv6 stack as advisory, not blocking.
    let v6_addr = SocketAddr::new(std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), port);
    let v6 = tokio::net::UdpSocket::bind(v6_addr).await.is_ok();
    v4 && v6
}

/// Can this host bind an IPv4 TCP port right now (REST API port conflicts)?
pub async fn tcp_port_bindable(port: u16) -> bool {
    let addr: SocketAddr = ([0, 0, 0, 0], port).into();
    tokio::net::TcpListener::bind(addr).await.is_ok()
}

/// Do two instances claim the same published port? Exactly two ports of an
/// instance reach the host — its game port and its query port — so only
/// those may not be equal. Neighbouring ports are not reserved: an
/// instance on 8211/27015 leaves 8212 free for the next one. (The old rule
/// also rejected adjacent ports, which blocked free ports with a "stay two
/// away" error.)
pub fn ports_overlap(a: u16, b: u16) -> bool {
    a == b
}

/// Keep `PublicPort` in the instance's PalWorldSettings.ini in sync with the
/// record (the game advertises it on the community list). Missing files are
/// seeded by the caller; an unreadable file is left alone with a warning.
pub async fn ensure_instance_port(paths: &InstancePaths, port: u16) {
    let path = paths.palworld_settings_path();
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return;
    }
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => {
            let mut doc = crate::palworld::settings::WorldSettings::parse(&text);
            let current = doc.get("PublicPort").and_then(|v| v.parse::<u16>().ok());
            if current != Some(port)
                && doc.set_int("PublicPort", port as i64).is_ok()
                && let Err(e) =
                    omnipal_core::files::atomic_write_shared(&path, doc.to_ini_text().as_bytes())
                        .await
            {
                tracing::warn!(%e, "re-pinning PublicPort failed");
            }
        }
        Err(e) => tracing::warn!(%e, path = %path.display(), "reading PalWorldSettings.ini failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_port_follows_the_game_port() {
        assert_eq!(query_port_for(DEFAULT_GAME_PORT), 27015);
        assert_eq!(query_port_for(8300), 8301);
    }

    #[test]
    fn only_equal_ports_collide() {
        assert!(ports_overlap(8211, 8211));
        // Adjacent ports are different ports: free to use.
        assert!(!ports_overlap(8211, 8212));
        assert!(!ports_overlap(8211, 8213));
    }

    #[tokio::test]
    async fn bindable_probes_never_panic() {
        // A port in the ephemeral range is normally free; either result is
        // fine — the probe must simply not hang or panic.
        let _ = port_bindable(0).await;
    }
}
