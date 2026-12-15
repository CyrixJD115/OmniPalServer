//! Server version facts: what is installed (from Steam's
//! `appmanifest_2394010.acf`, bind-mounted into the instance dir) and what
//! the latest public build is (steamcmd.net, the same check psp's
//! `UpdateRequired` performs).

use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// Palworld Dedicated Server Steam app id.
pub const APP_ID: u32 = 2394010;
/// The Windows-server content depot whose manifest id psp tracks.
pub const DEPOT_ID: u32 = 2394012;
const STEAMCMD_INFO_URL: &str = "https://api.steamcmd.net/v1/info/2394010";

#[derive(Clone, Debug, Serialize, Default, PartialEq, Eq)]
pub struct InstalledVersion {
    pub build_id: Option<String>,
    pub manifest_id: Option<String>,
}

/// Parse the ACF manifest Steam writes next to the game files. Bind-mounted
/// at `instances/<id>/game/steamapps/appmanifest_2394010.acf`; pass the
/// instance's `game/` directory.
pub fn installed(server_dir_steamapps: &Path) -> InstalledVersion {
    let text = std::fs::read_to_string(
        server_dir_steamapps
            .join("steamapps")
            .join(format!("appmanifest_{APP_ID}.acf")),
    )
    .unwrap_or_default();
    let build = regex(r#""buildid"\s+"(\d+)""#, &text);
    let manifest = regex(
        &format!(r#""{DEPOT_ID}"\s*\{{\s*"manifest"\s+"(\d+)""#),
        &text,
    );
    InstalledVersion {
        build_id: build,
        manifest_id: manifest,
    }
}

fn regex(pattern: &str, text: &str) -> Option<String> {
    use std::sync::LazyLock;
    static CACHE: LazyLock<std::sync::Mutex<std::collections::HashMap<String, regex::Regex>>> =
        LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut cache = CACHE.lock().expect("regex cache");
    let re = cache
        .entry(pattern.to_owned())
        .or_insert_with(|| regex::Regex::new(pattern).expect("static regex"));
    re.captures(text).map(|c| c[1].to_owned())
}

/// The latest public build from steamcmd.net. `Err` on any network or shape
/// problem — the UI shows "unknown", never a made-up version.
pub async fn latest() -> anyhow::Result<Value> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    let response = client.get(STEAMCMD_INFO_URL).send().await?;
    anyhow::ensure!(
        response.status().is_success(),
        "steamcmd.net answered {}",
        response.status()
    );
    let body: Value = response.json().await?;
    let root = &body["data"][APP_ID.to_string()];
    let depot_manifest =
        root["depots"]["depots"][DEPOT_ID.to_string()]["manifests"]["public"]["gid"]
            .as_str()
            .map(str::to_owned);
    let branch_gid = root["depots"]["branches"]["public"]["gid"]
        .as_str()
        .map(str::to_owned);
    // steamcmd.net nests the build id under the branch, not at the root.
    let build_id = root["depots"]["branches"]["public"]["buildid"]
        .as_str()
        .or_else(|| root["buildid"].as_str())
        .map(str::to_owned);
    let manifest = depot_manifest.or(branch_gid);
    anyhow::ensure!(
        manifest.is_some() || build_id.is_some(),
        "steamcmd.net response lacks the expected fields"
    );
    Ok(json!({
        "build_id": build_id,
        "manifest_id": manifest,
    }))
}

/// The latest public build, from a process-wide cache no older than
/// `max_age`. Failures are cached too (for the same window) so a Steam
/// outage is not hammered by every poll, start, and auto-update check.
pub async fn latest_cached(max_age: Duration) -> anyhow::Result<Value> {
    struct Cached {
        at: std::time::Instant,
        value: Result<Value, String>,
    }
    static CACHE: std::sync::LazyLock<tokio::sync::Mutex<Option<Cached>>> =
        std::sync::LazyLock::new(|| tokio::sync::Mutex::new(None));
    let mut cache = CACHE.lock().await;
    if let Some(c) = cache.as_ref()
        && c.at.elapsed() < max_age
    {
        return c.value.clone().map_err(anyhow::Error::msg);
    }
    let value = latest().await.map_err(|e| format!("{e:#}"));
    *cache = Some(Cached {
        at: std::time::Instant::now(),
        value: value.clone(),
    });
    value.map_err(anyhow::Error::msg)
}

/// Whether the installed files are behind `latest` (the JSON [`latest`]
/// returns). Build ids are compared when both sides have one, the Windows
/// depot manifest otherwise; `None` when neither pair is comparable.
pub fn is_stale(installed: &InstalledVersion, latest: &Value) -> Option<bool> {
    let pair = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => Some(a != b),
        _ => None,
    };
    pair(installed.build_id.as_deref(), latest["build_id"].as_str()).or_else(|| {
        pair(
            installed.manifest_id.as_deref(),
            latest["manifest_id"].as_str(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACF: &str = r#""AppState"
    {
        "appid"        			 "2394010"
        "Universe"              "1"
        "name"         			 "Palworld Dedicated Server"
        "StateFlags"            "4"
        "installdir"            "PalServer"
        "buildid"               "13378465"
        "InstalledDepots"
        {
                "1006"
                {
                        "manifest"      "4884950798805348056"
                }
                "2394012"
                {
                        "manifest"      "1234567890123456789"
                }
        }
    }
    "#;

    #[test]
    fn acf_parses_build_and_depot_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let steamapps = dir.path().join("steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();
        // No file → empty facts, never an error.
        assert_eq!(installed(dir.path()), InstalledVersion::default());
        std::fs::write(steamapps.join(format!("appmanifest_{APP_ID}.acf")), ACF).unwrap();
        let v = installed(dir.path());
        assert_eq!(v.build_id.as_deref(), Some("13378465"));
        assert_eq!(v.manifest_id.as_deref(), Some("1234567890123456789"));
        // The 1006 depot manifest must not be picked up for 2394012.
        assert_ne!(v.manifest_id.as_deref(), Some("4884950798805348056"));
    }

    #[test]
    fn staleness_prefers_build_ids_and_falls_back_to_manifests() {
        let installed = InstalledVersion {
            build_id: Some("25247047".into()),
            manifest_id: Some("111".into()),
        };
        let newer = json!({"build_id": "27199143", "manifest_id": "222"});
        assert_eq!(is_stale(&installed, &newer), Some(true));
        let same = json!({"build_id": "25247047", "manifest_id": "999"});
        // Same build id wins over a differing manifest.
        assert_eq!(is_stale(&installed, &same), Some(false));
        let manifest_only = json!({"build_id": null, "manifest_id": "222"});
        assert_eq!(is_stale(&installed, &manifest_only), Some(true));
        let nothing = json!({});
        assert_eq!(is_stale(&installed, &nothing), None);
        assert_eq!(is_stale(&InstalledVersion::default(), &newer), None);
    }
}
