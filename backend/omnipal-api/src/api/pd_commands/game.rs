//! Offline ID lookup. Rebuild game.json with scripts/import_palstudio.py.
use omnipal_core::error::{ApiError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize, Serialize)]
struct Entry {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<i32>,
}

#[derive(Deserialize)]
struct Game {
    xp: Vec<u32>,
    #[serde(flatten)]
    index: HashMap<String, Vec<Entry>>,
}

static DATA: LazyLock<Game> = LazyLock::new(|| {
    serde_json::from_str(include_str!("game.json")).expect("valid PalStudio index")
});

pub(super) fn thresholds() -> &'static [u32] {
    &DATA.xp
}

pub(super) fn listed(kind: &str, text: &str) -> bool {
    DATA.index[kind]
        .iter()
        .any(|entry| entry.id.eq_ignore_ascii_case(text) || entry.name.eq_ignore_ascii_case(text))
}

pub(super) fn xp(level: usize) -> Result<u32> {
    level
        .checked_sub(1)
        .and_then(|i| DATA.xp.get(i))
        .copied()
        .ok_or_else(|| ApiError::bad(format!("XP data covers levels 1–{}", DATA.xp.len())))
}

pub(crate) fn search(q: &HashMap<String, String>) -> Result<Value> {
    let kind = q.get("kind").map(String::as_str).unwrap_or("item");
    let entries = DATA
        .index
        .get(kind)
        .ok_or_else(|| ApiError::bad("Choose kind=item, pal, npc, egg, tech or location"))?;
    let term = q.get("q").map_or("", |s| s.trim()).to_lowercase();
    let limit = q
        .get("limit")
        .map_or(Ok(20), |s| s.parse::<usize>())
        .map_err(|_| ApiError::bad("Invalid limit"))?;
    if !(1..=100).contains(&limit) || term.len() > 150 {
        return Err(ApiError::bad(
            "Use a limit of 1–100 and a query up to 150 bytes",
        ));
    }
    let mut matches = Vec::new();
    for entry in entries {
        let name = entry.name.to_lowercase();
        let id = entry.id.to_ascii_lowercase();
        let rank = if term == id || term == name {
            0
        } else if name.starts_with(&term) || id.starts_with(&term) {
            1
        } else if term
            .split_whitespace()
            .all(|part| name.contains(part) || id.contains(part))
        {
            2
        } else {
            continue;
        };
        matches.push((rank, entry));
    }
    matches.sort_by_key(|(rank, entry)| (*rank, &entry.name, &entry.id));
    let total = matches.len();
    let results: Vec<_> = matches
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry)
        .collect();
    Ok(json!({"kind":kind, "total":total, "results":results}))
}

pub(super) fn resolve(kind: &str, text: &str, notes: &mut Vec<String>) -> Result<String> {
    let entries = &DATA.index[kind];
    let by_id = entries.iter().find(|e| e.id.eq_ignore_ascii_case(text));
    let mut by_name = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(text));
    let found = if by_id.is_some() {
        by_id
    } else {
        let first = by_name.next();
        if by_name.next().is_some() {
            return Err(ApiError::bad(format!(
                "Several {kind} IDs match “{text}”. Choose a specific ID."
            )));
        }
        first
    };
    if let Some(e) = found {
        if let (Some(x), Some(y)) = (e.x, e.y) {
            notes.push(format!(
                "{} · approximate map coordinates, automatic ground height",
                e.name
            ));
            return Ok(format!("{x} {y}"));
        }
        notes.push(format!("{} ({})", e.name, e.id));
        return Ok(e.id.clone());
    }
    if matches!(kind, "location" | "egg") || !super::identifier(text) {
        return Err(ApiError::bad(format!(
            "Choose a valid {kind} ID or an exact name"
        )));
    }
    // New builds and server mods can have IDs that postdate the index.
    notes.push(format!(
        "Unlisted {kind} ID “{text}”. Verify it on this server."
    ));
    Ok(text.to_owned())
}
