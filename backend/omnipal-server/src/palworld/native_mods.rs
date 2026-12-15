//! Native / proxy-DLL mods (PalDefender and friends). On a bare-metal
//! server they live directly in `Pal/Binaries/Win64`, next to the server
//! executable — and so they do here: there is no staging folder and no
//! boot-time copy. The game image builds its Wine DLL overrides from the
//! proxy DLLs it finds in `Win64` (`deploy/palworld/scripts/native_mods.sh`).
//!
//! `Win64` also holds the game's own binaries and the UE4SS core, so "which
//! entries are mods" is answered conservatively — the mods page may only
//! list and delete:
//!
//! - known proxy DLLs (`d3d9.dll`, `dinput8.dll`, …) — the stock server
//!   ships none of them;
//! - a DLL with a same-named folder beside it (`PalDefender.dll` +
//!   `PalDefender/`): the shape native mods use for their config tree;
//! - anything the mods page installed itself (recorded in the panel-side
//!   manifest, `native_mods.json`).
//!
//! Everything else in `Win64` is still one click away in the Files page.

use std::collections::BTreeSet;
use std::path::Path;

use super::ue4ss::is_proxy_dll;

/// The UE4SS core and the folders UE4SS owns — never a native mod.
const NOT_MODS: [&str; 4] = ["ue4ss.dll", "dwmapi.dll", "mods", "ue4ss"];

/// Names recorded by mods-page installs (missing/corrupt file = none).
pub fn read_manifest(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn write_manifest(path: &Path, names: &BTreeSet<String>) -> anyhow::Result<()> {
    let text = serde_json::to_string_pretty(&names.iter().collect::<Vec<_>>())?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Record the top-level `Win64` entries an archive install created.
pub fn record(path: &Path, names: impl IntoIterator<Item = String>) -> anyhow::Result<()> {
    let mut all = read_manifest(path);
    all.extend(names.into_iter().filter(|n| is_candidate(n)));
    write_manifest(path, &all)
}

/// Forget one entry (after it was deleted).
pub fn forget(path: &Path, name: &str) -> anyhow::Result<()> {
    let mut all = read_manifest(path);
    if all.remove(name) {
        write_manifest(path, &all)?;
    }
    Ok(())
}

fn is_candidate(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && !name.contains(['/', '\\'])
        && name != "."
        && name != ".."
        && !NOT_MODS.contains(&lower.as_str())
}

/// Every native-mod entry directly inside `win64`, sorted.
pub fn list(win64: &Path, manifest: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(win64) else {
        return Vec::new();
    };
    let mut files = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match entry.file_type() {
            Ok(t) if t.is_dir() => {
                dirs.insert(name);
            }
            Ok(t) if t.is_file() => {
                files.insert(name);
            }
            _ => {}
        }
    }
    let present = |n: &String| files.contains(n) || dirs.contains(n);
    let mut out: BTreeSet<String> = read_manifest(manifest)
        .into_iter()
        .filter(|n| is_candidate(n) && present(n))
        .collect();
    for f in &files {
        if is_proxy_dll(f) && is_candidate(f) {
            out.insert(f.clone());
        }
    }
    for d in &dirs {
        if !is_candidate(d) {
            continue;
        }
        if let Some(dll) = files
            .iter()
            .find(|f| f.eq_ignore_ascii_case(&format!("{d}.dll")))
        {
            out.insert(d.clone());
            out.insert(dll.clone());
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mod_shaped_win64_entries_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let win64 = dir.path().join("Win64");
        std::fs::create_dir_all(win64.join("PalDefender")).unwrap();
        std::fs::create_dir_all(win64.join("Mods")).unwrap();
        for f in [
            "PalServer-Win64-Shipping-Cmd.exe",
            "steam_api64.dll",
            "UE4SS.dll",
            "dwmapi.dll",
            "d3d9.dll",
            "PalDefender.dll",
            "Other.dll",
        ] {
            std::fs::write(win64.join(f), b"x").unwrap();
        }
        let manifest = dir.path().join("native_mods.json");
        assert_eq!(
            list(&win64, &manifest),
            ["PalDefender", "PalDefender.dll", "d3d9.dll"]
        );
        // Mods-page installs are listed too; game/UE4SS files never are.
        record(
            &manifest,
            [
                "Other.dll".to_owned(),
                "UE4SS.dll".to_owned(),
                "Gone.dll".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            list(&win64, &manifest),
            ["Other.dll", "PalDefender", "PalDefender.dll", "d3d9.dll"]
        );
        forget(&manifest, "Other.dll").unwrap();
        assert!(!list(&win64, &manifest).contains(&"Other.dll".to_owned()));
    }
}
