//! Archive creation, verification, and restore for `Pal/Saved`.
//!
//! Archives are `tar.gz` with a top-level `Saved/` directory — the same
//! shape psp's `backup.sh` produces (`tar -zcf … "Saved/"`), so an archive
//! made by either side restores with the other. The game's rolling
//! `backup/` folders, crash dumps, and logs are skipped: they are large,
//! reproducible, and not part of the world.

use anyhow::{Context, bail};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::path::{Component, Path, PathBuf};

/// Top-level directory inside every archive.
pub const ROOT: &str = "Saved";
/// Path components never archived.
const SKIP_DIRS: &[&str] = &["backup", "Crashes", "Logs", "crashes", "logs"];
/// One restored archive may not exceed this uncompressed size (zip-bomb guard).
const MAX_RESTORE_BYTES: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
}

fn should_skip(name: &str) -> bool {
    SKIP_DIRS.contains(&name)
}

/// Tar the contents of `source` (the instance's `server/` dir) into `dest`.
pub fn create(
    source: &Path,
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
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_file()
            && !entry
                .path()
                .components()
                .any(|c| matches!(c, Component::Normal(n) if should_skip(&n.to_string_lossy())))
        {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    let file = std::fs::File::create(dest).with_context(|| format!("create {}", dest.display()))?;
    let mut encoder = GzEncoder::new(file, level);
    let mut builder = tar::Builder::new(&mut encoder);
    let mut stats = Stats::default();
    let mut done = 0u64;
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry?;
        let path = entry.path();
        let rel = path.strip_prefix(source).unwrap_or(path);
        if rel
            .components()
            .any(|c| matches!(c, Component::Normal(n) if should_skip(&n.to_string_lossy())))
        {
            if entry.file_type().is_file() {
                stats.skipped += 1;
            }
            continue;
        }
        let m = entry.metadata()?;
        if m.is_symlink() {
            // Symlinks are never followed into an archive.
            continue;
        }
        let mut header = tar::Header::new_gnu();
        if m.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
        } else if m.is_file() {
            header.set_entry_type(tar::EntryType::Regular);
            header.set_size(m.len());
            header.set_mode(0o644);
        } else {
            continue;
        }
        header.set_mtime(
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
        );
        let name = PathBuf::from(ROOT).join(rel);
        if m.is_dir() {
            builder.append_data(&mut header, name, std::io::empty())?;
            continue;
        }
        builder.append_data(&mut header, name, &mut std::fs::File::open(path)?)?;
        if m.is_file() {
            stats.files += 1;
            stats.bytes += m.len();
            done += m.len();
            progress(done, total);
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

/// Cheap checks before a restore stops the server: the archive opens, is a
/// gzip tar, carries `Saved/`, and stays within the size budget.
pub fn prevalidate(path: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(path).context("open archive")?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let mut total = 0u64;
    let (mut saw_root, mut saw_save) = (false, false);
    for entry in archive.entries()? {
        let entry = entry?;
        let name = entry.path()?.to_path_buf();
        if name
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            bail!("archive holds an unsafe path: {}", name.display());
        }
        let mut parts = name.components();
        if matches!(parts.next(), Some(Component::Normal(n)) if n == ROOT) {
            saw_root = true;
            if matches!(parts.next(), Some(Component::Normal(n)) if n == "SaveGames" || n == "Config")
            {
                saw_save = true;
            }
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
        if name
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            bail!("archive holds an unsafe path: {}", name.display());
        }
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
        let stats = create(&source, &dest, "deflate", &|_, _| {}).unwrap();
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
    fn prevalidate_rejects_foreign_archives() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = dir.path().join("x");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join("random.txt"), b"x").unwrap();
        let dest = dir.path().join("foreign.tar.gz");
        create(&foreign, &dest, "store", &|_, _| {}).unwrap();
        assert!(prevalidate(&dest).is_err());
        let not_gz = dir.path().join("plain.gz");
        std::fs::write(&not_gz, b"nope").unwrap();
        assert!(prevalidate(&not_gz).is_err());
    }
}
