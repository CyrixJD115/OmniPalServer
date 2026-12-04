//! Archive creation, verification, and restore staging for instance exports.
//!
//! Archives are `tar.gz` built from sections and hold up to three top-level
//! directories:
//!
//! * `Saved/` — `Pal/Saved` (config + worlds), the same shape psp's
//!   `backup.sh` produces (`tar -zcf … "Saved/"`), so an archive made by
//!   either side restores with the other.
//! * `Panel/` — the panel's own `whitelist.yaml` and `bans.yaml`.
//! * `Mods/`  — UE4SS, logic and native mod trees.
//!
//! The game's rolling `backup/` folders, crash dumps, and logs are never
//! archived: they are large, reproducible, and not part of the world.

use anyhow::{Context, bail};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::path::{Component, Path, PathBuf};

/// Top-level directory holding `Pal/Saved`.
pub const ROOT: &str = "Saved";
/// Top-level directory holding the panel's whitelist and bans.
pub const PANEL: &str = "Panel";
/// Top-level directory holding the mod trees.
pub const MODS: &str = "Mods";
/// Path components never archived.
pub const SKIP_DIRS: &[&str] = &["backup", "Crashes", "Logs", "crashes", "logs"];
/// One restored archive may not exceed this uncompressed size (zip-bomb guard).
const MAX_RESTORE_BYTES: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
}

/// One tree (or a single file) copied into an archive under `prefix`.
/// A source that does not exist is skipped silently, so optional sections
/// (no mods installed, no bans yet) need no special casing.
#[derive(Clone, Debug)]
pub struct Section {
    pub source: PathBuf,
    /// Path inside the archive (`Saved/…`, `Panel/…`, `Mods/…`).
    pub prefix: PathBuf,
    /// Directory names never descended into.
    pub skip: Vec<&'static str>,
}

impl Section {
    pub fn tree(
        source: impl Into<PathBuf>,
        prefix: impl Into<PathBuf>,
        skip: &[&'static str],
    ) -> Self {
        Self {
            source: source.into(),
            prefix: prefix.into(),
            skip: skip.to_vec(),
        }
    }
    pub fn file(source: impl Into<PathBuf>, prefix: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
            prefix: prefix.into(),
            skip: Vec::new(),
        }
    }
}

fn skipped(name: &str, skip: &[&str]) -> bool {
    skip.contains(&name)
}

/// Uncompressed bytes a section contributes, plus the files it skips.
fn measure(section: &Section) -> anyhow::Result<(u64, u64)> {
    let Ok(meta) = std::fs::symlink_metadata(&section.source) else {
        return Ok((0, 0));
    };
    if meta.file_type().is_symlink() {
        return Ok((0, 0));
    }
    if meta.is_file() {
        return Ok((meta.len(), 0));
    }
    if !meta.is_dir() {
        return Ok((0, 0));
    }
    let mut total = 0u64;
    let mut skipped_files = 0u64;
    for entry in walkdir::WalkDir::new(&section.source).follow_links(false) {
        let entry = entry?;
        let file_type = entry.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let under_skipped = entry.depth() > 0
            && entry
                .path()
                .strip_prefix(&section.source)
                .unwrap_or(entry.path())
                .components()
                .any(|c| matches!(c, Component::Normal(n) if skipped(&n.to_string_lossy(), &section.skip)));
        if under_skipped {
            skipped_files += 1;
        } else {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    Ok((total, skipped_files))
}

fn set_mtime(header: &mut tar::Header, meta: &std::fs::Metadata) {
    header.set_mtime(
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
}

fn append(
    builder: &mut tar::Builder<&mut GzEncoder<std::fs::File>>,
    section: &Section,
    stats: &mut Stats,
    progress: &mut dyn FnMut(u64),
) -> anyhow::Result<()> {
    let meta = match std::fs::symlink_metadata(&section.source) {
        Ok(m) => m,
        // Optional sections simply do not exist yet.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() {
        // Symlinks are never followed into an archive.
        return Ok(());
    }
    if meta.is_file() {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(meta.len());
        header.set_mode(0o644);
        set_mtime(&mut header, &meta);
        builder.append_data(
            &mut header,
            &section.prefix,
            &mut std::fs::File::open(&section.source)?,
        )?;
        stats.files += 1;
        stats.bytes += meta.len();
        progress(meta.len());
        return Ok(());
    }
    if !meta.is_dir() {
        return Ok(());
    }
    let skip = section.skip.as_slice();
    for entry in walkdir::WalkDir::new(&section.source)
        .follow_links(false)
        .into_iter()
        .filter_entry(move |e| e.depth() == 0 || !skipped(&e.file_name().to_string_lossy(), skip))
    {
        let entry = entry?;
        let rel = entry
            .path()
            .strip_prefix(&section.source)
            .unwrap_or(entry.path());
        let m = entry.metadata()?;
        if m.is_symlink() {
            continue;
        }
        let mut header = tar::Header::new_gnu();
        if m.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
            set_mtime(&mut header, &m);
            builder.append_data(&mut header, section.prefix.join(rel), std::io::empty())?;
        } else if m.is_file() {
            header.set_entry_type(tar::EntryType::Regular);
            header.set_size(m.len());
            header.set_mode(0o644);
            set_mtime(&mut header, &m);
            builder.append_data(
                &mut header,
                section.prefix.join(rel),
                &mut std::fs::File::open(entry.path())?,
            )?;
            stats.files += 1;
            stats.bytes += m.len();
            progress(m.len());
        }
    }
    Ok(())
}

/// Write `plan` into `dest` as one `tar.gz`, reporting `(done, total)` as
/// uncompressed bytes.
pub fn create(
    plan: &[Section],
    dest: &Path,
    compression: &str,
    progress: &dyn Fn(u64, u64),
) -> anyhow::Result<Stats> {
    let level = if compression == "store" {
        Compression::fast()
    } else {
        Compression::default()
    };
    // Size pass for progress reporting.
    let mut total = 0u64;
    let mut skipped_files = 0u64;
    for section in plan {
        let (bytes, skipped) = measure(section)?;
        total += bytes;
        skipped_files += skipped;
    }
    let file = std::fs::File::create(dest).with_context(|| format!("create {}", dest.display()))?;
    let mut encoder = GzEncoder::new(file, level);
    let mut builder = tar::Builder::new(&mut encoder);
    let mut stats = Stats {
        skipped: skipped_files,
        ..Stats::default()
    };
    let mut done = 0u64;
    {
        let mut report = |added: u64| {
            done += added;
            progress(done, total);
        };
        for section in plan {
            append(&mut builder, section, &mut stats, &mut report)?;
        }
    }
    builder.finish()?;
    drop(builder);
    let file = encoder.finish()?;
    file.sync_all()?;
    Ok(stats)
}

/// Fully read an archive (gzip CRC + tar structure) and return its stats.
pub fn verify(path: &Path) -> anyhow::Result<(u64, u64)> {
    let file = std::fs::File::open(path)?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let mut entries = 0u64;
    let mut bytes = 0u64;
    for entry in archive.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_file() {
            entries += 1;
            bytes += entry.header().size().unwrap_or(0);
        }
    }
    Ok((entries, bytes))
}

fn safe_name(name: &Path) -> anyhow::Result<()> {
    if name
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        bail!("archive holds an unsafe path: {}", name.display());
    }
    if name.components().count() > 64 {
        bail!("archive holds an unreasonable path: {}", name.display());
    }
    Ok(())
}

/// Cheap checks before a restore stops the server: the archive opens, is a
/// gzip tar, carries a `Saved/` tree, stays within the size budget, and
/// holds nothing outside the three known top-level directories.
pub fn prevalidate(path: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(path).context("open archive")?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let mut total = 0u64;
    let (mut saw_root, mut saw_save) = (false, false);
    for entry in archive.entries()? {
        let entry = entry?;
        let name = entry.path()?.to_path_buf();
        safe_name(&name)?;
        let mut parts = name.components();
        match parts.next() {
            // A bare `./` entry carries nothing.
            Some(Component::CurDir) if parts.next().is_none() => {}
            Some(Component::Normal(top)) => {
                let top = top.to_string_lossy();
                if ![ROOT, PANEL, MODS].contains(&top.as_ref()) {
                    bail!(
                        "archive holds an unexpected top-level entry: {}",
                        name.display()
                    );
                }
                if top == ROOT {
                    saw_root = true;
                    if matches!(parts.next(), Some(Component::Normal(n)) if n == "SaveGames" || n == "Config")
                    {
                        saw_save = true;
                    }
                }
            }
            _ => bail!("archive holds an unexpected entry: {}", name.display()),
        }
        total += entry.header().size().unwrap_or(0);
        anyhow::ensure!(
            total <= MAX_RESTORE_BYTES,
            "archive is too large to restore"
        );
    }
    anyhow::ensure!(
        saw_root && saw_save,
        "archive does not contain a {ROOT}/SaveGames or {ROOT}/Config tree"
    );
    Ok(())
}

/// Extract into `staging` (an empty directory). Returns extracted file count.
pub fn extract_to(path: &Path, staging: &Path) -> anyhow::Result<u64> {
    std::fs::create_dir_all(staging)?;
    let file = std::fs::File::open(path)?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    archive.set_preserve_permissions(true);
    let mut files = 0u64;
    for entry in archive.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_path_buf();
        safe_name(&name)?;
        if entry.header().entry_type().is_symlink() {
            bail!("archive holds a symlink: {}", name.display());
        }
        let target = staging.join(&name);
        if entry.header().entry_type().is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        std::fs::create_dir_all(target.parent().context("no parent")?)?;
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
        files += 1;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(dir: &Path) {
        std::fs::create_dir_all(dir.join("Config/WindowsServer")).unwrap();
        std::fs::create_dir_all(dir.join("SaveGames/0/WORLD/Players")).unwrap();
        std::fs::create_dir_all(dir.join("SaveGames/0/WORLD/backup")).unwrap();
        std::fs::create_dir_all(dir.join("Logs")).unwrap();
        std::fs::write(
            dir.join("Config/WindowsServer/PalWorldSettings.ini"),
            b"ini",
        )
        .unwrap();
        std::fs::write(dir.join("SaveGames/0/WORLD/Level.sav"), vec![7u8; 4096]).unwrap();
        std::fs::write(dir.join("SaveGames/0/WORLD/Players/P.sav"), b"p").unwrap();
        std::fs::write(dir.join("SaveGames/0/WORLD/backup/old.sav"), b"old").unwrap();
        std::fs::write(dir.join("Logs/x.log"), b"log").unwrap();
    }

    #[test]
    fn create_verify_extract_round_trip_skips_game_backups() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("server");
        tree(&source);
        let dest = dir.path().join("b.tar.gz");
        let plan = vec![Section::tree(&source, ROOT, SKIP_DIRS)];
        let stats = create(&plan, &dest, "deflate", &|_, _| {}).unwrap();
        assert_eq!(stats.files, 3);
        assert_eq!(stats.skipped, 2, "backup/ and Logs/ are skipped");
        assert_eq!(stats.bytes, 3 + 4096 + 1);
        assert_eq!(verify(&dest).unwrap(), (3, 3 + 4096 + 1));
        prevalidate(&dest).unwrap();
        let staging = dir.path().join("staging");
        assert_eq!(extract_to(&dest, &staging).unwrap(), 3);
        assert!(
            staging
                .join("Saved/Config/WindowsServer/PalWorldSettings.ini")
                .is_file()
        );
        assert!(staging.join("Saved/SaveGames/0/WORLD/Level.sav").is_file());
        assert!(!staging.join("Saved/SaveGames/0/WORLD/backup").exists());
        assert!(!staging.join("Saved/Logs").exists());
    }

    #[test]
    fn sections_add_files_trees_and_skip_missing_sources() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("server");
        tree(&source);
        let panel = dir.path().join("panel");
        std::fs::create_dir_all(&panel).unwrap();
        std::fs::write(panel.join("bans.yaml"), b"bans: []").unwrap();
        let mods = dir.path().join("mods");
        std::fs::create_dir_all(mods.join("ModA/scripts")).unwrap();
        std::fs::write(mods.join("mods.txt"), b"ModA").unwrap();
        std::fs::write(mods.join("ModA/scripts/a.lua"), b"-- a").unwrap();
        let dest = dir.path().join("export.tar.gz");
        // One native-style snapshot plus optional sections, one of which
        // (whitelist.yaml) does not exist.
        let snapshot = source.join("SaveGames/0/WORLD/backup/world/Dated_2026.11.30-04.00.00");
        std::fs::create_dir_all(snapshot.join("Players")).unwrap();
        std::fs::write(snapshot.join("Level.sav"), b"level").unwrap();
        std::fs::write(snapshot.join("Players/P.sav"), b"p").unwrap();
        let plan = vec![
            Section::tree(&snapshot, "Saved/SaveGames/0/WORLD", SKIP_DIRS),
            Section::tree(
                source.join("Config/WindowsServer"),
                "Saved/Config/WindowsServer",
                &[],
            ),
            Section::file(panel.join("whitelist.yaml"), "Panel/whitelist.yaml"),
            Section::file(panel.join("bans.yaml"), "Panel/bans.yaml"),
            Section::tree(&mods, "Mods/mods", &[]),
            Section::tree(dir.path().join("nope"), "Mods/logicmods", &[]),
        ];
        let stats = create(&plan, &dest, "store", &|_, _| {}).unwrap();
        // Level.sav, Players/P.sav, PalWorldSettings.ini, bans.yaml, mods.txt, a.lua.
        assert_eq!(stats.files, 6);
        assert_eq!(stats.skipped, 0);
        prevalidate(&dest).unwrap();
        let staging = dir.path().join("staging");
        extract_to(&dest, &staging).unwrap();
        // The snapshot's contents land where the world lives, so the
        // archive restores as a world — not as a folder inside one.
        assert!(staging.join("Saved/SaveGames/0/WORLD/Level.sav").is_file());
        assert!(
            staging
                .join("Saved/SaveGames/0/WORLD/Players/P.sav")
                .is_file()
        );
        assert!(!staging.join("Saved/SaveGames/0/WORLD/backup").exists());
        assert!(
            staging
                .join("Saved/Config/WindowsServer/PalWorldSettings.ini")
                .is_file()
        );
        assert!(staging.join("Panel/bans.yaml").is_file());
        assert!(!staging.join("Panel/whitelist.yaml").exists());
        assert!(staging.join("Mods/mods/ModA/scripts/a.lua").is_file());
        assert!(!staging.join("Mods/logicmods").exists());
    }

    #[test]
    fn configs_can_be_left_out_of_a_live_export() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("server");
        tree(&source);
        let dest = dir.path().join("noconfig.tar.gz");
        let plan = vec![Section::tree(
            &source,
            ROOT,
            &["backup", "Crashes", "Logs", "crashes", "logs", "Config"],
        )];
        let stats = create(&plan, &dest, "deflate", &|_, _| {}).unwrap();
        assert_eq!(stats.files, 2, "only the world files remain");
        // A world without configs is still a restorable archive.
        prevalidate(&dest).unwrap();
        let staging = dir.path().join("staging");
        extract_to(&dest, &staging).unwrap();
        assert!(!staging.join("Saved/Config").exists());
        assert!(staging.join("Saved/SaveGames/0/WORLD/Level.sav").is_file());
    }

    #[test]
    fn prevalidate_rejects_foreign_archives() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = dir.path().join("x");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join("random.txt"), b"x").unwrap();
        let dest = dir.path().join("foreign.tar.gz");
        create(
            &[Section::tree(&foreign, ROOT, &[])],
            &dest,
            "store",
            &|_, _| {},
        )
        .unwrap();
        assert!(prevalidate(&dest).is_err());
        let not_gz = dir.path().join("plain.gz");
        std::fs::write(&not_gz, b"nope").unwrap();
        assert!(prevalidate(&not_gz).is_err());
    }

    #[test]
    fn prevalidate_rejects_unknown_top_level_entries() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("server");
        tree(&source);
        let stray = dir.path().join("stray");
        std::fs::create_dir_all(&stray).unwrap();
        std::fs::write(stray.join("passwd"), b"root").unwrap();
        let dest = dir.path().join("sneaky.tar.gz");
        let plan = vec![
            Section::tree(&source, ROOT, SKIP_DIRS),
            Section::tree(&stray, "etc", &[]),
        ];
        create(&plan, &dest, "store", &|_, _| {}).unwrap();
        assert!(prevalidate(&dest).is_err());
    }
}
