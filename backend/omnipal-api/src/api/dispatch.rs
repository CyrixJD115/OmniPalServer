//! Request entry point: the shutdown gate, instance scoping, authentication,
//! and the pre-parse special cases (multipart mod uploads, explorer uploads,
//! login).
use axum::{
    body::to_bytes,
    extract::{FromRequest, Multipart, Path, Query, Request, State},
    http::{Method, StatusCode, header},
    response::Response,
};
use omnipal_core::error::{ApiError, Result};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

use super::audit::{audit_action, skip_generic_audit};
use super::dispatch_authenticated::dispatch_authenticated;
use super::explorer;
use super::helpers::{data_response, value_string};
use super::state::AppState;

/// True for routes whose handlers operate on the `X-Instance`-scoped instance
/// (server runtime, console, players, settings files, mods, saves, backups,
/// files, and per-instance server settings). Panel-level routes — auth,
/// identity, roles, panel settings, the instance registry itself, audit,
/// host — never touch it, so an unknown id must not 404 them: a browser
/// holding a renamed/deleted instance used to lose its whole session to this
/// check (the identity call the login screen validates with returned 404 and
/// the client wiped its token, forever).
pub(super) fn instance_scoped(segments: &[&str]) -> bool {
    match segments.first().copied() {
        Some("settings") => segments.get(1) == Some(&"server"),
        Some(first) => matches!(
            first,
            "server"
                | "console"
                | "performance"
                | "players"
                | "worldsettings"
                | "engine"
                | "mods"
                | "paldefender"
                | "saves"
                | "whitelist"
                | "backups"
        ),
        None => false,
    }
}

/// Credentials a request may carry: the login bearer JWT, or a personal API
/// key (`X-API-User` + `X-API-Key`, or `Authorization: Bearer op_…`). API
/// keys ride the same URL and port as everything else — no extra listener.
struct Credentials {
    bearer: Option<String>,
    api_user: Option<String>,
    api_key: Option<String>,
    ip: String,
    method: Method,
}

impl Credentials {
    fn from_headers(headers: &axum::http::HeaderMap, ip: &str, method: &Method) -> Self {
        let text = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Self {
            bearer,
            api_user: text("x-api-user"),
            api_key: text("x-api-key"),
            ip: ip.to_owned(),
            method: method.clone(),
        }
    }

    /// Resolve the acting user. An API key wins over a bearer JWT; a key
    /// presented as the bearer value is recognized by its `op_` shape.
    /// Read-only keys are refused on anything but GET.
    async fn resolve(&self, state: &AppState) -> Result<crate::auth::User> {
        let key = self.api_key.as_deref().or_else(|| {
            self.bearer
                .as_deref()
                .filter(|b| crate::auth::looks_like_api_key(b))
        });
        let Some(key) = key else {
            return state.auth.resolve_user(self.bearer.as_deref()).await;
        };
        let user = state
            .auth
            .resolve_api_key(self.api_user.as_deref(), key, &self.ip)
            .await?;
        if user.key_scope == Some(crate::auth::KeyScope::ReadOnly) && self.method != Method::GET {
            return Err(ApiError::forbidden(
                "This API key is read-only; only GET requests are allowed",
            ));
        }
        Ok(user)
    }
}

pub(super) async fn dispatch(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Result<Response> {
    if state.shutdown.is_cancelled() {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "Panel is shutting down",
        ));
    }
    // The client address feeds login throttling and the audit trail; absent
    // in the in-process test harness (no connection info in `oneshot`).
    let ip = request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip().to_string())
        .unwrap_or_default();
    let method = request.method().clone();
    let path = path.trim_matches('/');
    let segments = path.split('/').collect::<Vec<_>>();
    // Optional instance scoping for every endpoint; absent means the default.
    // Downloads pass it as a query param because browsers cannot set headers.
    let instance_id = request
        .headers()
        .get("x-instance")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .or_else(|| query.get("instance").cloned());
    let creds = Credentials::from_headers(request.headers(), &ip, &method);
    // Multipart uploads (mod archives, explorer files) bypass the JSON
    // envelope parse: they are form bodies with their own byte caps. Their
    // instance id lives in the header/query or the path, so the target is
    // resolved and the permission gated here before the body is consumed.
    if method == Method::POST {
        let upload = match segments.as_slice() {
            ["mods", "upload"] => Some(("MODS_MANAGE", instance_id.clone())),
            ["instances", id, "files", "upload"] => Some(("FILES_WRITE", Some((*id).to_owned()))),
            ["saves", "import"] => Some(("FILES_WRITE", instance_id.clone())),
            _ => None,
        };
        if let Some((permission, id)) = upload {
            let user = creds.resolve(&state).await?;
            let svc = state.resolve_instance(id.as_deref(), &user).await?;
            state.require_for(&user, permission, &svc).await?;
            let multipart = Multipart::from_request(request, &())
                .await
                .map_err(|e| ApiError::bad(format!("Invalid multipart upload: {e}")))?;
            return if segments[0] == "mods" {
                Ok(super::helpers::data_response(
                    super::mods::upload(&state, &svc, &user, multipart).await?,
                ))
            } else if segments[1] == "import" {
                Ok(super::helpers::data_response(
                    super::saves::import_world(
                        &svc,
                        multipart,
                        query
                            .get("replace")
                            .is_some_and(|v| v == "1" || v == "true"),
                    )
                    .await?,
                ))
            } else {
                explorer::upload(&state, &svc, &user, &query, multipart).await
            };
        }
    }
    let bytes = to_bytes(request.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|_| ApiError::bad("Request body too large"))?;
    let body: Value = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes).map_err(|e| ApiError::bad(format!("Invalid JSON: {e}")))?
    };
    if path == "auth/login" && method == Method::POST {
        let username = value_string(&body, "username")?;
        let password = value_string(&body, "password")?;
        let result = state
            .auth
            .authenticate(username.to_owned(), password.to_owned(), &ip)
            .await;
        // Login attempts are audited with the source address: success marks
        // the session, failures are the forensic trail for brute force.
        match &result {
            Ok(payload) => {
                let _ = state
                    .audit_raw(
                        payload["user"]["username"].as_str().unwrap_or(username),
                        "auth.login",
                        "login succeeded",
                        "auth",
                        "",
                        &ip,
                    )
                    .await;
            }
            Err(_) => {
                let _ = state
                    .audit_raw(
                        username,
                        "auth.login_failed",
                        "login failed",
                        "auth",
                        "",
                        &ip,
                    )
                    .await;
            }
        }
        return Ok(data_response(result?));
    }
    // Public, unauthenticated: the login screen needs this before it can render.
    if path == "settings/panel" && method == Method::GET {
        return Ok(data_response(state.auth.panel_info()));
    }
    let query_allowed = method == Method::GET
        && segments.first() == Some(&"backups")
        && segments.last() == Some(&"download");
    // Browser-driven GETs (downloads) cannot set headers; they carry a
    // short-lived, purpose-bound download token instead of the long-lived
    // login bearer, so a URL that leaks into a browser cache or an
    // intermediary's access log is worthless within minutes.
    let user = if query_allowed && let Some(dt) = query.get("dt").filter(|t| !t.trim().is_empty()) {
        state.auth.resolve_download_user(dt).await?
    } else {
        creds.resolve(&state).await?
    };
    // Resolve the scoped instance only for routes that actually consume it
    // (`instance_scoped`): strict 404 on an unknown id belongs there alone.
    // Panel-level endpoints resolve the always-present default instead, so a
    // stale X-Instance header can no longer break auth, identity, or the
    // instance list itself.
    // Instance-scoped routes need a real instance: explicit id, or the
    // first one; an empty registry is a clean 404 before dispatch.
    // Panel-level routes never touch the handle: the first instance when
    // one exists, otherwise a throwaway (resolve_panel never fails), so
    // auth/roles/audit/the instance registry keep working with zero
    // instances.
    let svc: Arc<omnipal_server::instances::Instance> = if instance_scoped(&segments) {
        state
            .resolve_instance(instance_id.as_deref(), &user)
            .await?
    } else {
        state.resolve_panel(&user).await?
    };
    let result =
        dispatch_authenticated(&state, &svc, &user, &method, &segments, &query, &body).await?;
    // Never include passwords, JWTs, or full edited documents in the audit trail.
    if method != Method::GET && result.status().is_success() && !skip_generic_audit(&segments) {
        let (action, detail, category) = audit_action(&segments, &method, &body);
        if let Err(e) = state
            .audit_raw(
                &user.username,
                &action,
                &detail,
                category,
                instance_id.as_deref().unwrap_or_default(),
                &ip,
            )
            .await
        {
            tracing::error!(%e,"Action succeeded but audit persistence failed");
        }
    }
    Ok(result)
}
