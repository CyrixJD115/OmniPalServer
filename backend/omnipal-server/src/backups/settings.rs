//! Backup settings document: defaults, shallow merge, and validation.

use omnipal_core::error::{ApiError, Result};
use serde_json::{Value, json};

use super::types::Hooks;

pub(super) fn defaults() -> Value {
    json!({
        "manual": {"verify": true, "prefix": "manual_backup", "export_folder": "", "compression": "deflate", "dry_run": false, "save_first": true},
        "auto": {"enabled": false, "interval_minutes": 60, "keep_count": 10, "keep_days": 0, "trash_days": 7, "skip_if_idle": false, "verify": true, "export_folder": "", "compression": "deflate", "save_first": true,
                 "include_configs": true, "include_whitelist_bans": true, "include_mods": false},
        "pre_post": {"before": [], "after": []}
    })
}
pub(super) fn merge(base: &mut Value, patch: &Value) {
    if let (Some(a), Some(b)) = (base.as_object_mut(), patch.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}
pub(super) fn validate_settings(value: &Value) -> Result<()> {
    let hooks: Hooks = serde_json::from_value(value["pre_post"].clone())
        .map_err(|e| ApiError::bad(e.to_string()))?;
    hooks.validate()?;
    let auto = &value["auto"];
    if !auto["interval_minutes"]
        .as_u64()
        .is_some_and(|n| (1..=525600).contains(&n))
        || !auto["keep_count"]
            .as_u64()
            .is_some_and(|n| (1..=10000).contains(&n))
    {
        return Err(ApiError::bad("Invalid backup interval or retention count"));
    }
    for key in ["keep_days", "trash_days"] {
        if !auto[key].as_u64().is_some_and(|n| n <= 3650) {
            return Err(ApiError::bad(format!("auto.{key} must be 0..3650 days")));
        }
    }
    for section in ["auto", "manual"] {
        if !["deflate", "store"].contains(&value[section]["compression"].as_str().unwrap_or("")) {
            return Err(ApiError::bad("Invalid compression"));
        }
    }
    // Optional archive sections; missing keys fall back to the defaults.
    for key in ["include_configs", "include_whitelist_bans", "include_mods"] {
        if !value["auto"][key].is_null() && !value["auto"][key].is_boolean() {
            return Err(ApiError::bad(format!("auto.{key} must be true or false")));
        }
    }
    Ok(())
}
