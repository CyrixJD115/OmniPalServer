//! The authenticated route table: one match over HTTP method and path
//! segments dispatching every endpoint to its per-area handler.
use axum::{
    http::{Method, header},
    response::{IntoResponse, Response},
};
use omnipal_core::error::{ApiError, Result};
use omnipal_server::instances::Instance;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

use super::backups::backups;
use super::explorer;
use super::helpers::{data_response, success, value_string};
use super::instances::{
    capabilities, create_instance, instances_text, update_instance, usage_json,
};
use super::settings;
use super::state::AppState;
use crate::auth::User;

#[allow(clippy::too_many_lines)]
pub(super) async fn dispatch_authenticated(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    m: &Method,
    p: &[&str],
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Response> {
    let read = m == Method::GET;
    let write = m == Method::PUT;
    let create = m == Method::POST;
    let delete = m == Method::DELETE;
    let data = match p {
        ["auth", "me"] if read => s.auth.me(u).await,
        // Short-lived token for browser flows that cannot set the
        // Authorization header (downloads, WebSocket upgrades).
        ["auth", "download-token"] if create => s.auth.issue_download_token(u).await?,
        // Personal API keys: list own (or all with ?all=1 for user managers),
        // create (plaintext returned once), revoke.
        ["auth", "api-keys"] if read => {
            s.auth
                .list_api_keys(u, q.get("all").is_some_and(|v| v == "1" || v == "true"))
                .await?
        }
        ["auth", "api-keys"] if create => s.auth.create_api_key(u, b).await?,
        ["auth", "api-keys", id] if delete => s.auth.revoke_api_key(u, id).await?,
        ["auth", "users"] if read => {
            s.auth.require(u, "USERS_VIEW").await?;
            s.auth.users().await
        }
        ["auth", "users"] if create => {
            s.auth.require(u, "USERS_CREATE").await?;
            s.auth
                .mutate_user(u, value_string(b, "username")?, Some(b.clone()), true)
                .await?
        }
        ["auth", "users", name] if write || delete => {
            s.auth
                .require(u, if delete { "USERS_DELETE" } else { "USERS_EDIT" })
                .await?;
            s.auth
                .mutate_user(u, name, if delete { None } else { Some(b.clone()) }, false)
                .await?
        }
        // Role metadata is readable by every signed-in user: the UI renders
        // role chips with names and colors across pages. Mutations are gated.
        ["roles"] if read => s.auth.roles().await,
        ["roles", name] if read => s.auth.role(name).await?,
        ["roles"] if create => {
            s.auth.require(u, "ROLES_MANAGE").await?;
            let (role, renamed) = s
                .auth
                .mutate_role(u, value_string(b, "name")?, Some(b.clone()), true)
                .await?;
            if let Some(old) = renamed {
                s.instances
                    .rename_access_role(&old, role["name"].as_str().unwrap_or_default())
                    .await?;
            }
            s.audit(
                u,
                "roles.create",
                role["name"].as_str().unwrap_or("role"),
                "settings",
            )
            .await?;
            role
        }
        ["roles", name] if write => {
            s.auth.require(u, "ROLES_MANAGE").await?;
            let (role, renamed) = s.auth.mutate_role(u, name, Some(b.clone()), false).await?;
            if let Some(old) = renamed {
                s.instances
                    .rename_access_role(&old, role["name"].as_str().unwrap_or_default())
                    .await?;
            }
            s.audit(u, "roles.update", name, "settings").await?;
            role
        }
        ["roles", name] if delete => {
            s.auth.require(u, "ROLES_MANAGE").await?;
            let (result, _) = s.auth.mutate_role(u, name, None, false).await?;
            // Memberships in instance access entries are dropped with the role.
            s.instances.strip_access_role(name).await?;
            s.audit(u, "roles.delete", name, "settings").await?;
            result
        }
        ["server", "status"] if read => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            let mut snapshot = json!(svc.server.snapshot());
            snapshot["container"] = json!(svc.server.container());
            snapshot["rest_ok"] = json!(
                s.instance_metrics(&svc.record().id)["rest_ok"]
                    .as_bool()
                    .unwrap_or(false)
            );
            // Who a stop or restart would disconnect, for whoever asks first.
            snapshot["players_online"] = s.instance_metrics(&svc.record().id)["players"].clone();
            snapshot
        }
        // Game REST API proxy (docker exec rest-cli inside the container).
        ["server", "rest", api] if read && matches!(*api, "info" | "metrics" | "settings") => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            super::rest::rest(svc, api, b).await?
        }
        // PalDefender REST API proxy: `/server/rest/pdapi/<route>` relays to
        // the mod's `/v1/pdapi/<route>` from inside the container. Each
        // route carries its own panel permission (players → PLAYERS_VIEW,
        // kick → PLAYERS_KICK, give/summon → MODS_MANAGE, …). Only present
        // when the mod is installed; its upstream 401/403/404 come back with
        // what they actually mean instead of a bare "not found".
        ["server", "rest", "pdapi", route @ ..] => {
            return super::paldefender::proxy(s, svc, u, m, &route.join("/"), b).await;
        }
        ["server", "rest", "players"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            super::rest::rest(svc, "players", b).await?
        }
        ["server", "rest", "announce"] if create => {
            s.require_for(u, "CONSOLE_SEND", svc).await?;
            super::rest::rest(svc, "announce", b).await?
        }
        ["server", "rest", "save"] if create => {
            s.require_for(u, "BACKUPS_CREATE", svc).await?;
            super::rest::rest(svc, "save", b).await?
        }
        ["server", "rest", "shutdown"] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            super::rest::rest(svc, "shutdown", b).await?
        }
        ["server", "rest", "kick"] if create => {
            s.require_for(u, "PLAYERS_KICK", svc).await?;
            super::rest::rest(svc, "kick", b).await?
        }
        ["server", "rest", "ban" | "unban"] if create => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::rest::rest(svc, p[2], b).await?
        }
        ["server", "version"] if read => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            super::rest::version_status(s, svc, u).await?
        }
        ["server", "update"] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            super::rest::update(s, svc, u, b).await?
        }
        // The live job carries Steam's QR code and the download log: only
        // for those who may run updates.
        ["server", "update"] if read => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            super::rest::update_status(s, svc, u).await
        }
        ["server", "update", "input"] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            super::rest::update_input(svc, b)?
        }
        ["server", "update", "abort"] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            super::rest::update_abort(svc)?
        }
        // A restart here is only ACCEPTED: the reply names the action and its
        // state, and /server/status keeps reporting it until the new server
        // is actually up.
        ["server", "action"] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            run_action(svc, b).await?
        }
        ["console", "tail"] if read => {
            s.require_for(u, "CONSOLE_VIEW", svc).await?;
            let limit = q
                .get("lines")
                .map_or(Ok(200), |v| v.parse::<usize>())
                .map_err(|_| ApiError::bad("Invalid 'lines'"))?;
            if !(1..=2000).contains(&limit) {
                return Err(ApiError::bad("'lines' must be 1..2000"));
            }
            let events = svc.server.console.tail(limit);
            if q.get("format").map(String::as_str) == Some("text") {
                let body = events
                    .iter()
                    .map(|e| e.line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                return Ok((
                    [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                    body + "\n",
                )
                    .into_response());
            }
            let owned = events
                .iter()
                .map(|e| (**e).clone())
                .collect::<Vec<omnipal_server::server::ConsoleEvent>>();
            json!({
                "instance": svc.record().id,
                "latest": owned.last().map(|e| e.sequence).unwrap_or(0),
                "events": owned,
            })
        }
        ["console", "announce"] if create => {
            s.require_for(u, "CONSOLE_SEND", svc).await?;
            super::rest::rest(svc, "announce", b).await?
        }
        ["performance", "metrics"] if read => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            let id = svc.record().id;
            let current = s.instance_metrics(&id);
            if q.contains_key("history") {
                let minutes = q
                    .get("minutes")
                    .and_then(|m| m.parse::<f64>().ok())
                    .unwrap_or(60.0)
                    .clamp(1.0, 60.0);
                let since = omnipal_server::server::now() - minutes * 60.0;
                json!({"current": current, "history": s.metrics.history(&id, since)})
            } else {
                current
            }
        }
        ["players"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            super::players::list_online(svc).await?
        }
        ["players", "known"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            super::players::known(svc).await?
        }
        ["players", "bans"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            super::players::list_bans(svc).await?
        }
        ["players", "bans"] if create => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::players::ban(s, svc, u, b).await?
        }
        ["players", "bans", userid] if delete => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::players::unban(s, svc, u, userid).await?
        }
        ["players", "action"] if create => super::players::action(s, svc, u, b).await?,
        ["whitelist"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            super::whitelist::list(svc).await?
        }
        ["whitelist"] if write => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::whitelist::update(s, svc, u, b).await?
        }
        ["whitelist", "entries"] if create => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::whitelist::add(s, svc, u, b).await?
        }
        ["whitelist", "entries", "delete"] if create => {
            s.require_for(u, "PLAYERS_BAN", svc).await?;
            super::whitelist::remove(s, svc, u, b).await?
        }
        ["worldsettings"] if read => {
            s.require_for(u, "PROPERTIES_VIEW", svc).await?;
            super::worldsettings::list(s, svc).await?
        }
        ["worldsettings", "raw"] if read => {
            s.require_for(u, "PROPERTIES_VIEW", svc).await?;
            return Ok((
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                super::worldsettings::raw(s, svc).await?,
            )
                .into_response());
        }
        ["worldsettings"] if write => {
            s.require_for(u, "PROPERTIES_EDIT", svc).await?;
            super::worldsettings::set_many(s, svc, b).await?
        }
        ["worldsettings", "raw"] if write => {
            s.require_for(u, "PROPERTIES_EDIT", svc).await?;
            super::worldsettings::save_raw(s, svc, b).await?
        }
        ["worldsettings", key] if write => {
            s.require_for(u, "PROPERTIES_EDIT", svc).await?;
            super::worldsettings::set_key(s, svc, key, b).await?
        }
        ["engine"] if read => {
            s.require_for(u, "PROPERTIES_VIEW", svc).await?;
            if q.get("format").map(String::as_str) == Some("text") {
                return Ok((
                    [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                    super::worldsettings::engine_raw(s, svc).await?,
                )
                    .into_response());
            }
            super::worldsettings::engine_list(s, svc).await?
        }
        ["engine"] if write => {
            s.require_for(u, "PROPERTIES_EDIT", svc).await?;
            if b.get("text").is_some() {
                super::worldsettings::engine_save_raw(s, svc, b).await?
            } else {
                super::worldsettings::engine_set(s, svc, q, b).await?
            }
        }
        ["mods"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            super::mods::list(svc).await?
        }
        ["mods", "enable"] if create => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            super::mods::enable(s, svc, u, b).await?
        }
        ["mods", "delete"] if create => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            super::mods::delete(s, svc, u, b).await?
        }
        ["saves"] if read => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            super::saves::list(svc).await?
        }
        // Switching stops and starts the server and swaps save config files.
        ["saves", action @ ("switch" | "create")] if create => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            s.require_for(u, "FILES_WRITE", svc).await?;
            if *action == "switch" {
                super::saves::switch(svc, b).await?
            } else {
                super::saves::create(svc, b).await?
            }
        }
        ["saves", id] if write => {
            s.require_for(u, "FILES_WRITE", svc).await?;
            super::saves::rename(svc, id, b).await?
        }
        // Every signed-in account gets the non-sensitive part (the About
        // page); the whole file needs the global SETTINGS_VIEW grant.
        ["settings"] if read => settings::settings_view(
            s.config.as_ref(),
            s.auth.require(u, "SETTINGS_VIEW").await.is_ok(),
        ),
        ["settings", "server"] if read => {
            s.require_for(u, "SERVER_VIEW", svc).await?;
            let mut v = json!(svc.server.settings.borrow().clone());
            v["crash_count"] = json!(svc.server.snapshot().crash_count);
            // Live state of the scheduled restart: when it fires next, how
            // the last one went, and whether it is waiting on another job.
            let snapshot = svc.server.snapshot();
            v["restart_schedule"]["status"] =
                serde_json::to_value(&snapshot.restart).map_err(anyhow::Error::from)?;
            v["ready"] = json!(snapshot.status == omnipal_server::server::Status::Running);
            v
        }
        ["settings", "panel"] if write => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            let enabled = b["login_enabled"]
                .as_bool()
                .ok_or_else(|| ApiError::bad("'login_enabled' must be a boolean"))?;
            if !enabled {
                // Disabling login serves EVERY visitor as the owner account —
                // effectively un-authenticating the panel — so it is
                // owner-only and needs an explicit typed confirmation.
                if !s.auth.is_owner(u).await {
                    return Err(ApiError::forbidden(
                        "Only the panel owner may disable login",
                    ));
                }
                if b["confirm"] != Value::Bool(true) {
                    return Err(ApiError::bad(
                        "Pass \"confirm\": true — with login disabled every visitor is served as the owner account",
                    ));
                }
            }
            s.auth.set_login_enabled(enabled).await?;
            s.audit(
                u,
                "settings.login_toggle",
                if enabled { "on" } else { "off" },
                "settings",
            )
            .await?;
            success(if enabled {
                "Login required"
            } else {
                "Login disabled; the panel now serves every visitor as Admin"
            })
        }
        ["settings", "server"] if write => {
            s.require_for(u, "SERVER_MANAGE", svc).await?;
            let mut v = json!(svc.server.settings.borrow().clone());
            let obj = b
                .as_object()
                .ok_or_else(|| ApiError::bad("Settings must be an object"))?;
            for (key, val) in obj {
                if val.is_null() {
                    continue;
                }
                match (v.get_mut(key), val) {
                    // A nested section is patched key by key, so toggling the
                    // restart schedule's `enabled` keeps its time and zone.
                    (Some(current @ Value::Object(_)), Value::Object(patch)) => {
                        if let Some(current) = current.as_object_mut() {
                            for (k, pv) in patch {
                                current.insert(k.clone(), pv.clone());
                            }
                        }
                    }
                    (Some(current), _) => *current = val.clone(),
                    (None, _) => {}
                }
            }
            let options: omnipal_server::server::ServerSettings = serde_json::from_value(v)
                .map_err(|e| {
                    tracing::debug!(%e, "invalid server settings payload");
                    ApiError::bad("Invalid server settings payload")
                })?;
            options
                .validate()
                .map_err(|e| ApiError::bad(e.to_string()))?;
            success(svc.server.configure(options).await?)
        }
        // The panel-wide Steam sign-in used by every instance's updates, and
        // the all-instances update overview: panel administrators only
        // (global SETTINGS_EDIT; the sign-in's QR code is in the status).
        ["steam", "session"] if read => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::steam::status(s)
        }
        ["updates", "overview"] if read => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::rest::updates_overview(s, u).await
        }
        ["steam", "session"] if create => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::steam::start(s, b)?
        }
        ["steam", "session"] if delete => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::steam::forget(s).await?
        }
        ["steam", "session", "input"] if create => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::steam::input(s, b)?
        }
        ["steam", "session", "cancel"] if create => {
            s.auth.require(u, "SETTINGS_EDIT").await?;
            super::steam::cancel(s)
        }
        ["audit"] if read => {
            s.auth.require(u, "AUDIT_VIEW").await?;
            let limit = q
                .get("limit")
                .map_or(Ok(100), |v| v.parse::<usize>())
                .map_err(|_| ApiError::bad("Invalid limit"))?;
            if !(1..=500).contains(&limit) {
                return Err(ApiError::bad("Limit must be 1..500"));
            }
            let offset = q
                .get("offset")
                .map_or(Ok(0), |v| v.parse::<usize>())
                .map_err(|_| ApiError::bad("Invalid offset"))?;
            json!(
                s.audit_entries
                    .lock()
                    .await
                    .iter()
                    .rev()
                    .filter(|e| q.get("username").is_none_or(|v| e["username"] == *v)
                        && q.get("category").is_none_or(|v| e["category"] == *v)
                        && q.get("action")
                            .is_none_or(|v| e["action"].as_str().is_some_and(|a| a.contains(v))))
                    .skip(offset)
                    .take(limit)
                    .collect::<Vec<_>>()
            )
        }
        ["backups", ..] => {
            return backups(s, svc, u, m, p, q, b).await;
        }
        // ---- Multi-instance management ----
        ["instances"] if read => {
            // Every user sees the instances they can access, each with the
            // permissions THIS account holds on it: ownership and access
            // entries grant instance-scoped permissions the global role does
            // not list, and the UI must gate on the real ones (a "user" who
            // owns an instance could not even edit its backup schedule).
            let mut list = Vec::new();
            for instance in s.instances.list().await {
                let record = instance.record();
                if !s.auth.can_access_instance(u, &record).await {
                    continue;
                }
                let mut item = instance.summary();
                item["permissions"] = json!(s.auth.instance_permissions(u, &record).await);
                item["usage"] = usage_json(&s.instance_metrics(&record.id));
                item["capabilities"] = capabilities(s, u, &record).await;
                list.push(item);
            }
            // Human mode: same endpoint, aligned plain-text table on request.
            if q.get("format").map(String::as_str) == Some("text") {
                return Ok((
                    [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                    instances_text(&list),
                )
                    .into_response());
            }
            json!(list)
        }
        ["instances"] if create => {
            s.auth.require(u, "INSTANCES_CREATE").await?;
            create_instance(s, u, b).await?
        }
        ["instances", id] if read => {
            let instance = s.resolve_instance(Some(id), u).await?;
            let mut item = instance.summary();
            item["permissions"] = json!(s.auth.instance_permissions(u, &instance.record()).await);
            item["usage"] = usage_json(&s.instance_metrics(&instance.record().id));
            // Surface the game REST health (null while stopped).
            item["rest_ok"] = s.instance_metrics(&instance.record().id)["rest_ok"].clone();
            item["capabilities"] = capabilities(s, u, &instance.record()).await;
            item
        }
        ["instances", id] if write => {
            let instance = s.resolve_instance(Some(id), u).await?;
            update_instance(s, u, &instance, b).await?
        }
        ["instances", id] if delete => {
            let instance = s.resolve_instance(Some(id), u).await?;
            let record = instance.record();
            let may_delete = s.auth.is_owner(u).await
                || record.owner == u.username
                || s.auth.require(u, "INSTANCES_DELETE").await.is_ok();
            if !may_delete {
                return Err(ApiError::forbidden(
                    "Only the instance owner, a panel owner, or a holder of INSTANCES_DELETE may delete it",
                ));
            }
            if q.get("confirm").map(String::as_str) != Some("yes") {
                return Err(ApiError::bad(
                    "Pass ?confirm=yes to delete; this cannot be undone",
                ));
            }
            let keep_data = q.get("keep_data").is_some_and(|v| v == "1" || v == "true");
            s.instances
                .remove(id, !keep_data)
                .await
                .map_err(|e| ApiError::conflict(e.to_string()))?;
            success(format!(
                "Instance '{id}' removed{}",
                if keep_data {
                    " (data kept on disk)"
                } else {
                    ""
                }
            ))
        }
        // ---- Instance file explorer (id-in-path form) ----
        ["instances", id, "files"] if read => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_VIEW", &instance).await?;
            explorer::list(s, &instance, q).await?
        }
        ["instances", id, "files", "raw"] if read => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_VIEW", &instance).await?;
            return explorer::raw_download(s, &instance, q).await;
        }
        ["instances", id, "files", "raw"] if write => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_WRITE", &instance).await?;
            explorer::raw_save(s, &instance, q, b).await?
        }
        ["instances", id, "files", "tail"] if read => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_VIEW", &instance).await?;
            explorer::tail(s, &instance, q).await?
        }
        ["instances", _id, "files", "upload"] => {
            // Multipart uploads are intercepted in dispatch() before the
            // JSON body parse; reaching here means the body was not form data.
            return Err(ApiError::bad("Uploads must be multipart form data"));
        }
        ["instances", id, "files", "mkdir"] if create => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_WRITE", &instance).await?;
            explorer::mkdir(s, &instance, q).await?
        }
        ["instances", id, "files", "rename"] if create => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_WRITE", &instance).await?;
            explorer::rename(s, &instance, b).await?
        }
        ["instances", id, "files"] if delete => {
            let instance = s.resolve_instance(Some(id), u).await?;
            s.require_for(u, "FILES_WRITE", &instance).await?;
            explorer::delete(s, &instance, q).await?
        }
        ["instances", id, "action"] if create => {
            let instance = s.resolve_instance(Some(id), u).await?;
            let record = instance.record();
            if !s.auth.can_access_instance(u, &record).await {
                return Err(ApiError::forbidden(
                    "You can view this instance but cannot control its runtime",
                ));
            }
            s.require_for(u, "SERVER_MANAGE", &instance).await?;
            run_action(&instance, b).await?
        }
        // PalDefender (the anti-cheat mod): status, its REST API and tokens,
        // Config.json, ban list, Pal templates/summons, RCON commands. Every
        // handler 404s unless the mod is installed in this instance.
        ["paldefender", ..] => super::paldefender::dispatch(s, svc, u, m, p, q, b).await?,
        ["host"] if read => {
            s.auth.require(u, "SERVER_VIEW").await?;
            let mut host = s.metrics.all.borrow()["host"].clone();
            host["capabilities"] = json!(s.instances.capabilities());
            host["docker"] = json!(s.instances.capabilities().docker);
            let records = s.instances.records().await;
            let allocated_memory: u64 = records
                .iter()
                .map(|r| r.resources.memory_mb.unwrap_or(0))
                .sum();
            let allocated_cpus: f64 = records
                .iter()
                .map(|r| r.resources.cpus.unwrap_or(0.0))
                .sum();
            host["allocated"] = json!({
                "memory_mb": allocated_memory,
                "cpus": allocated_cpus,
                "instances": records.len(),
            });
            // Overcommitment: aggregate allocations vs capacity minus the
            // configurable reserve. Warnings are advisory — per-instance
            // limits stay enforced regardless.
            let reserve = s.config.host_reserve_mb;
            let (memory, cpu) = omnipal_server::instances::overcommit_status(
                host["memory_total_mb"].as_f64().unwrap_or(0.0),
                reserve,
                allocated_memory,
                host["cpu_count"].as_u64().unwrap_or(0) as usize,
                allocated_cpus,
            );
            host["reserve_mb"] = json!(reserve);
            host["overcommit"] = json!({
                "memory_exceeded": memory.is_some(),
                "memory_warning": memory,
                "cpu_exceeded": cpu.is_some(),
                "cpu_warning": cpu,
            });
            host
        }
        _ => return Err(ApiError::missing("Endpoint not found")),
    };
    Ok(data_response(data))
}

/// `POST /server/action` and `POST /instances/{id}/action`: run a lifecycle
/// action and report it honestly. Stop, restart and update are only
/// *accepted* here — the graceful ladder outlasts any HTTP timeout — so the
/// reply names the action and its state instead of claiming success:
/// `action_id` + `state: running` until the supervisor closes it, then
/// `done` or `failed` with a message in `/server/status`. `players_online`
/// says who the action disconnects.
pub(super) async fn run_action(svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let action = value_string(b, "action")?.to_owned();
    let server = svc.server.clone();
    // A first install holds the operations lock for its whole SteamCMD run;
    // a stop must cancel it before queueing behind that lock.
    if matches!(action.as_str(), "stop" | "kill") {
        server.cancel_update();
    }
    let lock = svc.operations.clone().lock_owned().await;
    let result = tokio::spawn(async move {
        let _lock = lock;
        server.action(&action).await
    })
    .await
    .map_err(anyhow::Error::from)?;
    Ok(match result {
        Ok(receipt) => json!({
            // `running` is a success: the request was accepted and is being
            // carried out; only a refused or broken action is a failure.
            "success": receipt.state != "failed",
            "message": receipt.message,
            "action_id": receipt.id,
            "state": receipt.state,
            "players_online": receipt.players_online,
        }),
        Err(e) => json!({"success":false,"message":e.to_string()}),
    })
}
