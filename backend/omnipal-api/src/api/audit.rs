//! Maps dispatched route segments to audit-log action, detail, and category.
use axum::http::Method;
use serde_json::Value;

use super::helpers::optional_string;

/// Requests the generic mutation trail must not record: read-only POSTs
/// (download tokens are minted for every WebSocket connect, download and
/// icon, and used to bury real changes) and routes whose handler already
/// writes its own, more specific entry (recording them twice).
pub(super) fn skip_generic_audit(p: &[&str]) -> bool {
    matches!(
        p,
        ["auth", "download-token"]
            // The route is `backups/<file>/verify`: three segments. A
            // fourth wildcard never matched, so every view-level verify was
            // recorded as a mutation.
            | ["backups", _, "verify"]
            | ["players", "action"]
            | ["players", "bans", ..]
            | ["whitelist", ..]
            | ["roles", ..]
            | ["settings", "panel"]
            // Audited by the handler, with the login choice.
            | ["server", "update"]
            // A read-only probe of the mod's REST API; its handlers name the
            // settings they change.
            | ["paldefender", "rest", "test"]
            | ["paldefender", ..]
    )
}

pub(super) fn audit_action(
    p: &[&str],
    method: &Method,
    b: &Value,
) -> (String, String, &'static str) {
    let detail = p.join("/");
    match p {
        ["server", "action"] => (
            format!("server:{}", optional_string(b, "action", "unknown")),
            detail,
            "server",
        ),
        ["server", "rest", api] => (
            format!("rest:{api}"),
            optional_string(b, "message", "").into(),
            "server",
        ),
        ["server", "update", "input"] => ("server.update_code".into(), String::new(), "server"),
        ["server", "update", "abort"] => ("server.update_abort".into(), detail, "server"),
        // Never the password or the Steam Guard code: the method only.
        ["steam", "session"] if *method == Method::DELETE => {
            ("steam.signout".into(), String::new(), "settings")
        }
        ["steam", "session"] => (
            "steam.signin".into(),
            match b["method"].as_str() {
                Some("password") => format!("password for {}", optional_string(b, "username", "?")),
                _ => "qr".into(),
            },
            "settings",
        ),
        ["steam", "session", "input"] => ("steam.signin_code".into(), String::new(), "settings"),
        ["steam", "session", "cancel"] => ("steam.signin_cancel".into(), String::new(), "settings"),
        ["server", "version"] => ("server.version".into(), detail, "server"),
        ["console", "announce"] => (
            "console.announce".into(),
            optional_string(b, "message", "").into(),
            "console",
        ),
        ["auth", "api-keys"] => (
            "auth.api_key_create".into(),
            format!(
                "{} ({})",
                optional_string(b, "name", ""),
                optional_string(b, "scope", "full")
            ),
            "auth",
        ),
        ["auth", "api-keys", id] => ("auth.api_key_revoke".into(), (*id).into(), "auth"),
        ["auth", "users", ..] => (
            format!(
                "auth.user_{}",
                if *method == Method::POST {
                    "create"
                } else if *method == Method::DELETE {
                    "delete"
                } else {
                    "update"
                }
            ),
            detail,
            "auth",
        ),
        ["worldsettings", "raw"] => ("worldsettings.raw_update".into(), detail, "properties"),
        ["worldsettings", key] => (
            format!("worldsettings.update:{key}"),
            optional_string(b, "value", "").into(),
            "properties",
        ),
        ["worldsettings"] if *method != Method::GET => (
            "worldsettings.update_many".into(),
            b["values"]
                .as_object()
                .map(|m| m.keys().cloned().collect::<Vec<_>>().join(","))
                .unwrap_or_default(),
            "properties",
        ),
        ["worldsettings"] => ("worldsettings.view".into(), detail, "properties"),
        ["engine", "raw"] => ("engine.raw_update".into(), detail, "properties"),
        ["engine"] => ("engine.update".into(), detail, "properties"),
        ["mods", action] => (format!("mods.{}", action.replace('-', "_")), detail, "mods"),
        // Proxied PalDefender calls record the route (the proxy has already
        // checked the panel permission for it).
        ["server", "rest", "pdapi", route, ..] => {
            (format!("paldefender.rest:{route}"), detail, "mods")
        }
        ["backups", "create"] => (
            "backup.run".into(),
            optional_string(b, "tag", "").into(),
            "backup",
        ),
        ["backups", "settings"] => ("backup.settings_update".into(), detail, "backup"),
        ["backups", "scheduler"] => ("backup.scheduler_update".into(), detail, "backup"),
        ["backups", "native", "export"] => (
            "backup.export".into(),
            optional_string(b, "id", "").into(),
            "backup",
        ),
        ["backups", "native", "restore"] => (
            "backup.restore".into(),
            optional_string(b, "id", "").into(),
            "backup",
        ),
        // Archive routes are three segments (`backups/<file>/restore`); the
        // older four-segment pattern never matched and restores were logged
        // as a generic POST.
        ["backups", "restore", filename] => {
            ("backup.trash_restore".into(), (*filename).into(), "backup")
        }
        ["backups", _, "restore"] => ("backup.restore".into(), detail, "backup"),
        ["backups", ..] => (
            format!("backup.{}", method.as_str().to_lowercase()),
            detail,
            "backup",
        ),
        ["saves", "switch"] => (
            "world.switch".into(),
            optional_string(b, "id", "").into(),
            "files",
        ),
        ["saves", "create"] => (
            "world.create".into(),
            optional_string(b, "name", "").into(),
            "files",
        ),
        ["saves", id] => (
            "world.rename".into(),
            format!("{id}: {}", optional_string(b, "name", "")),
            "files",
        ),
        ["settings", ..] => ("settings.update".into(), detail, "settings"),
        ["instances", id, "action"] => (
            format!(
                "instance:{}:{}",
                id,
                optional_string(b, "action", "unknown")
            ),
            detail,
            "instances",
        ),
        ["instances", _, "files", "raw"] => ("files_explorer.save".into(), detail, "files"),
        ["instances", _, "files", "mkdir"] => ("files_explorer.mkdir".into(), detail, "files"),
        ["instances", _, "files", "rename"] => ("files_explorer.rename".into(), detail, "files"),
        ["instances", _, "files", ..] => (
            format!("files_explorer.{}", method.as_str().to_lowercase()),
            detail,
            "files",
        ),
        ["instances", ..] => (
            format!(
                "instance.{}",
                if *method == Method::POST {
                    "create"
                } else if *method == Method::DELETE {
                    "delete"
                } else {
                    "update"
                }
            ),
            detail,
            "instances",
        ),
        ["host"] => ("host.view".into(), detail, "instances"),
        _ => (
            format!(
                "{}:{}",
                p.first().copied().unwrap_or("general"),
                method.as_str().to_lowercase()
            ),
            detail,
            "general",
        ),
    }
}

#[cfg(test)]
mod skip_tests {
    use super::skip_generic_audit;

    #[test]
    fn read_only_and_self_audited_posts_are_skipped() {
        assert!(skip_generic_audit(&["auth", "download-token"]));
        // The real route: a view-level verify must not read as a mutation.
        assert!(skip_generic_audit(&["backups", "f.tar.gz", "verify"]));
        assert!(!skip_generic_audit(&["backups", "native", "restore"]));
        assert!(skip_generic_audit(&["roles", "admin"]));
        assert!(!skip_generic_audit(&["server", "action"]));
        assert!(!skip_generic_audit(&["backups", "create"]));
    }
}

#[cfg(test)]
mod action_tests {
    use super::audit_action;
    use axum::http::Method;
    use serde_json::json;

    #[test]
    fn native_routes_are_audited_against_their_snapshot() {
        let body = json!({"id": "0/AAAA/backup/world/Dated_1"});
        let (action, detail, category) =
            audit_action(&["backups", "native", "export"], &Method::POST, &body);
        assert_eq!(action, "backup.export");
        assert_eq!(detail, "0/AAAA/backup/world/Dated_1");
        assert_eq!(category, "backup");
        let (action, detail, _) =
            audit_action(&["backups", "native", "restore"], &Method::POST, &body);
        assert_eq!(action, "backup.restore");
        assert_eq!(detail, "0/AAAA/backup/world/Dated_1");
        // An archive restore still records the file it came from.
        let (action, detail, _) = audit_action(
            &["backups", "manual_backup_x.tar.gz", "restore"],
            &Method::POST,
            &json!({"start_after": true}),
        );
        assert_eq!(action, "backup.restore");
        assert_eq!(detail, "backups/manual_backup_x.tar.gz/restore");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steam_logins_are_audited_without_passwords_or_codes() {
        let body = json!({"method": "password", "username": "palfan", "password": "hunter2"});
        let (action, detail, _) = audit_action(&["steam", "session"], &Method::POST, &body);
        assert_eq!(action, "steam.signin");
        assert_eq!(detail, "password for palfan");
        let code = json!({"code": "ABCDE"});
        for p in [
            &["steam", "session", "input"][..],
            &["server", "update", "input"][..],
        ] {
            let (_, detail, _) = audit_action(p, &Method::POST, &code);
            assert!(!detail.contains("ABCDE"));
        }
        let (action, _, _) = audit_action(&["steam", "session"], &Method::DELETE, &json!({}));
        assert_eq!(action, "steam.signout");
        // The update handler audits itself (with the login choice only).
        assert!(skip_generic_audit(&["server", "update"]));
    }
}
