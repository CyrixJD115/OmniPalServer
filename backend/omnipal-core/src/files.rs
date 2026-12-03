//! Filesystem operations are constrained to configured roots; symlinks are rejected.
use crate::error::{ApiError, Result};
use std::path::{Component, Path, PathBuf};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub fn component(name: &str) -> Result<&str> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(ApiError::bad("Invalid filename"));
    }
    Ok(name)
}
/// Upload filename sanitization shared by every multipart upload route
/// (mod archives and the file explorer): only the final path segment
/// survives, and it must be a plain, non-traversing name. Client-supplied
/// names may carry directories (`dir/mod.zip`) or Windows separators — the
/// basename is taken rather than trusted, while anything that is empty, a
/// dot segment, or NUL-bearing is rejected outright.
pub fn sanitize_filename(name: &str) -> Result<&str> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    component(base)
}
pub async fn safe_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(ApiError::bad("Invalid path"));
    }
    let root = tokio::fs::canonicalize(root).await?;
    let mut target = root.clone();
    for part in relative.components() {
        target.push(part);
        match tokio::fs::symlink_metadata(&target).await {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(ApiError::bad("Symlinks are not allowed"));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    if !target.starts_with(&root) {
        return Err(ApiError::bad("Path outside configured root"));
    }
    Ok(target)
}
/// Atomic replacement on the same filesystem. Restrictive permissions protect auth data.
pub async fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing parent"))?;
    tokio::fs::create_dir_all(parent).await?;
    let temp = parent.join(format!(".{}.tmp", Uuid::new_v4()));
    let result = async {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut f = options.open(&temp).await?;
        f.write_all(bytes).await?;
        f.sync_all().await?;
        drop(f);
        tokio::fs::rename(&temp, path).await?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    result
}
/// Like [`atomic_write`], but with world-readable permissions (0o644) for
/// game files the server container must be able to read as another uid.
pub async fn atomic_write_shared(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing parent"))?;
    tokio::fs::create_dir_all(parent).await?;
    let temp = parent.join(format!(".{}.tmp", Uuid::new_v4()));
    let result = async {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o644);
        let mut f = options.open(&temp).await?;
        f.write_all(bytes).await?;
        f.sync_all().await?;
        drop(f);
        tokio::fs::rename(&temp, path).await?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    result
}
pub async fn dirs(root: &Path) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e.into()),
    };
    while let Some(entry) = entries.next_entry().await? {
        if entry.file_type().await?.is_dir() {
            result.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    result.sort();
    Ok(result)
}

/// A bounded directory tree for the file browser: symlinks are reported,
/// never followed; `budget` caps the number of nodes.
pub fn tree(root: &Path) -> anyhow::Result<serde_json::Value> {
    use serde_json::json;
    fn walk(path: &Path, budget: &mut usize, depth: usize) -> anyhow::Result<serde_json::Value> {
        anyhow::ensure!(*budget > 0 && depth < 64, "tree exceeds limit");
        *budget -= 1;
        let m = std::fs::symlink_metadata(path)?;
        if m.file_type().is_symlink() {
            return Ok(json!({"name":path.file_name(),"type":"symlink"}));
        }
        if m.is_dir() {
            let mut paths = std::fs::read_dir(path)?
                .map(|e| e.map(|e| e.path()))
                .collect::<std::io::Result<Vec<_>>>()?;
            paths.sort();
            let children = paths
                .iter()
                .map(|p| walk(p, budget, depth + 1))
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(json!({"name":path.file_name(),"type":"directory","children":children}))
        } else {
            Ok(json!({"name":path.file_name(),"type":"file","size":m.len()}))
        }
    }
    walk(root, &mut 100_000, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn component_accepts_plain_names_only() {
        assert!(component("world").is_ok());
        assert!(component("a.b-c_d").is_ok());
        for bad in ["", ".", "..", "a/b", "a\\b", "a\0b", "/abs", "C:\\x"] {
            assert!(component(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn sanitize_filename_keeps_only_a_safe_basename() {
        assert_eq!(sanitize_filename("mods/evil.zip").unwrap(), "evil.zip");
        assert_eq!(sanitize_filename("..\\evil.pak").unwrap(), "evil.pak");
        assert_eq!(sanitize_filename("a/b/c.lua").unwrap(), "c.lua");
        assert_eq!(sanitize_filename("mod.zip").unwrap(), "mod.zip");
        for bad in [
            "", "..", ".", "a/b/..", "a/b/.", "..\\..", "../..", "dir/", "\\", "a\0b",
        ] {
            assert!(sanitize_filename(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[tokio::test]
    async fn safe_path_rejects_traversal_and_absolute() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        tokio::fs::create_dir_all(&root).await.unwrap();
        assert!(safe_path(&root, Path::new("/etc/passwd")).await.is_err());
        assert!(safe_path(&root, Path::new("..")).await.is_err());
        assert!(
            safe_path(&root, Path::new("world/../../etc"))
                .await
                .is_err()
        );
        assert!(safe_path(&root, Path::new("./x")).await.is_err());
        assert!(safe_path(&root, Path::new("a/./b")).await.is_ok());
        assert!(safe_path(&root, Path::new("a..b")).await.is_ok());
        let resolved = safe_path(&root, Path::new("SaveGames/0/abc/Level.sav"))
            .await
            .unwrap();
        assert!(resolved.starts_with(&root));
        assert_eq!(safe_path(&root, Path::new("")).await.unwrap(), root);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn safe_path_rejects_symlinks_at_every_level() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        tokio::fs::create_dir_all(root.join("mods/real"))
            .await
            .unwrap();
        let outside = dir.path().join("outside");
        tokio::fs::create_dir_all(&outside).await.unwrap();
        std::os::unix::fs::symlink(&outside, root.join("mods/link")).unwrap();
        assert!(
            safe_path(&root, Path::new("mods/link/file"))
                .await
                .is_err()
        );
        std::os::unix::fs::symlink(&outside, root.join("mods/real/jump")).unwrap();
        assert!(
            safe_path(&root, Path::new("mods/real/jump"))
                .await
                .is_err()
        );
        assert!(safe_path(&root, Path::new("mods/real")).await.is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shared_writes_are_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PalWorldSettings.ini");
        atomic_write_shared(&path, b"x").await.unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
        atomic_write(&path, b"x").await.unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
