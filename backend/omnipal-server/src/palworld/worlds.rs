//! The panel's own view of an instance's worlds: friendly names, one
//! `PalWorldSettings.ini` per world, and switching which one the server
//! loads.
//!
//! The game knows a world only by its folder name under `SaveGames/0/` and
//! loads the one `GameUserSettings.ini` names (`DedicatedServerName=`). It
//! has a single `PalWorldSettings.ini` for all of them. So the panel keeps,
//! next to the game tree:
//!
//! * `worlds.yaml` — world id → friendly name;
//! * `worlds/<id>/PalWorldSettings.ini` — the settings a world had when the
//!   server last switched away from it.
//!
//! A new world is an id without a folder: the game creates the folder on the
//! next start. Whether it keeps the id it was given or mints its own is not
//! documented, so nothing here relies on either: [`reconcile`] looks at what
//! the game did and moves the name to the id it ended up with.

use anyhow::{Context as _, bail, ensure};
use omnipal_core::paths::InstancePaths;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use super::{
    saves::{self, SaveWorld},
    world,
};

/// Section the game keeps `DedicatedServerName` in.
const LOCAL_SETTINGS: &str = "[/Script/Pal.PalGameLocalSettings]";
const NAME_MAX: usize = 60;

/// Serializes every read-modify-write of a ledger. Listing a page reconciles
/// too, and must not interleave with a switch.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct Entry {
    name: String,
    /// Made by the panel and not played yet: a small or missing `Level.sav`
    /// is what one expects, not a lost save.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fresh: bool,
}

/// A new world the game has not created yet.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Awaiting {
    id: String,
    /// Worlds that existed when it was requested: an active world outside
    /// this list is the one the game created for us.
    existing: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Ledger {
    worlds: BTreeMap<String, Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    awaiting: Option<Awaiting>,
}

/// What to load next.
#[derive(Clone, Debug)]
pub enum Target {
    Existing(String),
    New { id: String, name: String },
}

/// The world list as the Saves page shows it.
#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub worlds: Vec<SaveWorld>,
    pub active: Option<String>,
}

fn ledger_path(paths: &InstancePaths) -> PathBuf {
    paths.root.join("worlds.yaml")
}

/// Where a world's settings wait while another world is loaded.
fn stored_settings(paths: &InstancePaths, id: &str) -> PathBuf {
    paths
        .root
        .join("worlds")
        .join(id)
        .join("PalWorldSettings.ini")
}

fn read_optional(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

/// Replace a file in one step, so a crash never leaves half of it.
fn write_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().context("no parent")?;
    std::fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    std::fs::write(&temp, bytes)
        .and_then(|()| std::fs::rename(&temp, path))
        .with_context(|| format!("write {}", path.display()))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

fn load(paths: &InstancePaths) -> anyhow::Result<Ledger> {
    match read_optional(&ledger_path(paths))? {
        Some(bytes) => serde_yaml::from_slice(&bytes).context("worlds.yaml is not valid"),
        None => Ok(Ledger::default()),
    }
}

fn save(paths: &InstancePaths, ledger: &Ledger) -> anyhow::Result<()> {
    write_file(
        &ledger_path(paths),
        serde_yaml::to_string(ledger)?.as_bytes(),
    )
}

/// A folder name, and nothing that could leave `SaveGames/0/`.
pub fn safe_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', '\0'])
}

fn world_dir(paths: &InstancePaths, id: &str) -> PathBuf {
    paths.save_games_dir().join("0").join(id)
}

fn exists(paths: &InstancePaths, id: &str) -> bool {
    safe_id(id) && world_dir(paths, id).is_dir()
}

/// Folder names of the worlds the server can load.
fn world_ids(paths: &InstancePaths) -> Vec<String> {
    std::fs::read_dir(paths.save_games_dir().join("0"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|id| safe_id(id))
        .collect()
}

/// A new world id in the game's own shape: 32 upper-case hex digits.
pub fn mint_id() -> String {
    uuid::Uuid::new_v4().simple().to_string().to_uppercase()
}

/// Trimmed and checked, or why not.
pub fn clean_name(name: &str) -> anyhow::Result<String> {
    let name = name.trim();
    ensure!(!name.is_empty(), "Give the world a name");
    ensure!(
        name.chars().count() <= NAME_MAX,
        "A world name can have at most {NAME_MAX} characters"
    );
    ensure!(
        !name.chars().any(char::is_control),
        "A world name must be a single line of text"
    );
    Ok(name.to_owned())
}

fn ensure_unused(ledger: &Ledger, name: &str, but: Option<&str>) -> anyhow::Result<()> {
    let taken = ledger
        .worlds
        .iter()
        .any(|(id, e)| Some(id.as_str()) != but && e.name.to_lowercase() == name.to_lowercase());
    ensure!(!taken, "Another world is already called '{name}'");
    Ok(())
}

/// Catch up with what the game did since the last look. True when the
/// ledger changed.
fn reconcile(paths: &InstancePaths, ledger: &mut Ledger) -> bool {
    let before = ledger.clone();
    if let Some(wait) = ledger.awaiting.clone()
        && let Some(active) = saves::active_world(&paths.server)
    {
        if exists(paths, &wait.id) {
            // It kept the id it was given.
            ledger.awaiting = None;
        } else if active != wait.id && wait.existing.contains(&active) {
            // Something pointed the server back at an older world (a restored
            // backup, an edited file): the new one was never made.
            ledger.worlds.remove(&wait.id);
            ledger.awaiting = None;
        } else if active != wait.id && exists(paths, &active) {
            // It minted its own id: the name belongs to that world.
            if let Some(entry) = ledger.worlds.remove(&wait.id) {
                ledger.worlds.entry(active).or_insert(entry);
            }
            ledger.awaiting = None;
        }
    }
    for (id, entry) in ledger.worlds.iter_mut().filter(|(_, e)| e.fresh) {
        let played = std::fs::metadata(world_dir(paths, id).join("Level.sav"))
            .is_ok_and(|m| m.len() >= world::BLANK_SAVE_BYTES);
        if played {
            entry.fresh = false;
        }
    }
    *ledger != before
}

/// Load the ledger and bring it up to date.
fn current(paths: &InstancePaths) -> anyhow::Result<Ledger> {
    let mut ledger = load(paths)?;
    if reconcile(paths, &mut ledger) {
        save(paths, &ledger)?;
    }
    Ok(ledger)
}

/// Every world with its friendly name, including a new one that waits for
/// the next start.
pub fn view(paths: &InstancePaths) -> anyhow::Result<View> {
    let ledger = {
        let _guard = lock();
        current(paths)?
    };
    let mut worlds = saves::list_worlds(&paths.save_games_dir());
    for w in worlds.iter_mut().filter(|w| w.group == "0") {
        w.label = ledger.worlds.get(&w.id).map(|e| e.name.clone());
    }
    if let Some(wait) = &ledger.awaiting
        && !worlds.iter().any(|w| w.id == wait.id)
    {
        worlds.insert(
            0,
            SaveWorld {
                id: wait.id.clone(),
                group: "0".into(),
                label: ledger.worlds.get(&wait.id).map(|e| e.name.clone()),
                waiting: true,
                ..Default::default()
            },
        );
    }
    Ok(View {
        worlds,
        active: saves::active_world(&paths.server),
    })
}

/// The friendly name of a world, when it has one.
pub fn label(paths: &InstancePaths, id: &str) -> Option<String> {
    let _guard = lock();
    let ledger = current(paths).ok()?;
    ledger.worlds.get(id).map(|e| e.name.clone())
}

/// Name a world; an empty name takes the old one away.
pub fn rename(paths: &InstancePaths, id: &str, name: &str) -> anyhow::Result<()> {
    let _guard = lock();
    let mut ledger = current(paths)?;
    let waiting = ledger.awaiting.as_ref().is_some_and(|w| w.id == id);
    ensure!(
        waiting || exists(paths, id),
        "There is no world with this id"
    );
    if name.trim().is_empty() && !waiting {
        ledger.worlds.remove(id);
    } else {
        let name = clean_name(name)?;
        ensure_unused(&ledger, &name, Some(id))?;
        ledger.worlds.entry(id.to_owned()).or_default().name = name;
    }
    save(paths, &ledger)
}

/// Whether a switch to `target` makes sense at all. Checked before the
/// server is stopped for it, and again once it is down.
pub fn check_target(paths: &InstancePaths, target: &Target) -> anyhow::Result<()> {
    let _guard = lock();
    ensure_target(paths, &current(paths)?, target)
}

fn ensure_target(paths: &InstancePaths, ledger: &Ledger, target: &Target) -> anyhow::Result<()> {
    match target {
        Target::Existing(id) => {
            if saves::active_world(&paths.server).as_deref() == Some(id) {
                bail!("The server already loads this world");
            }
            ensure!(exists(paths, id), "There is no world with this id");
        }
        Target::New { id, name } => {
            ensure!(
                safe_id(id) && !exists(paths, id),
                "This world id is already in use"
            );
            ensure_unused(ledger, &clean_name(name)?, None)?;
        }
    }
    Ok(())
}

/// Make the server load `target` at its next start. The server must be
/// down: the game writes both files while it runs.
///
/// The active world's settings are put away under its id and the target's
/// are brought back. A world without stored settings (new, or imported)
/// starts with a copy of the current ones. Returns the target's display
/// name. Nothing is changed when any step fails.
pub fn switch(paths: &InstancePaths, target: &Target) -> anyhow::Result<String> {
    let _guard = lock();
    let mut ledger = current(paths)?;
    ensure_target(paths, &ledger, target)?;

    let settings_path = paths.palworld_settings_path();
    let local_path = paths.config_dir().join("GameUserSettings.ini");
    let old_ledger = ledger.clone();
    let old_settings = read_optional(&settings_path)?;
    let local = match read_optional(&local_path)? {
        Some(bytes) => String::from_utf8(bytes)
            .ok()
            .context("GameUserSettings.ini is not a plain text file")?,
        None => String::new(),
    };

    // A world that never started has nothing to come back to.
    if let Some(wait) = ledger.awaiting.take() {
        ledger.worlds.remove(&wait.id);
    }
    if let Some(active) = saves::active_world(&paths.server)
        && exists(paths, &active)
        && let Some(text) = &old_settings
    {
        write_file(&stored_settings(paths, &active), text)?;
    }
    let (id, name, new_settings) = match target {
        Target::Existing(id) => (
            id.clone(),
            ledger
                .worlds
                .get(id)
                .map_or_else(|| id.clone(), |e| e.name.clone()),
            read_optional(&stored_settings(paths, id))?,
        ),
        Target::New { id, name } => {
            let name = clean_name(name)?;
            ledger.worlds.insert(
                id.clone(),
                Entry {
                    name: name.clone(),
                    fresh: true,
                },
            );
            ledger.awaiting = Some(Awaiting {
                id: id.clone(),
                existing: world_ids(paths),
            });
            (id.clone(), name, None)
        }
    };

    let apply = || {
        save(paths, &ledger)?;
        if let Some(text) = &new_settings {
            write_file(&settings_path, text)?;
        }
        // Last: this line is what makes the switch happen.
        write_file(&local_path, with_server_name(&local, &id).as_bytes())
    };
    if let Err(e) = apply() {
        let _ = save(paths, &old_ledger);
        if let (Some(_), Some(text)) = (&new_settings, &old_settings) {
            let _ = write_file(&settings_path, text);
        }
        return Err(e);
    }
    Ok(name)
}

/// `GameUserSettings.ini` with `DedicatedServerName` set to `id`; every
/// other line stays as it is.
fn with_server_name(text: &str, id: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let line = format!("DedicatedServerName={id}");
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    for l in text.lines() {
        let is_key = l
            .split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("DedicatedServerName"));
        if !is_key {
            out.push(l.to_owned());
        } else if !done {
            out.push(line.clone());
            done = true;
        }
    }
    if !done {
        let header = out.iter().position(|l| {
            l.trim_start_matches('\u{feff}')
                .trim()
                .eq_ignore_ascii_case(LOCAL_SETTINGS)
        });
        match header {
            Some(i) => out.insert(i + 1, line),
            None => {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push(LOCAL_SETTINGS.to_owned());
                out.push(line);
            }
        }
    }
    let mut text = out.join(newline);
    text.push_str(newline);
    text
}

/// What the console should say about the configured world, if anything: the
/// blank-world warning, except for a world the panel was asked to create.
pub async fn console_line(paths: &InstancePaths) -> Option<String> {
    let owned = paths.clone();
    let new_world = tokio::task::spawn_blocking(move || {
        let _guard = lock();
        let ledger = current(&owned).ok()?;
        let active = saves::active_world(&owned.server)?;
        let entry = ledger.worlds.get(&active).filter(|e| e.fresh)?;
        Some((entry.name.clone(), ledger.awaiting.is_some()))
    })
    .await
    .ok()
    .flatten();
    match new_world {
        Some((name, true)) => Some(format!(
            "[LOCAL] New world '{name}': the game creates it on this start."
        )),
        Some((_, false)) => None,
        None => world::warning_line(&world::check(&paths.server).await),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const B: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
    const C: &str = "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";

    fn play(paths: &InstancePaths, id: &str) {
        std::fs::create_dir_all(world_dir(paths, id)).unwrap();
        std::fs::write(world_dir(paths, id).join("Level.sav"), vec![0u8; 20_000]).unwrap();
    }
    fn local(paths: &InstancePaths) -> PathBuf {
        paths.config_dir().join("GameUserSettings.ini")
    }
    fn settings(paths: &InstancePaths) -> String {
        std::fs::read_to_string(paths.palworld_settings_path()).unwrap()
    }
    /// World A is active with settings "a"; B was uploaded.
    fn setup() -> (tempfile::TempDir, InstancePaths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = InstancePaths::new(dir.path(), "t");
        play(&paths, A);
        play(&paths, B);
        write_file(
            &local(&paths),
            format!("{LOCAL_SETTINGS}\r\nAudio=1\r\nDedicatedServerName={A}\r\nX=2\r\n").as_bytes(),
        )
        .unwrap();
        write_file(&paths.palworld_settings_path(), b"a").unwrap();
        (dir, paths)
    }
    fn existing(id: &str) -> Target {
        Target::Existing(id.into())
    }
    fn new(id: &str, name: &str) -> Target {
        Target::New {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn each_world_keeps_its_own_settings() {
        let (_dir, paths) = setup();
        switch(&paths, &existing(B)).unwrap();
        assert_eq!(saves::active_world(&paths.server).as_deref(), Some(B));
        assert_eq!(
            settings(&paths),
            "a",
            "a first visit copies the current ones"
        );
        std::fs::write(paths.palworld_settings_path(), "b").unwrap();
        switch(&paths, &existing(A)).unwrap();
        assert_eq!(settings(&paths), "a");
        switch(&paths, &existing(B)).unwrap();
        assert_eq!(settings(&paths), "b");
        assert_eq!(
            std::fs::read_to_string(local(&paths)).unwrap(),
            format!("{LOCAL_SETTINGS}\r\nAudio=1\r\nDedicatedServerName={B}\r\nX=2\r\n"),
            "only the one line changes"
        );
    }

    #[test]
    fn pointless_or_unsafe_targets_are_refused() {
        let (_dir, paths) = setup();
        for id in [A, C, "../../Config", ".", ""] {
            assert!(check_target(&paths, &existing(id)).is_err(), "{id}");
            assert!(switch(&paths, &existing(id)).is_err(), "{id}");
        }
        assert!(check_target(&paths, &new(B, "taken id")).is_err());
        assert!(check_target(&paths, &new(C, "  ")).is_err());
        rename(&paths, A, "Main").unwrap();
        assert!(check_target(&paths, &new(C, "main")).is_err(), "taken name");
        assert_eq!(saves::active_world(&paths.server).as_deref(), Some(A));
        assert_eq!(settings(&paths), "a");
    }

    #[test]
    fn a_new_world_keeps_its_name_when_the_game_uses_our_id() {
        let (_dir, paths) = setup();
        switch(&paths, &new(C, "Event")).unwrap();
        let v = view(&paths).unwrap();
        assert!(v.worlds[0].waiting);
        assert_eq!(v.worlds[0].label.as_deref(), Some("Event"));
        assert_eq!(v.worlds.len(), 3);
        play(&paths, C);
        let v = view(&paths).unwrap();
        assert_eq!(v.worlds.len(), 3);
        assert!(v.worlds.iter().all(|w| !w.waiting));
        assert_eq!(label(&paths, C).as_deref(), Some("Event"));
    }

    #[test]
    fn a_new_world_keeps_its_name_when_the_game_mints_its_own_id() {
        let (_dir, paths) = setup();
        switch(&paths, &new(C, "Event")).unwrap();
        let minted = "DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD";
        // The game rewrites the file first and creates the folder later.
        std::fs::write(local(&paths), with_server_name("", minted)).unwrap();
        assert!(view(&paths).unwrap().worlds[0].waiting);
        play(&paths, minted);
        let v = view(&paths).unwrap();
        assert!(v.worlds.iter().all(|w| !w.waiting && w.id != C));
        assert_eq!(label(&paths, minted).as_deref(), Some("Event"));
    }

    #[test]
    fn a_new_world_that_never_started_leaves_nothing_behind() {
        let (_dir, paths) = setup();
        switch(&paths, &new(C, "Event")).unwrap();
        switch(&paths, &existing(A)).unwrap();
        assert_eq!(view(&paths).unwrap().worlds.len(), 2);
        assert_eq!(load(&paths).unwrap(), Ledger::default());
        // The same when a restored backup points the server back.
        switch(&paths, &new(C, "Event")).unwrap();
        std::fs::write(local(&paths), with_server_name("", A)).unwrap();
        assert_eq!(view(&paths).unwrap().worlds.len(), 2);
        assert_eq!(load(&paths).unwrap(), Ledger::default());
    }

    #[test]
    fn names_can_be_set_and_taken_away() {
        let (_dir, paths) = setup();
        rename(&paths, B, "  Week 1 ").unwrap();
        assert_eq!(label(&paths, B).as_deref(), Some("Week 1"));
        assert!(rename(&paths, A, "week 1").is_err());
        assert!(rename(&paths, A, "two\nlines").is_err());
        assert!(rename(&paths, C, "nobody").is_err());
        rename(&paths, B, "").unwrap();
        assert_eq!(label(&paths, B), None);
    }

    #[test]
    fn a_failed_switch_changes_nothing() {
        let (_dir, paths) = setup();
        std::fs::write(local(&paths), [0xff, 0xfe, 0x00]).unwrap();
        assert!(switch(&paths, &existing(B)).is_err());
        assert_eq!(std::fs::read(local(&paths)).unwrap(), [0xff, 0xfe, 0x00]);
        assert_eq!(settings(&paths), "a");
    }

    #[test]
    fn the_server_name_line_is_added_where_it_belongs() {
        let want = format!("{LOCAL_SETTINGS}\nDedicatedServerName={A}\n");
        assert_eq!(with_server_name("", A), want);
        assert_eq!(with_server_name(&format!("{LOCAL_SETTINGS}\n"), A), want);
        assert_eq!(
            with_server_name("[Other]\nK=1\n", A),
            format!("[Other]\nK=1\n\n{want}")
        );
    }

    #[tokio::test]
    async fn the_blank_world_warning_spares_a_world_we_asked_for() {
        let (_dir, paths) = setup();
        assert_eq!(console_line(&paths).await, None);
        switch(&paths, &new(C, "Event")).unwrap();
        assert!(console_line(&paths).await.unwrap().contains("New world"));
        std::fs::create_dir_all(world_dir(&paths, C)).unwrap();
        std::fs::write(world_dir(&paths, C).join("Level.sav"), b"tiny").unwrap();
        assert_eq!(console_line(&paths).await, None);
        // Once it has been played, losing it is worth a warning again.
        play(&paths, C);
        assert_eq!(console_line(&paths).await, None);
        std::fs::remove_dir_all(world_dir(&paths, C)).unwrap();
        assert!(console_line(&paths).await.unwrap().contains("WARNING"));
    }
}
