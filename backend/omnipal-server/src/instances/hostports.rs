//! Host port availability, as the HOST sees it.
//!
//! A bind probe from the panel's own process only says something about the
//! panel's network namespace. In the compose deployment the panel runs in a
//! bridge-networked container, where every port looks free, so conflicts
//! only surfaced as Docker's bind error at `docker run`. This module asks
//! two sources that do see the host:
//!
//! 1. `docker ps`: every port a running container publishes (other OmniPal
//!    instances, the panel itself, unrelated containers). This works even
//!    when Docker publishes through nftables only, with no proxy socket.
//! 2. The host's socket tables (`/proc/net/{tcp,tcp6,udp,udp6}`): listening
//!    TCP sockets and bound UDP sockets of any program. A native panel reads
//!    them directly; a containerized panel reads them through a throwaway
//!    `--network host` container of its own image (`/proc/net` follows the
//!    reader's network namespace).
//!
//! Either source may be unavailable (no daemon, rootless Docker, no
//! `/proc`); a native panel then falls back to bind probes. The check is
//! advisory in that sense: it never reports a conflict that is not there.

use super::types::PortProto;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::process::Stdio;
use std::time::Duration;

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

/// Something on the host that holds a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// Address it holds the port on; unspecified (0.0.0.0 / ::) = all.
    pub ip: IpAddr,
    pub port: u16,
    pub proto: PortProto,
    /// `container <name>` or `a program on this host`.
    pub owner: String,
}

/// One port the caller wants to publish.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// `None` = every interface.
    pub ip: Option<IpAddr>,
    pub port: u16,
    pub proto: PortProto,
    /// For the error message ("game", "REST API", …).
    pub label: String,
}

/// What holds which host ports right now.
#[derive(Clone, Debug, Default)]
pub struct HostPorts {
    pub holders: Vec<Holder>,
    /// Whether the host's socket tables were read (else only Docker's view).
    pub sockets_known: bool,
}

/// Two addresses overlap when either is the wildcard of its family (an IPv6
/// wildcard socket is dual-stack on Linux by default, so it covers IPv4 too)
/// or they are the same address.
fn addresses_overlap(want: Option<IpAddr>, held: IpAddr) -> bool {
    match want {
        None => true,
        Some(w) => {
            held.is_unspecified()
                || w.is_unspecified()
                || w == held
                || to_v4(w).is_some_and(|w4| to_v4(held) == Some(w4))
        }
    }
}

fn to_v4(ip: IpAddr) -> Option<Ipv4Addr> {
    match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    }
}

impl HostPorts {
    /// The first holder of `want`, if any.
    pub fn holder(&self, want: &Wanted) -> Option<&Holder> {
        self.holders.iter().find(|h| {
            h.port == want.port && h.proto == want.proto && addresses_overlap(want.ip, h.ip)
        })
    }
    /// Is `(port, proto)` held on any address?
    pub fn is_held(&self, port: u16, proto: PortProto) -> bool {
        self.holders
            .iter()
            .any(|h| h.port == port && h.proto == proto)
    }

    /// Take a snapshot. `ignore_container` names a container whose own
    /// publishes do not count (the instance being checked).
    pub async fn snapshot(ignore_container: Option<&str>) -> Self {
        let mut holders = docker_published().await;
        if let Some(ignore) = ignore_container {
            let owner = format!("container {ignore}");
            holders.retain(|h| h.owner != owner);
        }
        let sockets = socket_tables().await;
        let sockets_known = sockets.is_some();
        if let Some(text) = sockets {
            for (ip, port, proto) in parse_socket_tables(&text) {
                // A port Docker already explained keeps the better name.
                let explained = holders.iter().any(|h| {
                    h.port == port && h.proto == proto && addresses_overlap(Some(ip), h.ip)
                });
                if !explained {
                    holders.push(Holder {
                        ip,
                        port,
                        proto,
                        owner: "a program on this host".into(),
                    });
                }
            }
        }
        Self {
            holders,
            sockets_known,
        }
    }

    /// Every wanted port that is taken, as one readable error.
    pub async fn ensure_free(&self, wanted: &[Wanted]) -> anyhow::Result<()> {
        let mut problems = Vec::new();
        for want in wanted {
            if let Some(h) = self.holder(want) {
                problems.push(format!(
                    "{} port {}/{} is already in use by {}{}",
                    want.label,
                    want.port,
                    want.proto.as_str(),
                    h.owner,
                    if h.ip.is_unspecified() {
                        String::new()
                    } else {
                        format!(" (on {})", h.ip)
                    }
                ));
            } else if !self.sockets_known
                && !crate::docker::running_in_container()
                && !bind_probe(want).await
            {
                problems.push(format!(
                    "{} port {}/{} is not available on this host",
                    want.label,
                    want.port,
                    want.proto.as_str()
                ));
            }
        }
        anyhow::ensure!(
            problems.is_empty(),
            "{}. Pick free ports (or stop whatever holds them) and try again.",
            problems.join("; ")
        );
        Ok(())
    }
}

/// Last-resort probe for a native panel without `/proc/net`.
async fn bind_probe(want: &Wanted) -> bool {
    match want.proto {
        PortProto::Tcp => super::ports::tcp_port_bindable(want.port).await,
        PortProto::Udp => super::ports::port_bindable(want.port).await,
    }
}

/// Ports published by running containers (`docker ps`). Empty when Docker
/// cannot be asked.
async fn docker_published() -> Vec<Holder> {
    let output = tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new("docker")
            .args(["ps", "--format", "{{.Names}}\t{{.Ports}}"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output(),
    )
    .await;
    match output {
        Ok(Ok(out)) if out.status.success() => {
            parse_docker_ps(&String::from_utf8_lossy(&out.stdout))
        }
        _ => Vec::new(),
    }
}

/// Parse `docker ps --format '{{.Names}}\t{{.Ports}}'` lines. Port entries
/// look like `0.0.0.0:8211->8211/udp`, `[::]:8211->8211/udp`,
/// `:::8211->8211/udp`, `127.0.0.1:7000-7002->7000-7002/tcp`; entries
/// without `->` are exposed but not published and hold nothing.
fn parse_docker_ps(text: &str) -> Vec<Holder> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((name, ports)) = line.split_once('\t') else {
            continue;
        };
        for entry in ports.split(',').map(str::trim) {
            let Some((host, container)) = entry.split_once("->") else {
                continue;
            };
            let proto = match container.rsplit_once('/').map(|(_, p)| p) {
                Some("udp") => PortProto::Udp,
                Some("tcp") => PortProto::Tcp,
                _ => continue,
            };
            let Some((ip, range)) = host.rsplit_once(':') else {
                continue;
            };
            let ip = ip.trim_start_matches('[').trim_end_matches(']');
            let ip: IpAddr = if ip.is_empty() || ip == "::" {
                Ipv6Addr::UNSPECIFIED.into()
            } else {
                match ip.parse() {
                    Ok(ip) => ip,
                    Err(_) => continue,
                }
            };
            let (lo, hi) = match range.split_once('-') {
                Some((a, b)) => (a.parse::<u16>(), b.parse::<u16>()),
                None => (range.parse::<u16>(), range.parse::<u16>()),
            };
            let (Ok(lo), Ok(hi)) = (lo, hi) else {
                continue;
            };
            for port in lo..=hi.min(lo.saturating_add(1024)) {
                out.push(Holder {
                    ip,
                    port,
                    proto,
                    owner: format!("container {name}"),
                });
            }
        }
    }
    out
}

/// The host's `/proc/net/{tcp,tcp6,udp,udp6}`, each preceded by a `## name`
/// marker line. `None` when they cannot be read from the host's namespace.
async fn socket_tables() -> Option<String> {
    if !crate::docker::running_in_container() {
        let mut text = String::new();
        let mut any = false;
        for name in ["tcp", "tcp6", "udp", "udp6"] {
            text.push_str(&format!("## {name}\n"));
            if let Ok(t) = tokio::fs::read_to_string(format!("/proc/net/{name}")).await {
                text.push_str(&t);
                any = true;
            }
        }
        return any.then_some(text);
    }
    let image = own_image().await?;
    let output = tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                "host",
                "--pull",
                "never",
                "--user",
                "65534:65534",
                "--entrypoint",
                "sh",
                &image,
                "-c",
                "for f in tcp tcp6 udp udp6; do echo \"## $f\"; cat /proc/net/$f 2>/dev/null; done",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.lines()
        .any(|l| l.trim_start().starts_with("sl"))
        .then_some(text)
}

/// TCP ports something listens on INSIDE a running container (its own
/// network namespace), sorted. `None` when the container cannot be asked.
/// Used to diagnose "nothing listens on the port you configured": it shows
/// what does.
pub async fn container_tcp_listeners(container: &str) -> Option<Vec<u16>> {
    let output = tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new("docker")
            .args([
                "exec",
                container,
                "sh",
                "-c",
                "for f in tcp tcp6; do echo \"## $f\"; cat /proc/net/$f 2>/dev/null; done",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut ports: Vec<u16> = parse_socket_tables(&String::from_utf8_lossy(&output.stdout))
        .into_iter()
        .filter(|(_, _, proto)| *proto == PortProto::Tcp)
        .map(|(_, port, _)| port)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    Some(ports)
}

/// The image of the container the panel runs in, resolved once.
async fn own_image() -> Option<String> {
    static IMAGE: tokio::sync::OnceCell<Option<String>> = tokio::sync::OnceCell::const_new();
    IMAGE
        .get_or_init(|| async {
            let id = own_container_id()?;
            let out = tokio::time::timeout(
                PROBE_TIMEOUT,
                tokio::process::Command::new("docker")
                    .args(["inspect", "-f", "{{.Image}}", &id])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output(),
            )
            .await
            .ok()?
            .ok()?;
            let image = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !out.status.success() || image.is_empty() {
                tracing::warn!(
                    "could not find the panel's own image; host port checks fall back to Docker's published ports only"
                );
                return None;
            }
            Some(image)
        })
        .await
        .clone()
}

/// The panel's own container id: Docker bind-mounts
/// `/var/lib/docker/containers/<id>/hostname` (and resolv.conf, hosts) into
/// every container, which mountinfo shows; `HOSTNAME` (the short id unless
/// the compose file sets `hostname:`) is the fallback.
fn own_container_id() -> Option<String> {
    if let Ok(info) = std::fs::read_to_string("/proc/self/mountinfo")
        && let Some(id) = container_id_from_mountinfo(&info)
    {
        return Some(id);
    }
    std::env::var("HOSTNAME").ok().filter(|h| !h.is_empty())
}

fn container_id_from_mountinfo(info: &str) -> Option<String> {
    info.lines().find_map(|line| {
        let at = line.find("/containers/")?;
        let id: String = line[at + "/containers/".len()..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        (id.len() == 64).then_some(id)
    })
}

/// Parse `## name`-separated `/proc/net` tables into held `(ip, port,
/// proto)`: TCP sockets in LISTEN state, every bound UDP socket.
fn parse_socket_tables(text: &str) -> Vec<(IpAddr, u16, PortProto)> {
    let mut out = Vec::new();
    let mut table = "";
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            table = match name.trim() {
                "tcp" => "tcp",
                "tcp6" => "tcp6",
                "udp" => "udp",
                "udp6" => "udp6",
                _ => "",
            };
            continue;
        }
        let mut fields = line.split_whitespace();
        let (Some(slot), Some(local), _, Some(state)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !slot.ends_with(':') {
            continue; // the header row
        }
        let proto = match table {
            "tcp" | "tcp6" if state == "0A" => PortProto::Tcp,
            "udp" | "udp6" => PortProto::Udp,
            _ => continue,
        };
        let Some((addr, port)) = local.split_once(':') else {
            continue;
        };
        let (Some(ip), Ok(port)) = (parse_proc_addr(addr), u16::from_str_radix(port, 16)) else {
            continue;
        };
        if port > 0 {
            out.push((ip, port, proto));
        }
    }
    out
}

/// `/proc/net` addresses are the raw in-memory words printed as native-
/// endian 32-bit hex: 8 digits for IPv4, 32 for IPv6.
fn parse_proc_addr(hex: &str) -> Option<IpAddr> {
    let word = |s: &str| u32::from_str_radix(s, 16).ok().map(u32::to_ne_bytes);
    match hex.len() {
        8 => Some(IpAddr::V4(Ipv4Addr::from(word(hex)?))),
        32 => {
            let mut bytes = [0u8; 16];
            for i in 0..4 {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&word(&hex[i * 8..i * 8 + 8])?);
            }
            Some(IpAddr::V6(Ipv6Addr::from(bytes)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_ps_ports_parse() {
        let text = "omnipal\t0.0.0.0:17754->17754/tcp, [::]:17754->17754/tcp\n\
                    omnipal-isles\t100.64.0.5:8211->8211/udp, 127.0.0.1:18212->8212/tcp, 27015/udp\n\
                    old\t:::9000-9001->9000-9001/tcp\n\
                    quiet\t\n";
        let held = parse_docker_ps(text);
        let find = |port, proto| held.iter().find(|h| h.port == port && h.proto == proto);
        assert_eq!(
            find(17754, PortProto::Tcp).unwrap().owner,
            "container omnipal"
        );
        assert_eq!(
            find(8211, PortProto::Udp).unwrap().ip,
            "100.64.0.5".parse::<IpAddr>().unwrap()
        );
        // The host side counts, not the container side.
        assert!(find(18212, PortProto::Tcp).is_some());
        assert!(find(8212, PortProto::Tcp).is_none());
        // Exposed-only ports hold nothing.
        assert!(find(27015, PortProto::Udp).is_none());
        // Ranges expand; the old ":::" wildcard parses.
        assert!(find(9000, PortProto::Tcp).unwrap().ip.is_unspecified());
        assert!(find(9001, PortProto::Tcp).is_some());
    }

    #[test]
    fn proc_net_tables_parse() {
        // Little-endian hosts print 127.0.0.1 as 0100007F.
        let lo = if cfg!(target_endian = "little") {
            "0100007F"
        } else {
            "7F000001"
        };
        let text = format!(
            "## tcp\n  sl  local_address rem_address   st tx_queue rx_queue\n\
               0: {lo}:1F90 00000000:0000 0A 00000000:00000000\n\
               1: 00000000:0050 00000000:0000 01 00000000:00000000\n\
             ## tcp6\n  sl  local_address remote_address st\n\
               0: 00000000000000000000000000000000:4E2A 00000000000000000000000000000000:0000 0A 0\n\
             ## udp\n  sl  local_address rem_address   st\n\
               0: 00000000:2013 00000000:0000 07 0\n\
             ## udp6\n"
        );
        let held = parse_socket_tables(&text);
        assert!(held.contains(&("127.0.0.1".parse().unwrap(), 8080, PortProto::Tcp)));
        // ESTABLISHED (01) is not a listener.
        assert!(!held.iter().any(|h| h.1 == 80));
        assert!(held.contains(&("::".parse().unwrap(), 20010, PortProto::Tcp)));
        assert!(held.contains(&("0.0.0.0".parse().unwrap(), 8211, PortProto::Udp)));
    }

    #[test]
    fn holders_respect_addresses() {
        let ports = HostPorts {
            holders: vec![Holder {
                ip: "100.64.0.5".parse().unwrap(),
                port: 8212,
                proto: PortProto::Tcp,
                owner: "container x".into(),
            }],
            sockets_known: true,
        };
        let want = |ip: Option<&str>, proto| Wanted {
            ip: ip.map(|i| i.parse().unwrap()),
            port: 8212,
            proto,
            label: "REST API".into(),
        };
        // Every interface overlaps every address.
        assert!(ports.holder(&want(None, PortProto::Tcp)).is_some());
        // Loopback does not overlap a tailscale address.
        assert!(
            ports
                .holder(&want(Some("127.0.0.1"), PortProto::Tcp))
                .is_none()
        );
        assert!(
            ports
                .holder(&want(Some("100.64.0.5"), PortProto::Tcp))
                .is_some()
        );
        // UDP and TCP are separate ports.
        assert!(ports.holder(&want(None, PortProto::Udp)).is_none());
        // A wildcard holder overlaps any wanted address.
        let wild = HostPorts {
            holders: vec![Holder {
                ip: Ipv6Addr::UNSPECIFIED.into(),
                port: 8212,
                proto: PortProto::Tcp,
                owner: "a program on this host".into(),
            }],
            sockets_known: true,
        };
        assert!(
            wild.holder(&want(Some("127.0.0.1"), PortProto::Tcp))
                .is_some()
        );
    }

    #[test]
    fn container_id_comes_from_mountinfo() {
        let id = "a".repeat(64);
        let info = format!(
            "100 90 0:30 /var/lib/docker/containers/{id}/hostname /etc/hostname rw - ext4 /dev/sda1 rw\n"
        );
        assert_eq!(container_id_from_mountinfo(&info), Some(id));
        assert_eq!(
            container_id_from_mountinfo("1 2 0:3 / / rw - overlay x rw\n"),
            None
        );
    }
}
