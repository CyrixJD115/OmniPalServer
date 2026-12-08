//! PalDefender integration: the anti-cheat mod's own files and APIs.
//!
//! Everything here is inert unless the mod is installed. Detection is
//! `Win64/PalDefender.dll` plus a proxy DLL beside it — without the proxy
//! the game never loads the mod (it can go missing when files are copied
//! between volumes). Layout, relative to the instance's `Win64`:
//!
//! ```text
//! PalDefender.dll, d3d9.dll | version.dll       the mod and its proxy
//! PalDefender/                                 generated on the mod's first start
//! ├── Config.json          settings (the mod writes this file back itself)
//! ├── Banlist.json         ban records (users and IPs)
//! ├── WhiteList.json       join whitelist
//! ├── Pals/Templates/*.json    PalTemplate files
//! ├── Pals/Summons/*.json      PalSummon files
//! ├── Pals/ImportRules/*.json
//! ├── Logs/*.log               (+ Logs/RESTAPI/*.log for the REST API)
//! └── RESTAPI/
//!     ├── RESTConfig.json  { "Enabled": bool, "Port": number, … }
//!     └── Tokens/*.json    { Name, Token, Permissions } — the mod ignores
//!                           `TokenExample.json`
//! ```
//!
//! The REST API (`/v1/pdapi/*`, default port 17993, Bearer token) and RCON
//! are reached from inside the container; see [`super::rest::RestClient`].
//! Only `Enabled` is documented for `RESTConfig.json`, so every other key
//! the mod wrote there is carried through untouched on each edit.

use omnipal_core::files::atomic_write_shared;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// PalDefender's documented default REST port.
pub const DEFAULT_REST_PORT: u16 = 17993;
/// Name of the token file the panel creates for its own calls.
pub const PANEL_TOKEN: &str = "OmniPalServer";
/// The example token the mod generates and then ignores.
const TOKEN_EXAMPLE: &str = "TokenExample";

const PROXY_DLLS: [&str; 8] = [
    "d3d9",
    "version",
    "d3d11",
    "dinput8",
    "dxgi",
    "winhttp",
    "winmm",
    "xinput1_3",
];

#[derive(Clone, Debug)]
pub struct PalDefender {
    win64: PathBuf,
}

impl PalDefender {
    pub fn new(win64: &Path) -> Self {
        Self {
            win64: win64.to_path_buf(),
        }
    }
    /// The mod's DLL sits in the server's `Win64`.
    pub fn installed(&self) -> bool {
        self.win64.join("PalDefender.dll").is_file()
    }
    /// The proxy DLL that makes the game load the mod. `None` while the DLL
    /// is present without one: installed, but it will not load.
    pub fn proxy_dll(&self) -> Option<&'static str> {
        PROXY_DLLS
            .iter()
            .find(|p| self.win64.join(format!("{p}.dll")).is_file())
            .copied()
    }
    /// Installed AND loadable: the DLL plus the proxy the game needs to
    /// load it.
    pub fn loadable(&self) -> bool {
        self.installed() && self.proxy_dll().is_some()
    }
    pub fn dir(&self) -> PathBuf {
        self.win64.join("PalDefender")
    }
    pub fn config_path(&self) -> PathBuf {
        self.dir().join("Config.json")
    }
    pub fn banlist_path(&self) -> PathBuf {
        self.dir().join("Banlist.json")
    }
    pub fn rest_config_path(&self) -> PathBuf {
        self.dir().join("RESTAPI").join("RESTConfig.json")
    }
    pub fn tokens_dir(&self) -> PathBuf {
        self.dir().join("RESTAPI").join("Tokens")
    }
    pub fn logs_dir(&self, rest: bool) -> PathBuf {
        let logs = self.dir().join("Logs");
        if rest { logs.join("RESTAPI") } else { logs }
    }

    // ---- REST API configuration ----

    pub fn read_rest_config(&self) -> RestConfig {
        let path = self.rest_config_path();
        let raw = read_json(&path)
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        RestConfig {
            exists: path.is_file(),
            enabled: matches!(raw.get("Enabled"), Some(Value::Bool(true)))
                || raw["Enabled"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("true")),
            port: raw["Port"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p != 0)
                .unwrap_or(DEFAULT_REST_PORT),
            raw,
        }
    }

    /// Set `Enabled` and/or `Port`, keeping every other key the mod wrote.
    pub async fn write_rest_config(
        &self,
        enabled: Option<bool>,
        port: Option<u16>,
    ) -> anyhow::Result<RestConfig> {
        let mut raw = self.read_rest_config().raw;
        if let Some(enabled) = enabled {
            raw["Enabled"] = json!(enabled);
        }
        if let Some(port) = port {
            anyhow::ensure!(port != 0, "the REST port must be 1..65535");
            raw["Port"] = json!(port);
        }
        let dir = self.dir().join("RESTAPI");
        tokio::fs::create_dir_all(&dir).await?;
        atomic_write_shared(&self.rest_config_path(), pretty(&raw)?.as_bytes()).await?;
        Ok(self.read_rest_config())
    }

    pub fn list_tokens(&self) -> Vec<RestToken> {
        let Ok(entries) = std::fs::read_dir(self.tokens_dir()) else {
            return Vec::new();
        };
        let mut out: Vec<RestToken> = entries
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
            .filter_map(|e| {
                let name = e.path().file_stem()?.to_string_lossy().into_owned();
                let raw = read_json(&e.path())?;
                Some(RestToken {
                    example: name.eq_ignore_ascii_case(TOKEN_EXAMPLE),
                    token: raw["Token"].as_str().map(str::to_owned),
                    name,
                    permissions: permissions_of(&raw),
                })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Create a token file and return it together with the secret, which is
    /// shown exactly once. `permissions` may be a string or an array, as the
    /// mod accepts both; the default is full access.
    pub async fn create_token(
        &self,
        name: Option<&str>,
        permissions: Option<&Value>,
    ) -> anyhow::Result<RestToken> {
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(PANEL_TOKEN);
        omnipal_core::files::component(name).map_err(|e| anyhow::anyhow!(e.message))?;
        anyhow::ensure!(
            !name.eq_ignore_ascii_case(TOKEN_EXAMPLE),
            "the mod ignores a token file named {TOKEN_EXAMPLE}.json — pick another name"
        );
        anyhow::ensure!(name.len() <= 64, "token names are at most 64 characters");
        let path = self.tokens_dir().join(format!("{name}.json"));
        anyhow::ensure!(!path.exists(), "a token named '{name}' already exists");
        let perms = permissions_of(&json!({
            "Permissions": permissions.cloned().unwrap_or_else(|| json!(["REST.*"]))
        }));
        anyhow::ensure!(!perms.is_empty(), "a token needs at least one permission");
        anyhow::ensure!(
            perms.iter().all(|p| {
                !p.is_empty()
                    && p.len() <= 64
                    && p.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '*' | '-'))
            }),
            "permissions look like REST.Players.Read or REST.*"
        );
        // 64 characters of 256-bit entropy, the shape of the mod's own example.
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let doc = json!({ "Name": name, "Token": token, "Permissions": perms });
        tokio::fs::create_dir_all(self.tokens_dir()).await?;
        atomic_write_shared(&path, pretty(&doc)?.as_bytes()).await?;
        Ok(RestToken {
            name: name.to_owned(),
            permissions: perms,
            example: false,
            token: Some(token),
        })
    }

    /// Delete a token file. The mod's example is left alone.
    pub async fn delete_token(&self, name: &str) -> anyhow::Result<bool> {
        omnipal_core::files::component(name).map_err(|e| anyhow::anyhow!(e.message))?;
        anyhow::ensure!(
            !name.eq_ignore_ascii_case(TOKEN_EXAMPLE),
            "{TOKEN_EXAMPLE}.json is the mod's own example and is never a live token"
        );
        let path = self
            .tokens_dir()
            .join(format!("{}.json", name.trim_end_matches(".json")));
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    // ---- Config.json ----

    /// The mod's `Config.json` as an object; `None` until its first start.
    pub fn read_config(&self) -> Option<Value> {
        read_json(&self.config_path()).filter(Value::is_object)
    }

    /// Merge `values` into `Config.json`. A value must have the same JSON
    /// type as the one it replaces — the mod parses each key in one shape —
    /// and unknown keys are refused, because the mod rewrites the file and
    /// would silently drop them. Returns the saved document and the keys
    /// that changed.
    pub async fn patch_config(
        &self,
        values: &Map<String, Value>,
    ) -> anyhow::Result<(Value, Vec<String>)> {
        let Some(current) = self.read_config() else {
            anyhow::bail!(
                "PalDefender has not written its Config.json yet — start the server once with \
                 the mod installed"
            );
        };
        let mut next = current.clone();
        let mut changed = Vec::new();
        for (key, value) in values {
            if key == "version" {
                anyhow::bail!("'version' is maintained by PalDefender itself");
            }
            let Some(old) = current.get(key) else {
                anyhow::bail!("'{key}' is not a PalDefender setting");
            };
            anyhow::ensure!(same_shape(old, value), "'{key}' must stay a {}", shape(old));
            if old != value {
                next[key] = value.clone();
                changed.push(key.clone());
            }
        }
        if !changed.is_empty() {
            atomic_write_shared(&self.config_path(), pretty(&next)?.as_bytes()).await?;
        }
        Ok((next, changed))
    }

    // ---- Pal templates, summons and import rules ----

    pub fn list_pals(&self, kind: PalsKind) -> Vec<PalsFile> {
        let dir = self.dir().join("Pals").join(kind.dir_name());
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<PalsFile> = entries
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                let name = e.path().file_stem()?.to_string_lossy().into_owned();
                Some(PalsFile {
                    example: name.starts_with("Example"),
                    json: read_json(&e.path()).filter(Value::is_object),
                    name,
                    size: meta.len(),
                    modified: meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0.0, |d| d.as_secs_f64()),
                })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Write one Pal file from raw JSON text (must parse to an object).
    pub async fn save_pal(
        &self,
        kind: PalsKind,
        name: &str,
        content: &str,
    ) -> anyhow::Result<Value> {
        let name = name.trim().trim_end_matches(".json");
        omnipal_core::files::component(name).map_err(|e| anyhow::anyhow!(e.message))?;
        anyhow::ensure!(!name.is_empty(), "a Pal file needs a name");
        anyhow::ensure!(content.len() <= 1024 * 1024, "Pal files are at most 1 MiB");
        let doc: Value =
            serde_json::from_str(content).map_err(|e| anyhow::anyhow!("not valid JSON: {e}"))?;
        anyhow::ensure!(doc.is_object(), "a Pal file must be a JSON object");
        let dir = self.dir().join("Pals").join(kind.dir_name());
        tokio::fs::create_dir_all(&dir).await?;
        atomic_write_shared(&dir.join(format!("{name}.json")), pretty(&doc)?.as_bytes()).await?;
        Ok(doc)
    }

    pub async fn delete_pal(&self, kind: PalsKind, name: &str) -> anyhow::Result<bool> {
        omnipal_core::files::component(name).map_err(|e| anyhow::anyhow!(e.message))?;
        let path = self
            .dir()
            .join("Pals")
            .join(kind.dir_name())
            .join(format!("{}.json", name.trim_end_matches(".json")));
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// The one-line facts the panel shows about the mod.
    pub fn status(&self) -> Value {
        let installed = self.installed();
        let proxy = self.proxy_dll();
        let rest = self.read_rest_config();
        let config = self.read_config();
        let tokens = self.list_tokens();
        json!({
            "installed": installed,
            // Installed and loadable are different facts: the proxy DLL is
            // what the game actually loads.
            "loadable": installed && proxy.is_some(),
            "proxy_dll": proxy,
            "configured": config.is_some(),
            "version": config.as_ref().and_then(|c| c["version"].as_str()),
            "rcon_base64": config.as_ref().is_some_and(|c| c["RCONbase64"] == true),
            "rest": {
                "exists": rest.exists,
                "enabled": rest.enabled,
                "port": rest.port,
                "tokens": tokens.iter().filter(|t| !t.example).count(),
            },
            "logs": {
                "main": self.logs_dir(false).is_dir(),
                "restapi": self.logs_dir(true).is_dir(),
            },
            "pals": {
                "templates": self.list_pals(PalsKind::Template).len(),
                "summons": self.list_pals(PalsKind::Summon).len(),
                "rules": self.list_pals(PalsKind::Rule).len(),
            },
        })
    }
}

/// `RESTAPI/RESTConfig.json` as the panel reads it.
#[derive(Clone, Debug)]
pub struct RestConfig {
    pub exists: bool,
    pub enabled: bool,
    pub port: u16,
    /// The whole document, including keys only the mod knows.
    pub raw: Value,
}

/// One token file under `RESTAPI/Tokens/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RestToken {
    /// File stem; also the token's `Name`.
    pub name: String,
    pub permissions: Vec<String>,
    /// The example the mod generates and ignores.
    pub example: bool,
    /// The secret — only filled in for callers that may use it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

fn permissions_of(raw: &Value) -> Vec<String> {
    match &raw["Permissions"] {
        Value::String(one) => vec![one.clone()],
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a token's permissions cover `required`. `REST.*` covers
/// everything, a wildcard prefix such as `REST.Punishments.*` covers its
/// family, and a narrower grant still covers the family it belongs to
/// (`REST.Messages.Send.PlayerChat` serves the `REST.Messages.Send` route).
pub fn token_allows(permissions: &[String], required: &str) -> bool {
    let required = required.to_ascii_lowercase();
    permissions.iter().any(|granted| {
        let granted = granted.trim().to_ascii_lowercase();
        granted == "rest.*"
            || granted == required
            || granted.ends_with('*') && required.starts_with(granted.trim_end_matches('*'))
            || granted.starts_with(&format!("{required}."))
    })
}

/// The panel permission that gates one PalDefender route, and the token
/// permission the mod requires for it. Mapped per route so a shared
/// instance still cannot do more through the proxy than the panel allows.
pub fn route_gate(route: &str) -> Option<(&'static str, &'static str)> {
    let mut parts = route.split('/');
    let head = parts.next().unwrap_or_default();
    let second = parts.next().unwrap_or_default();
    // (panel permission, PalDefender token permission)
    Some(match (head, second) {
        ("players", "") => ("PLAYERS_VIEW", "REST.Players.Read"),
        ("player", _) => ("PLAYERS_VIEW", "REST.Player.Read"),
        ("pals", _) => ("PLAYERS_VIEW", "REST.Pals.Read"),
        ("items", _) => ("PLAYERS_VIEW", "REST.Items.Read"),
        ("techs", _) => ("PLAYERS_VIEW", "REST.Techs.Read"),
        ("progression", _) => ("PLAYERS_VIEW", "REST.Progression.Read"),
        ("banlist", "") => ("PLAYERS_VIEW", "REST.Banlist.Read"),
        ("guilds", "") => ("PLAYERS_VIEW", "REST.Guilds.Read"),
        ("guild", _) => ("PLAYERS_VIEW", "REST.Guild.Read"),
        ("version", "") => ("SERVER_VIEW", "REST.Version.Read"),
        ("kick", _) => ("PLAYERS_KICK", "REST.Punishments.Kick"),
        ("ban", _) => ("PLAYERS_BAN", "REST.Punishments.Ban"),
        ("unban", _) => ("PLAYERS_BAN", "REST.Punishments.Unban"),
        ("banip", _) => ("PLAYERS_BAN", "REST.Punishments.BanIP"),
        ("unbanip", _) => ("PLAYERS_BAN", "REST.Punishments.UnbanIP"),
        ("Broadcast", "") => ("CONSOLE_SEND", "REST.Messages.Broadcast"),
        ("Alert", "") => ("CONSOLE_SEND", "REST.Messages.Alert"),
        ("SendPlayerMessage", "") => ("CONSOLE_SEND", "REST.Messages.Send"),
        ("give", "items") => ("MODS_MANAGE", "REST.Items.Give"),
        ("give", "pals") => ("MODS_MANAGE", "REST.Pals.Give"),
        ("give", "paltemplate") => ("MODS_MANAGE", "REST.PalTemplates.Give"),
        ("give", "paleggs") => ("MODS_MANAGE", "REST.PalEggs.Give"),
        ("give", "progression") => ("MODS_MANAGE", "REST.Progression.Give"),
        ("summon", "pal") => ("MODS_MANAGE", "REST.Summon.Pal"),
        ("summon", "npc") => ("MODS_MANAGE", "REST.Summon.NPC"),
        ("learntech", _) => ("MODS_MANAGE", "REST.Techs.Learn"),
        ("forgettech", _) => ("MODS_MANAGE", "REST.Techs.Forget"),
        ("deletebase", _) => ("MODS_MANAGE", "REST.Base.Delete"),
        ("ReloadConfig", "") => ("MODS_MANAGE", "REST.Reload.Config"),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PalsKind {
    Template,
    Summon,
    Rule,
}

impl PalsKind {
    pub fn dir_name(self) -> &'static str {
        match self {
            PalsKind::Template => "Templates",
            PalsKind::Summon => "Summons",
            PalsKind::Rule => "ImportRules",
        }
    }
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "template" | "templates" => Some(PalsKind::Template),
            "summon" | "summons" => Some(PalsKind::Summon),
            "rule" | "rules" => Some(PalsKind::Rule),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PalsFile {
    pub name: String,
    pub size: u64,
    pub modified: f64,
    /// The mod's own `Example*.json` files.
    pub example: bool,
    /// The parsed document; `None` when the file is not a JSON object.
    pub json: Option<Value>,
}

fn read_json(path: &Path) -> Option<Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

fn pretty(value: &Value) -> anyhow::Result<String> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    Ok(text)
}

fn shape(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Same JSON type, and for containers the same element type.
fn same_shape(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Number(_), Value::Number(_)) => true,
        (Value::Array(a), Value::Array(b)) => {
            a.is_empty() || b.iter().all(|v| a.iter().all(|e| same_shape(e, v)))
        }
        (Value::Object(_), Value::Object(b)) => b.values().all(Value::is_string),
        _ => std::mem::discriminant(old) == std::mem::discriminant(new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> (tempfile::TempDir, PalDefender) {
        let dir = tempfile::tempdir().unwrap();
        let win64 = dir.path().join("Win64");
        std::fs::create_dir_all(&win64).unwrap();
        std::fs::write(win64.join("PalDefender.dll"), b"MZ").unwrap();
        std::fs::write(win64.join("d3d9.dll"), b"MZ").unwrap();
        (dir, PalDefender::new(&win64))
    }

    #[test]
    fn installed_needs_the_proxy_dll_to_load() {
        let (dir, pd) = installed();
        assert!(pd.installed() && pd.loadable());
        assert_eq!(pd.proxy_dll(), Some("d3d9"));
        std::fs::remove_file(dir.path().join("Win64/d3d9.dll")).unwrap();
        // The DLL is there but the game will not load it (the migration bug).
        assert!(pd.installed());
        assert!(!pd.loadable());
        assert!(!PalDefender::new(&dir.path().join("elsewhere")).installed());
    }

    #[tokio::test]
    async fn rest_config_keeps_keys_only_the_mod_knows() {
        let (_dir, pd) = installed();
        let before = pd.read_rest_config();
        assert!(!before.exists && !before.enabled);
        assert_eq!(before.port, DEFAULT_REST_PORT);
        std::fs::create_dir_all(pd.dir().join("RESTAPI")).unwrap();
        std::fs::write(
            pd.rest_config_path(),
            br#"{"Enabled": false, "Port": 18000, "ConsoleLog": true, "CORS": "*"}"#,
        )
        .unwrap();
        let saved = pd.write_rest_config(Some(true), None).await.unwrap();
        assert!(saved.enabled);
        // An edit touches only what it names.
        assert_eq!(saved.raw["Port"], 18000);
        assert_eq!(saved.raw["ConsoleLog"], true);
        assert_eq!(saved.raw["CORS"], "*");
        assert_eq!(saved.port, 18000);
    }

    #[tokio::test]
    async fn tokens_are_created_listed_and_never_the_example() {
        let (_dir, pd) = installed();
        assert!(pd.list_tokens().is_empty());
        let full = pd.create_token(None, None).await.unwrap();
        assert_eq!(full.name, PANEL_TOKEN);
        assert_eq!(full.token.as_ref().unwrap().len(), 64);
        let narrow = pd
            .create_token(Some("map"), Some(&json!("REST.Players.Read")))
            .await
            .unwrap();
        assert_eq!(narrow.permissions, ["REST.Players.Read"]);
        assert_eq!(pd.list_tokens().len(), 2);
        std::fs::write(
            pd.tokens_dir().join("TokenExample.json"),
            br#"{"Name":"Example","Token":"x","Permissions":"REST.*"}"#,
        )
        .unwrap();
        assert!(pd.list_tokens().iter().any(|t| t.example));
        // Names the mod would ignore, or that escape the folder, are refused.
        assert!(pd.create_token(Some("TokenExample"), None).await.is_err());
        assert!(pd.create_token(Some("../evil"), None).await.is_err());
        assert!(
            pd.create_token(Some("OmniPalServer"), None).await.is_err(),
            "an existing token is never overwritten"
        );
        assert!(
            pd.create_token(Some("odd"), Some(&json!("not a permission list")))
                .await
                .is_err()
        );
        assert!(pd.delete_token("TokenExample").await.is_err());
        assert!(pd.delete_token("map").await.unwrap());
        assert!(!pd.delete_token("map").await.unwrap());
    }

    #[test]
    fn token_permissions_cover_routes() {
        assert!(token_allows(&["REST.*".into()], "REST.Punishments.Kick"));
        assert!(token_allows(
            &["rest.punishments.kick".into()],
            "REST.Punishments.Kick"
        ));
        assert!(token_allows(
            &["REST.Punishments.*".into()],
            "REST.Punishments.Kick"
        ));
        assert!(!token_allows(
            &["REST.Players.Read".into()],
            "REST.Punishments.Kick"
        ));
        // One of the six send permissions serves the messaging route.
        assert!(token_allows(
            &["REST.Messages.Send.PlayerChat".into()],
            "REST.Messages.Send"
        ));
    }

    #[tokio::test]
    async fn config_patches_keep_every_key_in_its_shape() {
        let (_dir, pd) = installed();
        std::fs::create_dir_all(pd.dir()).unwrap();
        std::fs::write(
            pd.config_path(),
            br#"{"version":"1.9.3","shouldKickCheaters":true,"chatMessageMaxLen":128,
                 "MOTD":["a","b","c"],"PalWebhooks":{"webhookURL_Chat":""},"treeLimiter":0.1}"#,
        )
        .unwrap();
        let mut patch = Map::new();
        patch.insert("shouldKickCheaters".into(), json!(false));
        patch.insert("chatMessageMaxLen".into(), json!(64));
        patch.insert("treeLimiter".into(), json!(2));
        patch.insert("MOTD".into(), json!(["one"]));
        let (saved, changed) = pd.patch_config(&patch).await.unwrap();
        assert_eq!(changed.len(), 4);
        assert_eq!(saved["shouldKickCheaters"], false);
        assert_eq!(saved["version"], "1.9.3");
        assert_eq!(saved["PalWebhooks"]["webhookURL_Chat"], "");
        // Same value: not a change.
        let same = Map::from_iter([("chatMessageMaxLen".to_owned(), json!(64))]);
        assert!(pd.patch_config(&same).await.unwrap().1.is_empty());
        for (key, bad) in [
            ("chatMessageMaxLen", json!("64")),
            ("shouldKickCheaters", json!("no")),
            ("MOTD", json!("one line")),
            ("MOTD", json!([1])),
            ("PalWebhooks", json!(["x"])),
            ("noSuchKey", json!(true)),
            ("version", json!("9.9.9")),
        ] {
            let patch = Map::from_iter([(key.to_owned(), bad)]);
            assert!(
                pd.patch_config(&patch).await.is_err(),
                "{key} must be refused"
            );
        }
    }

    #[tokio::test]
    async fn pal_files_are_validated_before_they_are_written() {
        let (_dir, pd) = installed();
        pd.save_pal(PalsKind::Template, "Tank", r#"{"PalID":"Pal_Anubis"}"#)
            .await
            .unwrap();
        let listed = pd.list_pals(PalsKind::Template);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].json.as_ref().unwrap()["PalID"], "Pal_Anubis");
        assert!(
            pd.save_pal(PalsKind::Summon, "bad", "not json")
                .await
                .is_err()
        );
        assert!(pd.save_pal(PalsKind::Summon, "arr", "[1]").await.is_err());
        assert!(pd.save_pal(PalsKind::Rule, "../x", "{}").await.is_err());
        assert!(pd.delete_pal(PalsKind::Template, "Tank").await.unwrap());
        assert!(pd.list_pals(PalsKind::Template).is_empty());
    }

    #[test]
    fn routes_map_to_panel_and_token_permissions() {
        assert_eq!(
            route_gate("players"),
            Some(("PLAYERS_VIEW", "REST.Players.Read"))
        );
        assert_eq!(
            route_gate("kick/steam_1"),
            Some(("PLAYERS_KICK", "REST.Punishments.Kick"))
        );
        assert_eq!(
            route_gate("give/pals/steam_1"),
            Some(("MODS_MANAGE", "REST.Pals.Give"))
        );
        assert_eq!(
            route_gate("Broadcast"),
            Some(("CONSOLE_SEND", "REST.Messages.Broadcast"))
        );
        // Undocumented or deprecated routes are not proxied at all.
        assert!(route_gate("give").is_none());
        assert!(route_gate("version/extra").is_none());
        assert!(route_gate("").is_none());
    }
}
