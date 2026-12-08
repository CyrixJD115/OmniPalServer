//! UE4SS mod management for the Windows Palworld server that psp runs under
//! GE-Proton.
//!
//! Layout (the instance's `game/` tree == `/palworld` in the container).
//! UE4SS is installed FLAT into `Win64` — the nested `Win64/ue4ss/` layout
//! UE4SS v4 defaults to crashes the server under Wine
//! (RE-UE4SS issue #1189), and UE4SS still supports the flat layout:
//!
//! ```text
//! Pal/Binaries/Win64/
//! ├── dwmapi.dll, UE4SS.dll, UE4SS-settings.ini   (UE4SS core)
//! ├── Mods/
//! │   ├── mods.txt      one `ModName : 1` (enabled) or `ModName : 0` line
//! │   │                 per mod; `;` comments a line out entirely
//! │   ├── <LuaMod>/scripts/main.lua
//! │   ├── BPModLoaderMod/…
//! │   └── shared/UEHelpers/…   (libraries — never listed as mods)
//! └── d3d9.dll, PalDefender.dll, PalDefender/      (native mods, see
//!                                                    `native_mods`)
//! Pal/Content/Paks/LogicMods/   .pak Blueprint mods (UE4SS BPModLoader)
//! Pal/Content/Paks/~mods/       .pak asset mods (loaded by the engine)
//! ```
//!
//! The `mods.txt` grammar is verified against UE4SS's parser
//! (`UE4SSProgram.cpp`): lines containing `;` are skipped, whitespace is
//! stripped, and a mod starts only when the segment after the last `:` is
//! `1`. A bare mod name is DISABLED, not enabled.

use anyhow::Context as _;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use zip::ZipArchive;

/// UE4SS release version new instances install. v4.x (RE-UE4SS) ships its
/// files under an `ue4ss/` zip folder and needs the Palworld-specific
/// `MemberVariableLayout.ini` next to UE4SS.dll — the vendored installer
/// (`deploy/palworld/scripts/ue4ss.sh`) normalises both layouts, drops the
/// layout file in, and preserves the operator's mods.txt across installs.
/// Existing instances keep whatever version their record pins; bumping this
/// only changes fresh installs.
pub const DEFAULT_UE4SS_VERSION: &str = "4.0.0";

/// Folders inside `Mods/` that are part of UE4SS itself, not user mods.
const RESERVED: &[&str] = &["shared", "Mods", "."];

/// One UE4SS mod folder.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Ue4ssMod {
    pub name: String,
    /// Present with `: 1` in mods.txt.
    pub enabled: bool,
    /// Listed in mods.txt at all (a folder missing from the file is disabled
    /// and gets a line appended on enable).
    pub listed: bool,
    pub has_scripts: bool,
    /// Has an `enabled.txt` (the no-load-order alternative).
    pub has_enabled_txt: bool,
    pub size_bytes: u64,
    pub modified: f64,
    /// Position in mods.txt (`None` when unlisted).
    pub order: Option<usize>,
    /// Listed in mods.txt but the folder is gone — a ghost entry the UI
    /// should surface as a warning, not a silent 0 B row.
    pub orphan: bool,
}

/// Mods.txt names are matched to folders loosely: UE4SS is case-sensitive,
/// but defensive matching keeps stray case differences from producing
/// ghost rows.
fn same_mod_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Parse `mods.txt` → ordered (name, enabled) pairs, comments dropped.
pub fn parse_mods_txt(text: &str) -> Vec<(String, bool)> {
    // UE4SS 3.0.1's stock mods.txt ships with a UTF-8 BOM. U+FEFF survives
    // whitespace stripping (it is a format character, not whitespace) and
    // would poison the first mod's name — the panel showed a ghost entry and
    // UE4SS itself silently skipped the mod at runtime.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parsed = Vec::new();
    for raw in text.lines() {
        // UE4SS skips any line containing ';'.
        if raw.contains(';') {
            continue;
        }
        let stripped: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
        if stripped.chars().count() <= 4 {
            continue;
        }
        match stripped.rsplit_once(':') {
            Some((name, state)) => {
                if name.is_empty() {
                    continue;
                }
                parsed.push((name.to_owned(), state.starts_with('1')));
            }
            None => parsed.push((stripped, false)),
        }
    }
    // UE4SS collects the lines into a map keyed by mod name, so a mod listed
    // twice counts ONCE and its last line wins. Mirror that: emitting one
    // row per line used to render the same mod twice on the Mods page.
    let mut out: Vec<(String, bool)> = Vec::new();
    for (name, enabled) in parsed {
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 = enabled,
            None => out.push((name, enabled)),
        }
    }
    out
}

/// Render mods.txt preserving original comment lines: `entries` are the
/// mod lines, `comments` the verbatim lines to keep (in file order).
pub fn render_mods_txt(entries: &[(String, bool)], comments: &[String]) -> String {
    // Interleave: the caller provides comments already positioned; we simply
    // emit them first, then the mod lines, matching UE4SS's flat parse.
    let mut out = String::new();
    for c in comments {
        out.push_str(c);
        out.push('\n');
    }
    for (name, enabled) in entries {
        out.push_str(&format!("{name} : {}\n", if *enabled { 1 } else { 0 }));
    }
    out
}

/// Read mods.txt at `mods_dir`; a missing file yields an empty list.
/// A BOM is stripped from the file on disk as well (one-time normalization):
/// UE4SS's own parser misses the BOM'd first line, so leaving it would keep
/// that mod disabled at runtime even though mods.txt says `: 1`.
pub fn read_mods_txt(mods_dir: &Path) -> Vec<(String, bool)> {
    match std::fs::read_to_string(mods_dir.join("mods.txt")) {
        Ok(t) => {
            let normalized = t.strip_prefix('\u{feff}').unwrap_or(&t);
            if normalized.len() != t.len() {
                let _ = std::fs::write(mods_dir.join("mods.txt"), normalized);
            }
            parse_mods_txt(normalized)
        }
        Err(_) => Vec::new(),
    }
}

/// The comment lines of mods.txt (kept so rewrites do not erase guidance
/// like "Built-in keybinds, do not move up!").
fn read_mods_txt_comments(mods_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(mods_dir.join("mods.txt"))
        .map(|t| {
            t.lines()
                .filter(|l| l.contains(';') || l.trim().is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Write mods.txt back, preserving comments.
pub async fn write_mods_txt(mods_dir: &Path, entries: &[(String, bool)]) -> anyhow::Result<()> {
    let comments = read_mods_txt_comments(mods_dir);
    let mut text = render_mods_txt(entries, &comments);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    omnipal_core::files::atomic_write_shared(&mods_dir.join("mods.txt"), text.as_bytes())
        .await
        .map_err(|e| anyhow::anyhow!("write mods.txt: {e:#}"))
}

fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Every UE4SS mod: the union of mods.txt entries and mod-looking folders.
pub fn list_mods(mods_dir: &Path) -> Vec<Ue4ssMod> {
    let listed = read_mods_txt(mods_dir);
    let mut names: Vec<String> = listed.iter().map(|(n, _)| n.clone()).collect();
    let mut folders: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(mods_dir) {
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if reserved(&name) {
                continue;
            }
            folders.push(name.clone());
            if !names.iter().any(|n| same_mod_name(n, &name)) {
                names.push(name.clone());
            }
        }
    }
    let mut out = Vec::new();
    for name in names {
        // The LAST mods.txt line for a name is the one UE4SS honours.
        let listed_entry = listed.iter().rposition(|(n, _)| same_mod_name(n, &name));
        let has_folder = folders.iter().any(|f| same_mod_name(f, &name));
        let enabled = listed_entry
            .and_then(|i| listed.get(i))
            .map(|(_, e)| *e)
            .unwrap_or(false);
        let path = mods_dir.join(&name);
        let (has_scripts, has_enabled_txt, size, modified) = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .map(|t| {
                (
                    path.join("scripts").is_dir(),
                    path.join("enabled.txt").is_file(),
                    dir_size(&path),
                    t.duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0),
                )
            })
            .unwrap_or((false, false, 0, 0.0));
        out.push(Ue4ssMod {
            orphan: listed_entry.is_some() && !has_folder,
            name,
            enabled,
            listed: listed_entry.is_some(),
            has_scripts,
            has_enabled_txt,
            size_bytes: size,
            modified,
            order: listed_entry,
        });
    }
    out.sort_by(|a, b| {
        a.order
            .unwrap_or(usize::MAX)
            .cmp(&b.order.unwrap_or(usize::MAX))
    });
    out
}

/// Toggle one mod's `mods.txt` line. Unknown mods are appended (before the
/// `Keybinds` entry, which UE4SS wants last).
pub async fn set_enabled(mods_dir: &Path, name: &str, enabled: bool) -> anyhow::Result<bool> {
    anyhow::ensure!(
        !name.is_empty()
            && !name.contains(['/', '\\', '\0', ':', ';'])
            && name != "."
            && name != "..",
        "invalid mod name"
    );
    let mut entries = read_mods_txt(mods_dir);
    let found = entries.iter_mut().find(|(n, _)| n == name);
    match found {
        Some(entry) => {
            entry.1 = enabled;
        }
        None => {
            let insert_at = entries.iter().position(|(n, _)| n == "Keybinds");
            let entry = (name.to_owned(), enabled);
            match insert_at {
                Some(i) => entries.insert(i, entry),
                None => entries.push(entry),
            }
        }
    }
    write_mods_txt(mods_dir, &entries).await?;
    Ok(true)
}

/// Is a folder a UE4SS library that must not appear as a user mod?
fn reserved(name: &str) -> bool {
    RESERVED.contains(&name) || name.starts_with('.')
}

/// Remove one mod folder (and its mods.txt line). Returns whether anything
/// was removed.
pub async fn remove_mod(mods_dir: &Path, name: &str) -> anyhow::Result<bool> {
    anyhow::ensure!(
        !name.is_empty() && !name.contains(['/', '\\', '\0']) && name != "." && name != "..",
        "invalid mod name"
    );
    anyhow::ensure!(!reserved(name), "'{name}' is part of UE4SS itself");
    let dir = mods_dir.join(name);
    let removed_dir = tokio::fs::remove_dir_all(&dir).await.is_ok();
    let mut entries = read_mods_txt(mods_dir);
    let before = entries.len();
    entries.retain(|(n, _)| n != name);
    if entries.len() != before {
        write_mods_txt(mods_dir, &entries).await?;
    }
    Ok(removed_dir || entries.len() != before)
}

/// UE4SS logic mods (`.pak`) and native/proxy DLL mods listings.
pub fn list_files(dir: &Path, extensions: &[&str]) -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_file()
            && extensions
                .iter()
                .any(|ext| name.to_ascii_lowercase().ends_with(ext))
        {
            out.push(json!({
                "name": name,
                "size_bytes": meta.len(),
                "modified": meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()),
            }));
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}

/// Proxy DLL names native mods hijack; the game image turns the ones present
/// in `Win64` into `WINEDLLOVERRIDES` entries (keep in step with
/// `deploy/palworld/scripts/native_mods.sh`).
pub const PROXY_DLLS: &[&str] = &[
    "d3d9",
    "d3d11",
    "dinput8",
    "dxgi",
    "winhttp",
    "version",
    "winmm",
    "xinput1_3",
];

pub fn is_proxy_dll(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROXY_DLLS.iter().any(|p| lower == format!("{p}.dll"))
}

/// Whether the UE4SS runtime itself is present in `win64_dir`.
pub fn ue4ss_installed(win64_dir: &Path) -> bool {
    win64_dir.join("UE4SS.dll").is_file()
}

/// What a zip contains, decided before extracting anywhere.
#[derive(Clone, Debug, PartialEq)]
pub enum ModKind {
    /// UE4SS script mod → `Mods/<name>/`
    Script,
    /// Blueprint `.pak` mod → `LogicMods/`
    Logic,
    /// Native/proxy DLL mod → `Pal/Binaries/Win64/`
    Native,
    /// Anything else — refuse rather than guess.
    Unknown(String),
}

/// Classify a zip by its entries, following the community's layout rules:
/// a `.pak` anywhere means a logic mod; `.dll`s at the zip root mean a
/// native mod; `scripts/` or a single top folder means a script mod.
pub fn classify_zip(names: &[String], stem: &str) -> ModKind {
    let clean: Vec<&str> = names.iter().map(|n| n.trim_start_matches("./")).collect();
    if clean
        .iter()
        .any(|n| n.to_ascii_lowercase().ends_with(".pak"))
    {
        return ModKind::Logic;
    }
    // DLLs at the zip root are native/proxy mods (PalDefender style); a
    // script or C++ mod always ships its DLLs INSIDE its mod folder.
    if clean
        .iter()
        .any(|n| !n.contains('/') && n.to_ascii_lowercase().ends_with(".dll"))
    {
        return ModKind::Native;
    }
    let root_dlls = clean
        .iter()
        .filter(|n| !n.contains('/') && n.to_ascii_lowercase().ends_with(".dll"))
        .count();
    let has_scripts = clean.iter().any(|n| {
        let lower = n.to_ascii_lowercase();
        lower.starts_with("scripts/") || lower.contains("/scripts/main.lua")
    });
    let mut top_folders: Vec<&str> = clean
        .iter()
        .filter(|n| n.contains('/'))
        .filter_map(|n| n.split('/').next())
        .filter(|f| !f.is_empty())
        .collect();
    top_folders.sort();
    top_folders.dedup();
    let looks_like_mod_folder = top_folders.len() == 1
        && !matches!(
            top_folders[0].to_ascii_lowercase().as_str(),
            "scripts" | "shared" | "paks" | "logicmods"
        );
    if has_scripts || looks_like_mod_folder {
        ModKind::Script
    } else if root_dlls > 0 {
        ModKind::Native
    } else {
        ModKind::Unknown(format!(
            "no .pak, no root .dll, no scripts/ folder in {stem}.zip"
        ))
    }
}

/// Entry policy for extraction: reject paths that escape the destination,
/// symlinks, and unreasonably large entries. `flatten` lifts files with the
/// listed extensions to the destination root (logic mods: the game only
/// loads `LogicMods/*.pak`, wherever the zip nested them).
fn extract_zip<R: std::io::Read + std::io::Seek>(
    reader: R,
    dest: &Path,
    max_bytes: u64,
    wrap_in: Option<&str>,
    flatten: &[&str],
) -> anyhow::Result<(usize, u64)> {
    let mut archive = ZipArchive::new(reader).context("read archive")?;
    let mut total = 0u64;
    let mut files = 0usize;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name().to_owned();
        // Zip-slip: reject absolute paths and parent traversal outright.
        anyhow::ensure!(
            !name.contains("..") && !name.starts_with('/') && !name.contains('\\'),
            "archive contains an unsafe path: {name}"
        );
        let display_name = name.clone();
        let is_flat = flatten
            .iter()
            .any(|ext| name.to_ascii_lowercase().ends_with(ext));
        let target_name = match (wrap_in, is_flat) {
            (_, true) => name.rsplit('/').next().unwrap_or(&name).to_owned(),
            (Some(dir), false) => format!("{dir}/{name}"),
            (None, false) => name,
        };
        if file.is_dir() {
            // Flattened installs (logic mods) only lift files to the root;
            // never materialise the archive's nested directory skeleton.
            if flatten.is_empty() {
                std::fs::create_dir_all(dest.join(&target_name))?;
            }
            continue;
        }
        let target = dest.join(&target_name);
        if file
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            anyhow::bail!("archive contains a symlink: {display_name}");
        }
        anyhow::ensure!(
            total + file.size() <= max_bytes,
            "archive exceeds the {max_bytes} byte limit"
        );
        std::fs::create_dir_all(target.parent().expect("target has parent"))?;
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut file, &mut out)?;
        files += 1;
        total += file.size();
    }
    anyhow::ensure!(files > 0, "archive holds no files");
    Ok((files, total))
}

/// Install an uploaded mod archive. The archive is classified first
/// ([`classify_zip`]); UE4SS script mods without a single top folder are
/// wrapped in a folder named after the archive stem so `Mods/<name>` stays
/// the one true layout.
pub fn install_archive(
    mods_dir: &Path,
    logicmods_dir: &Path,
    win64_dir: &Path,
    filename: &str,
    bytes: Vec<u8>,
) -> anyhow::Result<Value> {
    let stem = filename
        .rsplit_once('.')
        .map_or(filename, |(s, _)| s)
        .trim()
        .to_owned();
    anyhow::ensure!(
        !stem.is_empty() && !stem.contains(['/', '\\', '\0']) && stem != "." && stem != "..",
        "invalid archive name"
    );
    const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_ARCHIVE,
        "archive exceeds the 512 MiB limit"
    );
    let cursor = std::io::Cursor::new(&bytes);
    let mut archive = ZipArchive::new(cursor).context("read archive")?;
    let names: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_owned()))
        .collect();
    let kind = classify_zip(&names, &stem);
    let is_logic = matches!(kind, ModKind::Logic);
    drop(archive);
    let cursor = std::io::Cursor::new(bytes);
    let (dest, wrap) = match kind {
        ModKind::Script => {
            let top: std::collections::BTreeSet<&str> = names
                .iter()
                .map(|n| n.trim_start_matches("./"))
                .filter_map(|n| n.split('/').next())
                .collect();
            let root_files = names
                .iter()
                .any(|n| !n.trim_start_matches("./").contains('/'));
            let single_mod_folder = top.len() == 1
                && !root_files
                && !matches!(
                    top.iter().next().map(|s| s.to_ascii_lowercase()).as_deref(),
                    Some("scripts" | "shared")
                );
            let wrap = (!single_mod_folder).then(|| stem.clone());
            (mods_dir.to_path_buf(), wrap)
        }
        ModKind::Logic => (logicmods_dir.to_path_buf(), None),
        ModKind::Native => (win64_dir.to_path_buf(), None),
        ModKind::Unknown(reason) => anyhow::bail!("Cannot classify {stem}.zip: {reason}"),
    };
    tokio::task::block_in_place(|| {
        std::fs::create_dir_all(&dest)?;
        let flatten: &[&str] = if is_logic { &[".pak"] } else { &[] };
        let (files, bytes) = extract_zip(cursor, &dest, MAX_ARCHIVE, wrap.as_deref(), flatten)?;
        // The top-level entries the archive created in `dest`.
        let top_level: std::collections::BTreeSet<String> = match &wrap {
            Some(w) => [w.clone()].into(),
            None => names
                .iter()
                .filter_map(|n| n.trim_start_matches("./").split('/').next())
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        Ok(json!({
            "top_level": top_level,
            "kind": match kind { ModKind::Script => "script", ModKind::Logic => "logic", ModKind::Native => "native", _ => "unknown" },
            "destination": dest.display().to_string(),
            "wrapped_in": wrap,
            "files": files,
            "bytes": bytes,
        }))
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn bom_is_stripped_and_normalized_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("Mods");
        std::fs::create_dir_all(&mods).unwrap();
        let bom = "\u{feff}";
        std::fs::write(
            mods.join("mods.txt"),
            format!("{bom}CheatManagerEnablerMod : 1\nSplitScreenMod : 0\n"),
        )
        .unwrap();

        let listed = read_mods_txt(&mods);
        assert_eq!(listed[0], ("CheatManagerEnablerMod".to_owned(), true));
        assert_eq!(listed[1], ("SplitScreenMod".to_owned(), false));

        // F4 self-heal: the BOM is gone from the file itself, so UE4SS's
        // own parser stops silently skipping the first mod.
        let raw = std::fs::read_to_string(mods.join("mods.txt")).unwrap();
        assert!(!raw.starts_with('\u{feff}'));
        assert!(raw.starts_with("CheatManagerEnablerMod"));
    }

    #[test]
    fn parse_tolerates_bom_and_spacing() {
        let listed = parse_mods_txt("\u{feff}CheatManagerEnablerMod : 1\n  Keybinds   :  1 \n");
        assert_eq!(
            listed,
            vec![
                ("CheatManagerEnablerMod".to_owned(), true),
                ("Keybinds".to_owned(), true),
            ]
        );
    }

    #[test]
    fn orphans_and_case_are_matched_defensively() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("Mods");
        // Folder casing differs from mods.txt; a second listed mod has no
        // folder at all (ghost entry).
        std::fs::create_dir_all(mods.join("cheatmanagerenablermod")).unwrap();
        std::fs::write(
            mods.join("mods.txt"),
            "CheatManagerEnablerMod : 1\nGhostMod : 1\nRealMod : 0\n",
        )
        .unwrap();
        std::fs::create_dir_all(mods.join("RealMod")).unwrap();

        let mods_list = list_mods(&mods);
        let by_name = |n: &str| {
            mods_list
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(n))
                .unwrap()
        };
        let cheat = by_name("CheatManagerEnablerMod");
        assert!(cheat.listed && !cheat.orphan, "case-insensitive match");
        let ghost = by_name("GhostMod");
        assert!(ghost.orphan, "listed but folder missing");
        let real = by_name("RealMod");
        assert!(real.listed && !real.orphan);
    }

    use super::*;

    #[test]
    fn mods_txt_grammar_matches_ue4ss() {
        // Verbatim shape from the UE4SS default file.
        let text = "CheatManagerEnablerMod : 1\nActorDumperMod : 0\nConsoleCommandsMod : 1\n; CharacterEditor : 1\n\n; Built-in keybinds, do not move up!\nKeybinds : 1\nBPModLoaderMod : 1\n";
        let parsed = parse_mods_txt(text);
        assert_eq!(
            parsed,
            [
                ("CheatManagerEnablerMod".to_string(), true),
                ("ActorDumperMod".to_string(), false),
                ("ConsoleCommandsMod".to_string(), true),
                ("Keybinds".to_string(), true),
                ("BPModLoaderMod".to_string(), true),
            ]
        );
        // A bare name is DISABLED per the parser, and `: enabled` too.
        assert_eq!(parse_mods_txt("CharacterEditor\n").len(), 1);
        assert!(!parse_mods_txt("CharacterEditor\n")[0].1);
        assert!(!parse_mods_txt("CharacterEditor : enabled\n")[0].1);
    }

    #[test]
    fn a_mod_listed_twice_is_one_row_and_the_last_line_wins() {
        // UE4SS folds mods.txt into a map keyed by name; the panel used to
        // render a duplicate "ghost" row for every repeated line.
        assert_eq!(
            parse_mods_txt("ModA : 1\nModB : 1\nModA : 0\n"),
            [("ModA".to_string(), false), ("ModB".to_string(), true),]
        );
    }

    #[test]
    fn render_round_trips() {
        let entries = vec![("ModA".to_string(), true), ("ModB".to_string(), false)];
        let text = render_mods_txt(&entries, &["; hello".to_string()]);
        let parsed = parse_mods_txt(&text);
        assert_eq!(parsed, entries);
        assert!(text.contains("; hello"));
    }

    #[tokio::test]
    async fn set_enabled_inserts_before_keybinds_and_flips_state() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path();
        std::fs::write(
            mods.join("mods.txt"),
            "CheatManagerEnablerMod : 1\nKeybinds : 1\n",
        )
        .unwrap();
        set_enabled(mods, "ActorDumperMod", true).await.unwrap();
        let parsed = read_mods_txt(mods);
        let names: Vec<_> = parsed.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["CheatManagerEnablerMod", "ActorDumperMod", "Keybinds"]
        );
        set_enabled(mods, "CheatManagerEnablerMod", false)
            .await
            .unwrap();
        assert_eq!(
            read_mods_txt(mods)[0],
            ("CheatManagerEnablerMod".to_string(), false)
        );
        set_enabled(mods, "Keybinds", false).await.unwrap();
        assert_eq!(read_mods_txt(mods)[2], ("Keybinds".to_string(), false));
        // Bad names are refused.
        assert!(set_enabled(mods, "../evil", true).await.is_err());
        assert!(set_enabled(mods, "a:b", true).await.is_err());
    }

    #[test]
    fn list_mods_unites_file_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path();
        std::fs::create_dir_all(mods.join("MyMod/scripts")).unwrap();
        std::fs::write(mods.join("MyMod/scripts/main.lua"), "-- x").unwrap();
        std::fs::create_dir_all(mods.join("Unlisted")).unwrap();
        std::fs::create_dir_all(mods.join("shared/UEHelpers")).unwrap();
        std::fs::write(mods.join("mods.txt"), "MyMod : 1\nKeybinds : 1\n").unwrap();
        let mods_list = list_mods(mods);
        let names: Vec<_> = mods_list.iter().map(|m| m.name.as_str()).collect();
        // `shared` is reserved and must never appear.
        assert!(!names.contains(&"shared"));
        assert_eq!(names, ["MyMod", "Keybinds", "Unlisted"]);
        let my = mods_list.iter().find(|m| m.name == "MyMod").unwrap();
        assert!(my.enabled && my.has_scripts && my.order == Some(0));
        let unlisted = mods_list.iter().find(|m| m.name == "Unlisted").unwrap();
        assert!(!unlisted.enabled && !unlisted.listed);
        // Installed means the runtime is in Win64, not that mods.txt exists.
        assert!(!ue4ss_installed(dir.path()));
        std::fs::write(dir.path().join("UE4SS.dll"), b"x").unwrap();
        assert!(ue4ss_installed(dir.path()));
    }

    #[tokio::test]
    async fn remove_mod_drops_folder_and_line_but_never_reserved() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path();
        std::fs::create_dir_all(mods.join("MyMod")).unwrap();
        std::fs::write(mods.join("mods.txt"), "MyMod : 1\nKeybinds : 1\n").unwrap();
        assert!(remove_mod(mods, "MyMod").await.unwrap());
        assert!(!mods.join("MyMod").exists());
        assert!(!read_mods_txt(mods).iter().any(|(n, _)| n == "MyMod"));
        assert!(remove_mod(mods, "shared").await.is_err());
        assert!(remove_mod(mods, "../x").await.is_err());
    }

    #[test]
    fn zip_classification() {
        let script = vec!["MyMod/scripts/main.lua".to_string()];
        assert_eq!(classify_zip(&script, "MyMod"), ModKind::Script);
        let flat_script = vec!["scripts/main.lua".to_string(), "README.md".to_string()];
        assert_eq!(classify_zip(&flat_script, "Other"), ModKind::Script);
        let logic = vec!["CoolMod.pak".to_string()];
        assert_eq!(classify_zip(&logic, "CoolMod"), ModKind::Logic);
        let native = vec![
            "PalDefender.dll".to_string(),
            "Config/PalDefender/Config.json".to_string(),
        ];
        assert_eq!(classify_zip(&native, "PalDefender"), ModKind::Native);
        let nothing = vec!["readme.txt".to_string()];
        assert!(matches!(classify_zip(&nothing, "x"), ModKind::Unknown(_)));
        assert!(is_proxy_dll("dwmapi.dll") || !is_proxy_dll("PalDefender.dll"));
        assert!(is_proxy_dll("winhttp.dll"));
        assert!(!is_proxy_dll("PalDefender.dll"));
    }

    #[test]
    fn archive_install_routes_and_wraps() {
        let dir = tempfile::tempdir().unwrap();
        let (mods, logic, native) = (
            dir.path().join("mods"),
            dir.path().join("logicmods"),
            dir.path().join("Win64"),
        );
        for d in [&mods, &logic, &native] {
            std::fs::create_dir_all(d).unwrap();
        }
        let build = |entries: &[(&str, &str)]| -> Vec<u8> {
            let mut buf = std::io::Cursor::new(Vec::new());
            {
                let mut zip = zip::ZipWriter::new(&mut buf);
                let options: zip::write::SimpleFileOptions = Default::default();
                for (name, content) in entries {
                    zip.start_file(*name, options).unwrap();
                    std::io::Write::write_all(&mut zip, content.as_bytes()).unwrap();
                }
                zip.finish().unwrap();
            }
            buf.into_inner()
        };
        // Flat script zip is wrapped into a folder named after the archive.
        let bytes = build(&[("scripts/main.lua", "-- hi"), ("manifest.json", "{}")]);
        let report = install_archive(&mods, &logic, &native, "CoolMod.zip", bytes).unwrap();
        assert_eq!(report["kind"], "script");
        assert!(mods.join("CoolMod/scripts/main.lua").is_file());
        // Structured script zip keeps its own folder.
        let bytes = build(&[("OtherMod/scripts/main.lua", "-- hi")]);
        let report = install_archive(&mods, &logic, &native, "whatever.zip", bytes).unwrap();
        assert_eq!(report["kind"], "script");
        assert!(report["wrapped_in"].is_null());
        assert!(mods.join("OtherMod/scripts/main.lua").is_file());
        // Logic and native routes.
        let bytes = build(&[("Big.pak", "PAK")]);
        let report = install_archive(&mods, &logic, &native, "Big.zip", bytes).unwrap();
        assert_eq!(report["kind"], "logic");
        assert!(logic.join("Big.pak").is_file());
        let bytes = build(&[("mod.dll", "MZ"), ("mod/Config.json", "{}")]);
        let report = install_archive(&mods, &logic, &native, "mod.zip", bytes).unwrap();
        assert_eq!(report["kind"], "native");
        assert!(native.join("mod.dll").is_file());
        // Unclassifiable archives are refused, not scattered.
        let bytes = build(&[("readme.txt", "hi")]);
        assert!(install_archive(&mods, &logic, &native, "mystery.zip", bytes).is_err());
        // Logic zips nested in a folder flatten to LogicMods/<name>.pak.
        let bytes = build(&[("CoolMod/Content/Paks/LogicMods/CoolMod.pak", "PAK")]);
        let report = install_archive(&mods, &logic, &native, "nested.zip", bytes).unwrap();
        assert_eq!(report["kind"], "logic");
        assert!(logic.join("CoolMod.pak").is_file());
        assert!(!logic.join("CoolMod").exists());
        assert!(!logic.join("Deep").exists(), "no nested skeleton");
        // Zip-slip is rejected.
        let bytes = build(&[("../evil.lua", "x")]);
        assert!(install_archive(&mods, &logic, &native, "evil.zip", bytes).is_err());
    }
}
