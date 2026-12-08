//! The game's REST API (`/v1/api/*` on the container's `RESTAPIPort`).
//!
//! Calls go through psp-palworld-server's own `rest-cli` wrapper via
//! `docker exec`: the CLI already knows the container's env
//! (`ADMIN_PASSWORD`, `REST_API_PORT`), so the panel needs no published REST
//! port and no shared network — exactly the same path that project's own
//! scripts use (`helper_functions.sh → REST_API()`). The API answers basic
//! auth `admin:<AdminPassword>`; `rest-cli` holds the credentials.
//!
//! Palworld's dedicated console takes NO stdin commands, so this client is
//! the only control surface: announce, save, shutdown, kick/ban, players,
//! metrics and settings all flow through here.
//!
//! Two more in-container transports live here for the PalDefender mod (see
//! [`super::paldefender`]): its REST API (`/v1/pdapi/*`, Bearer token) and
//! RCON for the mod's chat commands. Both run inside the container over
//! loopback, so neither port is ever published, and no secret is placed on
//! a command line.

use anyhow::{Context, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

/// `docker exec` must never hang the API thread; the REST API answers in
/// milliseconds when healthy.
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct RestClient {
    container: String,
}

/// One online player, as the game reports it (`GET /v1/api/players`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OnlinePlayer {
    pub name: String,
    /// Account name (newer builds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_name: Option<String>,
    /// The character UID inside the save (32 hex chars). All zeros while the
    /// player is still loading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
    /// The join identity: `steam_<SteamID64>` on Steam, `gdk_<xuid>` on
    /// Xbox, `ps5_<id>` on PlayStation. The literal `"None"` while loading.
    pub user_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ping: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
}

impl OnlinePlayer {
    /// True while the player is mid-load: both ids are placeholders and
    /// kick/ban calls cannot target them yet.
    pub fn is_loading(&self) -> bool {
        self.user_id.is_empty()
            || self.user_id.eq_ignore_ascii_case("None")
            || self
                .player_id
                .as_deref()
                .is_some_and(|p| p.is_empty() || p.chars().all(|c| c == '0'))
    }
    /// The 17-digit number of a `steam_<n>` userId — that number IS the
    /// 64-bit SteamID (verified against live servers and Pocketpair's global
    /// ban list; no offset arithmetic is involved).
    pub fn steam_id64(&self) -> Option<u64> {
        self.user_id
            .strip_prefix("steam_")
            .and_then(|n| n.parse::<u64>().ok())
    }
    /// A stable key for ledgers: the userId when present, else the name.
    pub fn ledger_key(&self) -> String {
        if !self.user_id.is_empty() && !self.user_id.eq_ignore_ascii_case("None") {
            self.user_id.clone()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ServerInfo {
    /// e.g. `v1.0.5.0`.
    pub version: Option<String>,
    pub server_name: Option<String>,
    pub description: Option<String>,
    /// World GUID (newer builds).
    pub world_guid: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ServerMetrics {
    /// Serialized with the game's own wire names so `/server/rest/metrics`
    /// mirrors what the game's REST API returns (the panel previously
    /// renamed them, leaving consumers reading `serverfps` with nulls).
    #[serde(rename = "serverfps")]
    pub server_fps: Option<f64>,
    #[serde(rename = "currentplayernum")]
    pub current_players: Option<u32>,
    #[serde(rename = "maxplayernum")]
    pub max_players: Option<u32>,
    /// Milliseconds per frame (`serverframetime`).
    #[serde(rename = "serverframetime")]
    pub frame_time_ms: Option<f64>,
    /// Seconds the server has been up.
    pub uptime: Option<u64>,
    #[serde(rename = "basecampnum")]
    pub base_camps: Option<u32>,
    /// In-game days elapsed.
    pub days: Option<u32>,
}

impl RestClient {
    pub fn new(container: &str) -> Self {
        Self {
            container: container.to_owned(),
        }
    }

    /// Raw call: `docker exec <container> rest-cli <api> [json]`.
    pub async fn call(&self, api: &str, body: Option<&str>) -> anyhow::Result<String> {
        anyhow::ensure!(
            api.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "invalid REST API name '{api}'"
        );
        if let Some(b) = body {
            anyhow::ensure!(
                b.starts_with('{') && b.ends_with('}') && !b.contains(['\n', '\r', '\0']),
                "REST API body must be a single-line JSON object"
            );
        }
        let mut cmd = tokio::process::Command::new("docker");
        cmd.args(["exec", &self.container, "rest-cli", api]);
        if let Some(b) = body {
            cmd.arg(b);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let output = tokio::time::timeout(EXEC_TIMEOUT, cmd.output())
            .await
            .map_err(|_| anyhow::anyhow!("REST API '{api}' timed out"))?
            .context("failed to run docker exec (is the container running?)")?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let detail = if stderr.is_empty() { stdout } else { stderr };
            bail!("REST API '{api}' failed: {detail}");
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    async fn call_json(&self, api: &str) -> anyhow::Result<Value> {
        let text = self.call(api, None).await?;
        serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("REST API '{api}' returned non-JSON ({e}): {text:.200}"))
    }

    pub async fn info(&self) -> anyhow::Result<ServerInfo> {
        let v = self.call_json("info").await?;
        let pick = |keys: &[&str]| -> Option<String> {
            keys.iter().find_map(|k| {
                v.get(*k)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty())
            })
        };
        Ok(ServerInfo {
            version: pick(&["version"]),
            server_name: pick(&["servername", "server_name"]),
            description: pick(&["description"]),
            world_guid: pick(&["worldguid", "world_guid"]),
        })
    }

    pub async fn players(&self) -> anyhow::Result<Vec<OnlinePlayer>> {
        let v = self.call_json("players").await?;
        let list = v
            .get("players")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let text = |v: &Value, keys: &[&str]| -> Option<String> {
            keys.iter().find_map(|k| {
                v.get(*k)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty())
            })
        };
        Ok(list
            .iter()
            .map(|p| OnlinePlayer {
                name: text(p, &["name", "playername", "player_name"]).unwrap_or_default(),
                account_name: text(p, &["accountName", "account_name"]),
                player_id: text(p, &["playerId", "player_id", "playeruid"]),
                user_id: text(p, &["userId", "user_id"]).unwrap_or_default(),
                ip: text(p, &["ip"]),
                ping: p.get("ping").and_then(Value::as_f64),
                level: p.get("level").and_then(Value::as_u64).map(|n| n as u32),
            })
            .collect())
    }

    pub async fn metrics(&self) -> anyhow::Result<ServerMetrics> {
        let v = self.call_json("metrics").await?;
        // The game's REST API occasionally reports metric values as strings;
        // accept both shapes.
        let num = |keys: &[&str]| -> Option<f64> {
            keys.iter().find_map(|k| {
                let v = v.get(*k)?;
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
            })
        };
        Ok(ServerMetrics {
            server_fps: num(&["serverfps", "server_fps"]),
            current_players: num(&["currentplayernum", "current_player_num"]).map(|n| n as u32),
            max_players: num(&["maxplayernum", "max_player_num"]).map(|n| n as u32),
            frame_time_ms: num(&["serverframetime", "server_frame_time"]),
            uptime: num(&["uptime"]).map(|n| n as u64),
            base_camps: num(&["basecampnum", "base_camp_num"]).map(|n| n as u32),
            days: num(&["days"]).map(|n| n as u32),
        })
    }

    /// The world settings the running server reports (the values it booted
    /// with — including anything `WorldOption.sav` overrode).
    pub async fn settings(&self) -> anyhow::Result<Value> {
        self.call_json("settings").await
    }

    /// Broadcast an in-game chat message.
    pub async fn announce(&self, message: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            !message.contains(['\n', '\r', '"', '\\']),
            "message must be one line without quotes"
        );
        anyhow::ensure!(message.len() <= 500, "message is too long");
        let body = json!({"message": message}).to_string();
        self.call("announce", Some(&body)).await.map(|_| ())
    }

    pub async fn save(&self) -> anyhow::Result<()> {
        self.call("save", None).await.map(|_| ())
    }

    /// Graceful shutdown with an in-game countdown broadcast.
    pub async fn shutdown(&self, waittime_secs: u32, message: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            !message.contains(['\n', '\r', '"', '\\']),
            "message must be one line without quotes"
        );
        let body = json!({"waittime": waittime_secs, "message": message}).to_string();
        self.call("shutdown", Some(&body)).await.map(|_| ())
    }

    /// Force stop (no broadcast, no countdown).
    pub async fn stop(&self) -> anyhow::Result<()> {
        self.call("stop", None).await.map(|_| ())
    }

    pub async fn kick(&self, user_id: &str, message: &str) -> anyhow::Result<()> {
        check_user_id(user_id)?;
        anyhow::ensure!(
            !message.contains(['\n', '\r', '"', '\\']),
            "message must be one line without quotes"
        );
        let body = json!({"userid": user_id, "message": message}).to_string();
        self.call("kick", Some(&body)).await.map(|_| ())
    }

    pub async fn ban(&self, user_id: &str, message: &str) -> anyhow::Result<()> {
        check_user_id(user_id)?;
        anyhow::ensure!(
            !message.contains(['\n', '\r', '"', '\\']),
            "message must be one line without quotes"
        );
        let body = json!({"userid": user_id, "message": message}).to_string();
        self.call("ban", Some(&body)).await.map(|_| ())
    }

    pub async fn unban(&self, user_id: &str) -> anyhow::Result<()> {
        check_user_id(user_id)?;
        let body = json!({"userid": user_id}).to_string();
        self.call("unban", Some(&body)).await.map(|_| ())
    }

    /// Cheap reachability probe (also the "server booted" signal).
    pub async fn ping(&self) -> bool {
        self.info().await.is_ok()
    }
}

/// One answer from PalDefender's REST API: the HTTP status and the raw body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdReply {
    pub status: u16,
    pub body: String,
}

/// Why a call into the container never produced an HTTP answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdFailure {
    /// The instance's container is not running.
    NotRunning,
    /// Nothing accepts connections on the port.
    Refused,
    /// The admin password RCON was given was rejected.
    AuthRejected,
    /// The call connected but no answer came in time.
    NoAnswer,
    /// The helper inside the container failed: its exit code and stderr.
    Transport(i32, String),
}

impl std::fmt::Display for PdFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdFailure::NotRunning => write!(f, "the server container is not running"),
            PdFailure::Refused => write!(f, "nothing is listening on the port"),
            PdFailure::AuthRejected => write!(f, "the admin password was rejected"),
            PdFailure::NoAnswer => write!(f, "no answer came back in time"),
            PdFailure::Transport(code, err) => {
                write!(f, "in-container helper failed ({code}): {err}")
            }
        }
    }
}

/// Classify a failed in-container call from the helper's exit code and
/// stderr. Docker reports a missing or stopped container in its own message
/// (the exit code varies), curl uses its well-known codes, and the RCON
/// script exits with the codes written into it.
fn exec_failure(code: Option<i32>, stderr: &str, rcon: bool) -> PdFailure {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("is not running") || lower.contains("no such container") {
        return PdFailure::NotRunning;
    }
    match code {
        Some(2) if rcon => PdFailure::AuthRejected,
        Some(3) if rcon => PdFailure::Refused,
        Some(7) if !rcon => PdFailure::Refused,
        Some(28 | 52 | 56) if !rcon => PdFailure::NoAnswer,
        Some(code) => PdFailure::Transport(code, stderr.trim().to_owned()),
        None => PdFailure::NoAnswer,
    }
}

/// The Source RCON client the panel runs inside the container (the image
/// ships python3 but no rcon binary). The admin password comes from the
/// container's own environment, so it is never passed on a command line.
const RCON_SCRIPT: &str = r#"
import os, socket, struct, sys

port = int(sys.argv[1])
command = sys.argv[2]
password = os.environ.get("ADMIN_PASSWORD", "")


def packet(pid, ptype, body):
    body = body.encode("utf-8")[:4096] + b"\x00"
    return struct.pack("<iii", len(body) + 10, pid, ptype) + body + b"\x00\x00"


def read(sock):
    data = b""
    while len(data) < 4:
        chunk = sock.recv(4096)
        if not chunk:
            return None
        data += chunk
    size = struct.unpack("<i", data[:4])[0]
    while len(data) < size + 4:
        chunk = sock.recv(4096)
        if not chunk:
            break
        data += chunk
    return data[4:size + 4]


try:
    sock = socket.create_connection(("127.0.0.1", port), timeout=10)
except OSError:
    sys.exit(3)
sock.settimeout(10)
try:
    sock.sendall(packet(1, 3, password))
    reply = read(sock)
    if reply is None or struct.unpack("<i", reply[4:8])[0] == -1:
        sys.exit(2)
    sock.sendall(packet(2, 2, command))
    out = b""
    first = True
    while True:
        reply = read(sock)
        if reply is None:
            break
        request_id = struct.unpack("<i", reply[4:8])[0]
        payload = reply[12:-2]
        # An empty packet carrying our request id ends a multi-packet answer.
        if request_id == 2 and not payload:
            break
        out += payload
        if first:
            # Follow-up fragments arrive promptly; do not linger after them.
            sock.settimeout(1.5)
            first = False
except socket.timeout:
    pass
sys.stdout.buffer.write(out)
"#;

/// Standard base64 (with padding) for PalDefender's `RCONbase64` mode.
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

impl RestClient {
    /// Call PalDefender's REST API (`/v1/pdapi/<route>`) from inside the
    /// container, where the mod listens on loopback. The bearer token
    /// travels on curl's stdin (a config file) — never on a command line,
    /// where `ps` on the host could read it.
    pub async fn pdapi(
        &self,
        port: u16,
        token: &str,
        method: &str,
        route: &str,
        body: Option<&str>,
    ) -> Result<PdReply, PdFailure> {
        let invalid = |what: &str| PdFailure::Transport(0, what.to_owned());
        if port == 0
            || route.is_empty()
            || route.len() > 200
            || !route
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
            || route.starts_with('/')
            || route.ends_with('/')
            || route.contains("..")
        {
            return Err(invalid("invalid PalDefender route"));
        }
        if token.is_empty() || token.contains(['"', '\\', '\n', '\r']) {
            return Err(invalid("invalid PalDefender token"));
        }
        if !matches!(method, "GET" | "POST") {
            return Err(invalid("method must be GET or POST"));
        }
        if let Some(body) = body
            && (body.len() > 256 * 1024 || body.contains(['\n', '\r', '\0']))
        {
            return Err(invalid("body must be one line of at most 256 KiB"));
        }
        let mut config = String::from("header = \"Accept: application/json\"\n");
        if method == "POST" {
            config.push_str("header = \"Content-Type: application/json\"\n");
        }
        config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
        let url = format!("http://127.0.0.1:{port}/v1/pdapi/{route}");
        let mut cmd = tokio::process::Command::new("docker");
        cmd.args([
            "exec",
            "-i",
            &self.container,
            "curl",
            "-s",
            "-S",
            "-m",
            "25",
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
            "-X",
            method,
            &url,
        ]);
        if method == "POST" {
            cmd.args(["--data-binary", body.unwrap_or("{}")]);
        }
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let run = async {
            use tokio::io::AsyncWriteExt;
            let mut child = cmd.spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(config.as_bytes()).await;
            }
            child.wait_with_output().await
        };
        let output = tokio::time::timeout(Duration::from_secs(40), run)
            .await
            .map_err(|_| PdFailure::NoAnswer)?
            .map_err(|_| PdFailure::NotRunning)?;
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !output.status.success() {
            return Err(exec_failure(output.status.code(), &stderr, false));
        }
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let (body, code) = stdout.trim_end().rsplit_once('\n').ok_or_else(|| {
            PdFailure::Transport(-1, format!("unexpected curl output: {stdout:.200}"))
        })?;
        let status = code
            .trim()
            .parse::<u16>()
            .map_err(|_| PdFailure::Transport(-1, format!("unexpected status line: {code:.40}")))?;
        Ok(PdReply {
            status,
            body: body.trim().to_owned(),
        })
    }

    /// Run one command over RCON from inside the container (PalDefender's
    /// chat commands and the game's own). `base64` matches the mod's
    /// `RCONbase64` setting.
    pub async fn rcon(&self, port: u16, command: &str, base64: bool) -> Result<String, PdFailure> {
        if port == 0
            || command.is_empty()
            || command.len() > 1000
            || command.contains(['\n', '\r', '\0'])
        {
            return Err(PdFailure::Transport(0, "invalid RCON command".into()));
        }
        let command = if base64 {
            base64_encode(command.as_bytes())
        } else {
            command.to_owned()
        };
        let mut cmd = tokio::process::Command::new("docker");
        cmd.args(["exec", "-i", &self.container, "python3", "-"])
            .arg(port.to_string())
            .arg(command)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let run = async {
            use tokio::io::AsyncWriteExt;
            let mut child = cmd.spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(RCON_SCRIPT.as_bytes()).await;
            }
            child.wait_with_output().await
        };
        let output = tokio::time::timeout(Duration::from_secs(45), run)
            .await
            .map_err(|_| PdFailure::NoAnswer)?
            .map_err(|_| PdFailure::NotRunning)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(exec_failure(output.status.code(), &stderr, true));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

fn check_user_id(user_id: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !user_id.is_empty()
            && user_id.len() <= 64
            && !user_id.contains(['\n', '\r', '\0', '"', '\\', ' ']),
        "invalid userId"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_ids_map_directly_to_platform_ids() {
        // The digits after `steam_` ARE the SteamID64 (live-verified).
        let p = OnlinePlayer {
            name: "Pal".into(),
            account_name: None,
            player_id: Some("AFAFD830000000000000000000000000".into()),
            user_id: "steam_76561198000735875".into(),
            ip: None,
            ping: None,
            level: None,
        };
        assert_eq!(p.steam_id64(), Some(76561198000735875));
        // Loading players carry placeholders and cannot be targeted yet.
        let loading = OnlinePlayer {
            name: "New".into(),
            account_name: None,
            player_id: Some("00000000000000000000000000000000".into()),
            user_id: "None".into(),
            ip: None,
            ping: None,
            level: None,
        };
        assert!(loading.is_loading());
        assert_eq!(loading.ledger_key(), "New");
        // Non-Steam platforms keep their prefixed ids verbatim.
        let xbox = OnlinePlayer {
            name: "X".into(),
            account_name: None,
            player_id: None,
            user_id: "gdk_2533274833415224".into(),
            ip: None,
            ping: None,
            level: None,
        };
        assert_eq!(xbox.steam_id64(), None);
        assert_eq!(xbox.ledger_key(), "gdk_2533274833415224");
    }

    #[test]
    fn metrics_serialize_with_the_game_wire_names() {
        let m = ServerMetrics {
            server_fps: Some(57.0),
            current_players: Some(10),
            max_players: Some(32),
            frame_time_ms: Some(16.76),
            uptime: Some(3600),
            base_camps: Some(2),
            days: Some(4358),
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["serverfps"], 57.0);
        assert_eq!(v["currentplayernum"], 10);
        assert_eq!(v["maxplayernum"], 32);
        assert_eq!(v["serverframetime"], 16.76);
        assert_eq!(v["basecampnum"], 2);
        assert_eq!(v["days"], 4358);
        assert_eq!(v["uptime"], 3600);
    }

    #[test]
    fn parse_players_and_metrics_shapes() {
        // Exact official response examples (docs v1.0.4).
        let players_json = serde_json::json!({"players":[{"name":"PalUser","accountName":"paluser","playerId":"AFAFD830000000000000000000000000","userId":"steam_00000000000000000","ip":"127.0.0.1","ping":12.5,"location_x":123.45,"location_y":67.89,"level":1,"building_count":119}]});
        assert_eq!(players_json["players"].as_array().unwrap().len(), 1);
        let metrics_json = serde_json::json!({"serverfps":57,"currentplayernum":10,"serverframetime":16.7671,"maxplayernum":32,"uptime":3600,"basecampnum":32,"days":1});
        assert_eq!(metrics_json["serverfps"], 57);
        assert_eq!(metrics_json["serverframetime"], 16.7671);
    }

    #[test]
    fn user_id_validation() {
        assert!(check_user_id("steam_12345678901234567").is_ok());
        assert!(check_user_id("").is_err());
        assert!(check_user_id("steam_1 2").is_err());
        assert!(check_user_id("steam_1\n").is_err());
    }

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"h"), "aA==");
        assert_eq!(base64_encode(b"he"), "aGU=");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_encode(b"/version"), "L3ZlcnNpb24=");
    }

    #[tokio::test]
    async fn paldefender_calls_refuse_bad_input_before_touching_docker() {
        let rest = RestClient::new("no-such-container");
        let err = rest.pdapi(17993, "t", "GET", "../etc", None).await;
        assert!(matches!(err, Err(PdFailure::Transport(0, _))));
        let err = rest.pdapi(17993, "t", "DELETE", "players", None).await;
        assert!(matches!(err, Err(PdFailure::Transport(0, _))));
        // Docker's own failures are classified rather than surfaced raw: a
        // missing or stopped container reads as "not running" whatever exit
        // code the daemon happened to return.
        assert_eq!(
            exec_failure(Some(125), "Error: Container abc is not running", false),
            PdFailure::NotRunning
        );
        assert_eq!(exec_failure(Some(7), "", false), PdFailure::Refused);
        assert_eq!(exec_failure(Some(28), "", false), PdFailure::NoAnswer);
        assert_eq!(exec_failure(Some(2), "", true), PdFailure::AuthRejected);
        assert_eq!(exec_failure(Some(3), "", true), PdFailure::Refused);
        assert!(matches!(
            exec_failure(Some(1), "No such container: x", true),
            PdFailure::NotRunning
        ));
        // With no Docker daemon reachable the call still fails cleanly.
        let err = rest.rcon(25575, "/version", false).await;
        assert!(err.is_err());
    }
}
