//! The environment contract between the panel and the
//! psp-palworld-server container.
//!
//! The panel owns `PalWorldSettings.ini` and `Engine.ini` directly, so the
//! config-generation behavior of the game image is switched off
//! (`DISABLE_GENERATE_SETTINGS`, `DISABLE_GENERATE_ENGINE`). Everything else
//! the image's `start.sh` needs — ports, UE4SS, the REST CLI credentials —
//! comes in as environment variables. The ini file is the source of truth
//! for game settings; the env carries only what the image's own scripts
//! read.

use crate::palworld::flags::LaunchFlags;
use crate::palworld::settings::WorldSettings;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// psp's own update switches for one container start. The panel updates
/// the game files itself before launching (`palworld::steam_update`), so
/// launches pass `Keep`; `Update` only remains as the never-installed
/// safety net in `server::docker`, where there is no manifest to lose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    /// `UPDATE_ON_BOOT=false`: start with the installed build (default).
    #[default]
    Keep,
    /// One-shot `UPDATE_ON_BOOT=true`: SteamCMD validates/updates first.
    Update,
    /// Update with `-beta insiderprogram` (psp's INSTALL_BETA_INSIDER).
    Beta,
    /// Lock to a specific depot manifest (needs Steam credentials in the
    /// instance config; psp's TARGET_MANIFEST_ID).
    Manifest(String),
}

/// Everything the panel passes to `docker run` for one game container.
#[derive(Clone, Debug)]
pub struct ContainerEnv {
    pub puid: u32,
    pub pgid: u32,
    pub timezone: String,
    pub game_port: u16,
    pub query_port: u16,
    pub flags: LaunchFlags,
    pub enable_ue4ss: bool,
    pub ue4ss_version: String,
    pub ue4ss_force_update: bool,
    pub log_filter: bool,
    pub log_format: String,
    pub discord_webhook_url: Option<String>,
    pub update_mode: UpdateMode,
    /// Steam credentials for pinned-manifest downloads (psp needs them only
    /// for TARGET_MANIFEST_ID installs).
    pub steam_username: Option<String>,
    pub steam_password: Option<String>,
}

impl ContainerEnv {
    /// Render the `-e` pairs. `rest` credentials come from the ini the panel
    /// itself writes, so `rest-cli` inside the container authenticates the
    /// same way the panel expects.
    pub fn pairs(
        &self,
        settings: &WorldSettings,
        admin_password: &str,
    ) -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = BTreeMap::new();
        let mut set = |k: &str, v: String| {
            env.insert(k.to_owned(), v);
        };
        set("PUID", self.puid.to_string());
        set("PGID", self.pgid.to_string());
        set("TZ", self.timezone.clone());
        set("PORT", self.game_port.to_string());
        if self.query_port > 0 {
            set("QUERY_PORT", self.query_port.to_string());
        }
        set("MULTITHREADING", self.flags.multithreading.to_string());
        set("COMMUNITY", self.flags.community.to_string());
        // The panel owns the ini files; the image must not regenerate them.
        set("DISABLE_GENERATE_SETTINGS", "true".into());
        set("DISABLE_GENERATE_ENGINE", "true".into());
        // psp's rest-cli needs these to reach the game REST API locally.
        set("REST_API_ENABLED", "true".into());
        set("REST_API_PORT", settings.rest_api_port().to_string());
        set("ADMIN_PASSWORD", admin_password.to_owned());
        // The panel runs its own player tracking, backups, and update flow.
        set("ENABLE_PLAYER_LOGGING", "false".into());
        set("BACKUP_ENABLED", "false".into());
        set("AUTO_UPDATE_ENABLED", "false".into());
        set("AUTO_REBOOT_ENABLED", "false".into());
        set(
            "UPDATE_ON_BOOT",
            (self.update_mode != UpdateMode::Keep).to_string(),
        );
        if matches!(self.update_mode, UpdateMode::Beta) {
            set("INSTALL_BETA_INSIDER", "true".into());
        } else {
            set("INSTALL_BETA_INSIDER", "false".into());
        }
        if let UpdateMode::Manifest(id) = &self.update_mode {
            set("TARGET_MANIFEST_ID", id.clone());
            if let (Some(u), Some(p)) = (&self.steam_username, &self.steam_password) {
                set("STEAM_USERNAME", u.clone());
                set("STEAM_PASSWORD", p.clone());
            }
        }
        set("ENABLE_UE4SS", self.enable_ue4ss.to_string());
        if self.enable_ue4ss {
            set("UE4SS_VERSION", self.ue4ss_version.clone());
            set("UE4SS_FORCE_UPDATE", self.ue4ss_force_update.to_string());
        }
        set("LOG_FILTER_ENABLED", self.log_filter.to_string());
        set("LOG_FORMAT_TYPE", self.log_format.clone());
        if let Some(url) = &self.discord_webhook_url {
            set("DISCORD_WEBHOOK_URL", url.clone());
        }
        env
    }

    /// The env for the UI (secrets redacted).
    pub fn to_json(&self, settings: &WorldSettings, admin_password: &str) -> Value {
        let mut items = Vec::new();
        for (k, v) in self.pairs(settings, admin_password) {
            let secret = k.contains("PASSWORD");
            items.push(json!({
                "key": k,
                "value": if secret && !v.is_empty() { "••••••".to_string() } else { v },
                "secret": secret,
            }));
        }
        json!(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ContainerEnv {
        ContainerEnv {
            puid: 1000,
            pgid: 1000,
            timezone: "UTC".into(),
            game_port: 8211,
            query_port: 27015,
            flags: LaunchFlags::default(),
            enable_ue4ss: true,
            ue4ss_version: crate::palworld::ue4ss::DEFAULT_UE4SS_VERSION.into(),
            ue4ss_force_update: false,
            log_filter: true,
            log_format: "default".into(),
            discord_webhook_url: None,
            update_mode: UpdateMode::Keep,
            steam_username: None,
            steam_password: None,
        }
    }

    #[test]
    fn pairs_carry_the_image_contract() {
        let settings = WorldSettings::seed("Pal HQ", "pw", 16, 8211);
        let env = sample().pairs(&settings, "pw");
        assert_eq!(env.get("PUID").map(String::as_str), Some("1000"));
        assert_eq!(env.get("PORT").map(String::as_str), Some("8211"));
        assert_eq!(env.get("QUERY_PORT").map(String::as_str), Some("27015"));
        assert_eq!(
            env.get("DISABLE_GENERATE_SETTINGS").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("DISABLE_GENERATE_ENGINE").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("REST_API_ENABLED").map(String::as_str),
            Some("true")
        );
        assert_eq!(env.get("REST_API_PORT").map(String::as_str), Some("8212"));
        assert_eq!(env.get("ADMIN_PASSWORD").map(String::as_str), Some("pw"));
        assert_eq!(
            env.get("ENABLE_PLAYER_LOGGING").map(String::as_str),
            Some("false")
        );
        assert_eq!(env.get("BACKUP_ENABLED").map(String::as_str), Some("false"));
        assert_eq!(env.get("UPDATE_ON_BOOT").map(String::as_str), Some("false"));
        assert_eq!(env.get("ENABLE_UE4SS").map(String::as_str), Some("true"));
        assert_eq!(env.get("UE4SS_VERSION").map(String::as_str), Some("4.0.0"));
    }

    #[test]
    fn update_modes_set_the_psp_switches() {
        let settings = WorldSettings::seed("x", "p", 16, 8211);
        let mut env = sample();
        env.update_mode = UpdateMode::Update;
        assert_eq!(
            env.pairs(&settings, "p")
                .get("UPDATE_ON_BOOT")
                .map(String::as_str),
            Some("true")
        );
        env.update_mode = UpdateMode::Beta;
        let pairs = env.pairs(&settings, "p");
        assert_eq!(
            pairs.get("INSTALL_BETA_INSIDER").map(String::as_str),
            Some("true")
        );
        env.update_mode = UpdateMode::Manifest("123".into());
        let pairs = env.pairs(&settings, "p");
        assert_eq!(
            pairs.get("TARGET_MANIFEST_ID").map(String::as_str),
            Some("123")
        );
        // Manifest installs without credentials pass none through.
        assert!(!pairs.contains_key("STEAM_USERNAME"));
        env.steam_username = Some("user".into());
        env.steam_password = Some("pass".into());
        let pairs = env.pairs(&settings, "p");
        assert_eq!(
            pairs.get("STEAM_USERNAME").map(String::as_str),
            Some("user")
        );
    }

    #[test]
    fn secrets_are_redacted_in_the_ui_view() {
        let settings = WorldSettings::seed("x", "hunter2", 16, 8211);
        let view = sample().to_json(&settings, "hunter2");
        let admin = view
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["key"] == "ADMIN_PASSWORD")
            .unwrap();
        assert_eq!(admin["value"], "••••••");
        assert_eq!(admin["secret"], true);
    }
}
