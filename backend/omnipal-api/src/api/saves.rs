//! Save-world listing: what exists under `Pal/Saved/SaveGames/` and which
//! world the server currently loads.
use omnipal_core::error::Result;
use omnipal_server::{instances::Instance, palworld::saves};
use serde_json::{Value, json};
use std::sync::Arc;

/// `GET /saves`
pub(super) async fn list(svc: &Arc<Instance>) -> Result<Value> {
    let worlds = tokio::task::spawn_blocking({
        let dir = svc.paths.save_games_dir();
        move || saves::list_worlds(&dir)
    })
    .await
    .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    let active = saves::active_world(&svc.paths.server);
    Ok(json!({
        "worlds": serde_json::to_value(&worlds).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        "active": active,
        "save_games_dir": "SaveGames",
    }))
}
