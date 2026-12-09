//! `GET /settings`: the panel's own configuration, filtered to what the
//! caller may read.

use omnipal_core::config::Config;
use serde_json::{Value, json};

/// Keys every signed-in account may read: the panel's identity, its feature
/// switches and its console limits — what the About page shows.
const SETTINGS_PUBLIC: &[&str] = &[
    "app_name",
    "api_prefix",
    "debug",
    "docker_allow_host_mounts",
    "backup_hooks_enabled",
    "host_reserve_mb",
    "ws_heartbeat_interval",
    "console_max_lines",
    "console_max_bytes",
    "console_max_line_bytes",
    "console_journal_bytes",
];

/// The configuration as JSON for one caller. `secret_key` never leaves the
/// server. Without `full` (the caller holds no `SETTINGS_VIEW`) only the
/// non-sensitive keys are kept; the paths, bind address, port, origins and
/// image stay with the grant.
pub(super) fn settings_view(config: &Config, full: bool) -> Value {
    let mut v = serde_json::to_value(config).unwrap_or_else(|_| json!({}));
    if let Some(v) = v.as_object_mut() {
        v.remove("secret_key");
        if !full {
            v.retain(|k, _| SETTINGS_PUBLIC.contains(&k.as_str()));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_view_has_everything_but_the_secret() {
        let v = settings_view(&Config::default(), true);
        let o = v.as_object().expect("object");
        assert!(!o.contains_key("secret_key"));
        for key in SETTINGS_PUBLIC.iter().copied() {
            assert!(o.contains_key(key), "{key} missing from the full view");
        }
        for key in ["host", "port", "data_dir", "cors_origins", "docker_image"] {
            assert!(o.contains_key(key), "{key} missing from the full view");
        }
    }

    #[test]
    fn plain_accounts_get_the_public_part_only() {
        let v = settings_view(&Config::default(), false);
        let o = v.as_object().expect("object");
        assert_eq!(o.len(), SETTINGS_PUBLIC.len());
        assert!(!o.contains_key("secret_key"));
        assert!(!o.contains_key("data_dir"));
        assert!(!o.contains_key("host"));
        assert!(!o.contains_key("cors_origins"));
        assert_eq!(o["app_name"], json!("OmniPal"));
        assert_eq!(o["api_prefix"], json!("/api/v1"));
        assert_eq!(o["backup_hooks_enabled"], json!(false));
    }
}
