//! Launching one instance: seed/pin the panel-owned config files, make sure
//! the game image exists, (re)create the psp-palworld-server container, and
//! attach the console.
//!
//! Why the panel recreates instead of `docker start`s: a changed image,
//! mount, env, or port mapping only takes effect on a fresh container, and a
//! stopped container left behind would otherwise resurrect stale settings.

use anyhow::{Context, bail};
use omnipal_core::config::Config;
use omnipal_core::files::atomic_write_shared;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

use super::console::Console;
use super::docker::{attach_docker, docker_run_args};
use super::runtime::Running;
use super::types::{LaunchContext, ServerSettings};
use crate::docker;
use crate::instances::container_name;
use crate::palworld::{
    container_env::UpdateMode,
    engine::EngineIni,
    settings::{self, WorldSettings},
};

/// A random, URL-safe admin password (the panel never shows it in listings;
/// it lives in the ini the operator owns).
pub fn generated_admin_password() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{}{}", &a[..16], &b[..16])
}

/// Make sure `PalWorldSettings.ini` exists and carries the panel-managed
/// keys. Seeds a fresh file from psp's defaults when missing. Returns the
/// (possibly rewritten) document and whether it was written.
pub(super) async fn prepare_world_settings(
    ctx: &LaunchContext,
    console: &Console,
) -> anyhow::Result<WorldSettings> {
    let path = ctx.paths.palworld_settings_path();
    let mut changed = false;
    let mut doc = match tokio::fs::read_to_string(&path).await {
        Ok(text) => WorldSettings::parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            changed = true;
            let seeded = WorldSettings::seed(
                &ctx.instance_name,
                &generated_admin_password(),
                32,
                ctx.game_port,
            );
            console
                .publish(
                    "[LOCAL] Seeded PalWorldSettings.ini with a generated AdminPassword (shown on \
                     the World Settings page)."
                        .into(),
                    "panel",
                    false,
                )
                .await;
            seeded
        }
        Err(e) => return Err(e.into()),
    };
    // The panel depends on the REST API; bUseAuth=True is what makes the
    // game accept the admin password on it.
    for key in ["RESTAPIEnabled", "bUseAuth"] {
        if doc
            .get(key)
            .map(|v| !v.eq_ignore_ascii_case("true"))
            .unwrap_or(true)
        {
            doc.set_bool(key, true)?;
            changed = true;
            console
                .publish(
                    format!("[LOCAL] Pinned {key}=True — the panel needs the game REST API."),
                    "panel",
                    false,
                )
                .await;
        }
    }
    if doc.get("PublicPort").and_then(|v| v.parse::<u16>().ok()) != Some(ctx.game_port) {
        doc.set_int("PublicPort", ctx.game_port as i64)?;
        changed = true;
        console
            .publish(
                format!(
                    "[LOCAL] Pinned PublicPort={} to match the instance's game port.",
                    ctx.game_port
                ),
                "panel",
                false,
            )
            .await;
    }
    if doc.admin_password().is_empty() {
        doc.set_str("AdminPassword", &generated_admin_password())?;
        changed = true;
        console
            .publish(
                "[LOCAL] AdminPassword was empty; generated one (REST API needs it).".into(),
                "panel",
                false,
            )
            .await;
    }
    settings::validate_for_start(&doc).context("PalWorldSettings.ini is not usable")?;
    if changed {
        atomic_write_shared(&path, doc.to_ini_text().as_bytes()).await?;
    }
    Ok(doc)
}

/// Engine.ini is optional for the game; the panel seeds psp's defaults so
/// the editor always has a file and the container never regenerates it.
pub(super) async fn prepare_engine_ini(ctx: &LaunchContext) -> anyhow::Result<()> {
    let path = ctx.paths.engine_ini_path();
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Ok(());
    }
    atomic_write_shared(&path, EngineIni::defaults().to_text().as_bytes()).await
}

pub(super) async fn launch(
    config: &Config,
    settings: &ServerSettings,
    ctx: &LaunchContext,
    console: &Console,
    update: UpdateMode,
) -> anyhow::Result<Running> {
    ctx.paths.ensure_dirs().await?;
    prepare_world_settings(ctx, console).await?;
    prepare_engine_ini(ctx).await?;
    let container = container_name(&ctx.instance_id);
    let image = ctx
        .docker
        .image
        .clone()
        .unwrap_or_else(|| config.docker_image.clone());
    docker::ensure_image(config, &image, console).await?;
    match docker::state(&container).await.as_deref() {
        Some("running") => {
            console
                .publish(
                    format!("[LOCAL] Container {container} is already running; reattaching."),
                    "panel",
                    false,
                )
                .await;
            attach_docker(config, console, &container).await
        }
        _ => {
            docker::rm(&container).await;
            let args = docker_run_args(config, settings, ctx, update.clone())?;
            let output = tokio::time::timeout(
                Duration::from_secs(120),
                Command::new(&args[0])
                    .args(&args[1..])
                    .stdin(Stdio::null())
                    .output(),
            )
            .await
            .context("docker run timed out")?
            .context("failed to run docker")?;
            if !output.status.success() {
                bail!(
                    "docker run failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            console
                .publish(
                    format!(
                        "[LOCAL] Container {container} started (restart policy: {}). First boot \
                         downloads the server via SteamCMD — several minutes before the game \
                         listens.",
                        if settings.auto_restart {
                            "unless-stopped"
                        } else {
                            "no"
                        }
                    ),
                    "panel",
                    false,
                )
                .await;
            if update != UpdateMode::Keep {
                console
                    .publish(
                        "[LOCAL] This start runs psp's update check (UPDATE_ON_BOOT) before the \
                         server launches."
                            .into(),
                        "panel",
                        false,
                    )
                    .await;
            }
            attach_docker(config, console, &container).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_passwords_are_long_and_distinct() {
        let a = generated_admin_password();
        let b = generated_admin_password();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(a, b);
    }

    #[tokio::test]
    async fn prepare_seeds_and_pins_the_ini() {
        let dir = tempfile::tempdir().unwrap();
        let console = Console::with_journal_root(dir.path().join("journal"), 64, 65536, 1 << 20);
        let mut ctx = crate::server::LaunchContext {
            instance_id: "pals".into(),
            instance_name: "Pals".into(),
            resources: Default::default(),
            game_port: 8300,
            query_port: 8301,
            autostart: false,
            docker: Default::default(),
            palworld: Default::default(),
            paths: omnipal_core::paths::InstancePaths::new(dir.path(), "pals"),
            global: crate::server::GlobalLaunch {
                docker_image: "x".into(),
                psp_dir: dir.path().to_path_buf(),
            },
        };
        ctx.paths.ensure_dirs().await.unwrap();
        // Missing file → seeded with REST on and the right port.
        let doc = prepare_world_settings(&ctx, &console).await.unwrap();
        assert_eq!(doc.get("ServerName"), Some("\"Pals\""));
        assert_eq!(doc.get("PublicPort"), Some("8300"));
        assert_eq!(doc.get("RESTAPIEnabled"), Some("True"));
        assert_eq!(doc.get("bUseAuth"), Some("True"));
        assert_eq!(doc.admin_password().len(), 32);
        assert!(ctx.paths.palworld_settings_path().is_file());
        // An operator edit that turns the REST API off is re-pinned on the
        // next start, and a port change follows the instance.
        let mut edited = doc.clone();
        edited.set_bool("RESTAPIEnabled", false).unwrap();
        atomic_write_shared(
            &ctx.paths.palworld_settings_path(),
            edited.to_ini_text().as_bytes(),
        )
        .await
        .unwrap();
        ctx.game_port = 8400;
        let doc = prepare_world_settings(&ctx, &console).await.unwrap();
        assert_eq!(doc.get("RESTAPIEnabled"), Some("True"));
        assert_eq!(doc.get("PublicPort"), Some("8400"));
        assert!(
            std::fs::read_to_string(ctx.paths.palworld_settings_path())
                .unwrap()
                .contains("PublicPort=8400")
        );
        // Engine.ini is seeded once with psp's defaults.
        prepare_engine_ini(&ctx).await.unwrap();
        let text = std::fs::read_to_string(ctx.paths.engine_ini_path()).unwrap();
        assert!(text.contains("NetServerMaxTickRate=120"));
    }
}
