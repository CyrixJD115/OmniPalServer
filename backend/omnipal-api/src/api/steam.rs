//! The panel-wide "Sign in with Steam" for game updates: start a QR or
//! password sign-in, answer its Steam Guard prompt, cancel it, see who is
//! signed in, sign out. Only Steam's login token is kept, never a password.
//! Every route, reading included (the status carries the live QR code),
//! needs the global `SETTINGS_EDIT` grant: the sign-in serves every
//! instance's updates.

use omnipal_core::error::{ApiError, Result};
use omnipal_server::palworld::steam_update::SteamLogin;
use omnipal_server::server::DdLogin;
use serde_json::{Value, json};

use super::state::AppState;

/// `GET /steam/session`: who is signed in, and the sign-in job (QR code,
/// prompt, log tail) while one runs.
pub(super) fn status(s: &AppState) -> Value {
    json!({
        "session": s.steam.session(),
        "live": s.steam.hub.snapshot(),
    })
}

/// `POST /steam/session`: start a sign-in. `method`: `qr` | `password`
/// (with `username` + `password`).
pub(super) fn start(s: &AppState, b: &Value) -> Result<Value> {
    let login = match b["method"].as_str().unwrap_or("qr") {
        "qr" => DdLogin::Qr,
        "password" => {
            let (username, password) = super::rest::steam_password_login(b)?;
            DdLogin::Password(SteamLogin { username, password })
        }
        _ => return Err(ApiError::bad("'method' must be qr or password")),
    };
    s.steam
        .start(login)
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    Ok(json!({"success": true, "message": "Steam sign-in started"}))
}

/// `POST /steam/session/input`: the Steam Guard code the sign-in asks for.
pub(super) fn input(s: &AppState, b: &Value) -> Result<Value> {
    s.steam
        .hub
        .input(b["code"].as_str().unwrap_or_default())
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    Ok(json!({"success": true, "message": "Code sent to Steam"}))
}

/// `POST /steam/session/cancel`: stop a sign-in in progress.
pub(super) fn cancel(s: &AppState) -> Value {
    s.steam.hub.cancel();
    json!({"success": true, "message": "Sign-in cancelled"})
}

/// `DELETE /steam/session`: sign out (delete the remembered token).
pub(super) async fn forget(s: &AppState) -> Result<Value> {
    s.steam
        .forget()
        .await
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    Ok(json!({"success": true, "message": "Signed out of Steam on this panel"}))
}
