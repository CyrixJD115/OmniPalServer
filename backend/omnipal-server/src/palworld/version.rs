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
    let build_id = root["buildid"].as_str().map(str::to_owned);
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
}
