//! One parser for panel forms, pasted RCON lines and automation. The only
//! operation that contacts the game is the separate execution handler.
mod game;
#[cfg(test)]
mod tests;

use omnipal_core::error::{ApiError, Result};
use omnipal_server::palworld::rest::rcon_line;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::LazyLock};

type Args = Map<String, Value>;
pub(super) use game::search;

#[derive(Deserialize)]
struct Catalog {
    choices: HashMap<String, Vec<String>>,
    commands: Vec<Command>,
}

#[derive(Deserialize)]
struct Command {
    name: String,
    rcon: bool,
    syntax: String,
    // A trailing ? marks an optional field. Most commands have one form.
    forms: Vec<Vec<String>>,
    #[serde(default)]
    destructive: bool,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("commands.json"))
        .expect("valid PalDefender command definitions")
});

pub(super) fn catalog() -> Value {
    let mut catalog: Value =
        serde_json::from_str(include_str!("commands.json")).expect("valid command definitions");
    catalog["player_xp"] = json!(game::thresholds());
    catalog
}

/// A valid RCON packet can still contain a refusal from the game. Preserve
/// the original output for operators and provide a separate diagnostic.
pub(super) fn reply(plan: &Value, output: &str) -> Value {
    let parsed = serde_json::from_str::<Value>(output).ok();
    let message = parsed
        .as_ref()
        .and_then(|v| {
            v.as_str()
                .or_else(|| v["Error"].as_str())
                .or_else(|| v["error"].as_str())
        })
        .unwrap_or(output)
        .trim()
        .to_ascii_lowercase();
    let detail = message
        .strip_prefix("error:")
        .unwrap_or(&message)
        .trim_start();
    let unknown = detail.starts_with("unknown command") || detail.starts_with("command not found");
    let refused = unknown
        || parsed.as_ref().is_some_and(|v| {
            v["success"] == false
                || v["ok"] == false
                || !v["Error"].is_null()
                || v["Success"] == false
        })
        || ["error:", "invalid command", "invalid argument"]
            .iter()
            .any(|p| message.starts_with(p));
    let mut result = json!({
        "command": plan["command"], "rcon_command": plan["rcon_command"],
        "output": output, "data": parsed, "success": !refused, "ok": !refused,
        "result": if refused { "rejected" } else if output.is_empty() { "empty" } else { "reply" },
    });
    if unknown {
        let tip = if plan["name"] == "getrconcmds" {
            "Check the server startup log to confirm PalDefender loaded and verify its RCONbase64 setting matches the panel."
        } else {
            "Run getrconcmds to check which commands this server supports. If that also fails, check that PalDefender loaded and verify RCONbase64."
        };
        result["error"] =
            json!({"code":"unknown_command","message":format!("Unknown command. {tip}")});
    }
    result
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn check_line(line: &str) -> Result<()> {
    if line.trim().is_empty() || line.len() > 1000 || line.chars().any(char::is_control) {
        return Err(ApiError::bad(
            "Use one nonempty line of at most 1000 UTF-8 bytes",
        ));
    }
    Ok(())
}

fn scalar(key: &str, value: &Value) -> Result<String> {
    let s = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => {
            return Err(ApiError::bad(format!(
                "Expected text or a number for {key}"
            )));
        }
    };
    check_line(&s)?;
    Ok(s.trim().to_owned())
}

fn positive(key: &str, text: &str) -> Result<u32> {
    text.parse::<i32>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n as u32)
        .ok_or_else(|| {
            ApiError::bad(format!(
                "{key} must be a positive whole number up to 2147483647"
            ))
        })
}

fn field(key: &str, value: &Value, notes: &mut Vec<String>) -> Result<String> {
    if key == "items" {
        let items = value
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 500)
            .ok_or_else(|| {
                ApiError::bad("Supply an array of items, each with item and optional amount")
            })?;
        let mut out = Vec::new();
        for item in items {
            if !item.is_object()
                || item
                    .as_object()
                    .unwrap()
                    .keys()
                    .any(|k| k != "item" && k != "amount")
            {
                return Err(ApiError::bad("Each entry takes item and optional amount"));
            }
            let id = field("item", &item["item"], notes)?;
            out.push(if let Some(amount) = item.get("amount") {
                format!("{id}:{}", field("amount", amount, notes)?)
            } else {
                id
            });
        }
        return Ok(out.join(" "));
    }
    let s = scalar(key, value)?;
    if let Some(choices) = CATALOG.choices.get(key) {
        return choices
            .iter()
            .find(|v| v.eq_ignore_ascii_case(&s))
            .cloned()
            .ok_or_else(|| {
                ApiError::bad(format!("Choose a valid {key} from {}", choices.join(", ")))
            });
    }
    match key {
        "item" | "pal" | "npc" | "tech" | "egg" | "location" => game::resolve(key, &s, notes),
        "level" | "amount" => Ok(positive(key, &s)?.to_string()),
        "current_xp" => s
            .parse::<u32>()
            .map(|n| n.to_string())
            .map_err(|_| ApiError::bad("Enter the player’s current total XP (0 or more)")),
        "count" => s
            .parse::<i32>()
            .map(|n| n.to_string())
            .map_err(|_| ApiError::bad("Count must be a signed whole number")),
        "x" | "y" | "z" if !s.parse::<f32>().is_ok_and(f32::is_finite) => {
            Err(ApiError::bad(format!("{key} must be a finite coordinate")))
        }
        "player" | "target" => {
            // Numeric platform IDs, prefixed IDs and UUIDs. A nickname or an
            // X coordinate alone must not silently become a teleport target.
            if !value.is_string()
                || s.len() > 64
                || !identifier(&s)
                || !(s
                    .split_once('_')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
                    || uuid::Uuid::try_parse(&s).is_ok_and(|u| !u.is_nil())
                    || (s.len() >= 15 && s.chars().all(|c| c.is_ascii_digit())))
            {
                return Err(ApiError::bad(format!(
                    "Choose a {key} or enter their platform ID as text"
                )));
            }
            Ok(s)
        }
        "ip" => s
            .parse::<std::net::IpAddr>()
            .map(|v| v.to_string())
            .map_err(|_| ApiError::bad("Invalid IP address")),
        "message" | "nickname" | "reason" | "filter" => Ok(s),
        "filters" => {
            for part in s.split_whitespace() {
                if !matches!(part, "empty" | "inactive" | "unused" | "all")
                    && !part
                        .strip_prefix("days=")
                        .or_else(|| part.strip_prefix("builds<="))
                        .is_some_and(|n| n.parse::<u32>().is_ok())
                {
                    return Err(ApiError::bad(
                        "Use empty, inactive, unused, all, days=N or builds<=N. Interactive actions require chat.",
                    ));
                }
            }
            Ok(s)
        }
        "containers"
            if s.split_whitespace().all(|c| {
                matches!(
                    c,
                    "items" | "keyitems" | "armor" | "weapons" | "food" | "dropslot" | "all"
                )
            }) =>
        {
            Ok(s)
        }
        "containers" => Err(ApiError::bad(
            "Use items, keyitems, armor, weapons, food, dropslot or all",
        )),
        "template" | "summon" if !identifier(&s) || s.contains("..") => {
            Err(ApiError::bad("Enter a single filename"))
        }
        _ if s.contains(char::is_whitespace) => {
            Err(ApiError::bad(format!("{key} must be one value")))
        }
        _ => Ok(s),
    }
}

// A quoted display name may be followed by a quantity, level or coordinates.
// Keep free-form message tails verbatim, including their quotes.
fn name_and_rest(text: &str) -> Result<(&str, &str)> {
    if let Some(quoted) = text.strip_prefix('"') {
        let (name, rest) = quoted
            .split_once('"')
            .ok_or_else(|| ApiError::bad("Close the quoted name"))?;
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return Err(ApiError::bad("Leave a space after the quoted name"));
        }
        return Ok((name, rest.trim_start()));
    }
    let (first, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    Ok((first, rest.trim_start()))
}

// A bundle is a list of ID[:amount] entries. Only group words when explicitly
// quoted, since "Mushroom Cake" and the two IDs Mushroom Cake are both valid.
fn bundle(mut tail: &str) -> Result<Value> {
    let mut items = Vec::new();
    while !tail.is_empty() {
        let (id, suffix) = if let Some(quoted) = tail.strip_prefix('"') {
            quoted
                .split_once('"')
                .ok_or_else(|| ApiError::bad("Close the quoted item name"))?
        } else {
            tail.split_at(
                tail.find(|c: char| c == ':' || c.is_whitespace())
                    .unwrap_or(tail.len()),
            )
        };
        if let Some(rest) = suffix.strip_prefix(':') {
            let (amount, next) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            items.push(json!({"item": id, "amount": amount}));
            tail = next.trim_start();
        } else if suffix.is_empty() || suffix.starts_with(char::is_whitespace) {
            items.push(json!({"item": id}));
            tail = suffix.trim_start();
        } else {
            return Err(ApiError::bad(
                "Use :amount or a space after the quoted item name",
            ));
        }
    }
    Ok(Value::Array(items))
}

fn parse_line(spec: &Command, tail: &str) -> Result<Args> {
    let mut tail = tail.trim();
    let mut form = &spec.forms[0];
    if spec.name == "tp" {
        if let Some((_, target)) = tail.split_once(char::is_whitespace) {
            let target = target.trim_start();
            if game::listed("location", target) || target.starts_with('"') {
                form = &spec.forms[2];
            } else if target.contains(char::is_whitespace) {
                form = &spec.forms[1];
            }
        }
    } else if spec.name == "setting" && tail.split_whitespace().next() == Some("list") {
        form = &spec.forms[1];
        tail = tail[4..].trim_start();
    }
    let mut args = Args::new();
    for (index, key) in form.iter().enumerate() {
        if tail.is_empty() {
            break;
        }
        let key = key.trim_end_matches('?');
        if key == "items" {
            args.insert(key.into(), bundle(tail)?);
            tail = "";
        } else if matches!(key, "item" | "tech" | "egg" | "pal" | "npc" | "location") {
            // Prefer an exact full label, including numbered schematics. Only
            // split off a final amount or level if the prefix is a real label.
            let next = form.get(index + 1).map(String::as_str);
            let (name, rest) = if tail.starts_with('"') {
                name_and_rest(tail)?
            } else if game::listed(key, tail) {
                (tail, "")
            } else if matches!(next, Some("amount?" | "level?"))
                && let Some((label, count)) = tail.rsplit_once(char::is_whitespace)
                && game::listed(key, label.trim_end())
            {
                (label.trim_end(), count)
            } else {
                name_and_rest(tail)?
            };
            args.insert(key.into(), json!(name));
            tail = rest;
        } else if matches!(
            key,
            "filter" | "filters" | "message" | "reason" | "nickname" | "containers"
        ) {
            args.insert(key.into(), json!(tail));
            tail = "";
        } else {
            let (first, rest) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
            args.insert(key.into(), json!(first));
            tail = rest.trim_start();
        }
    }
    if !tail.is_empty() {
        return Err(ApiError::bad(format!(
            "Unexpected arguments. Use {}",
            spec.syntax
        )));
    }
    Ok(args)
}

pub(super) fn preview(body: &Value) -> Result<Value> {
    let Some(object) = body.as_object() else {
        return Err(ApiError::bad("Expected a command object"));
    };
    if body.get("confirm").is_some_and(|v| !v.is_boolean()) {
        return Err(ApiError::bad("confirm must be a boolean"));
    }
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "name" | "args" | "command" | "confirm"))
        || (object.contains_key("command")
            && (object.contains_key("name") || object.contains_key("args")))
    {
        return Err(ApiError::bad("Supply either command, or name and args"));
    }
    let raw = body
        .get("command")
        .map(|c| {
            c.as_str()
                .ok_or_else(|| ApiError::bad("Expected command text"))
        })
        .transpose()?;
    let (verb, tail) = if let Some(line) = raw {
        check_line(line)?;
        line.trim()
            .split_once(char::is_whitespace)
            .unwrap_or((line.trim(), ""))
    } else {
        (
            body["name"]
                .as_str()
                .ok_or_else(|| ApiError::bad("Supply a command name"))?,
            "",
        )
    };
    let name = verb.strip_prefix('/').unwrap_or(verb).to_ascii_lowercase();
    if !identifier(&name) {
        return Err(ApiError::bad("Invalid command name"));
    }
    let name = if name == "findunusedbases" {
        "findbases"
    } else {
        &name
    };
    let Some(spec) = CATALOG.commands.iter().find(|c| c.name == name) else {
        if let Some(line) = raw {
            return Ok(
                json!({"name":name,"command":line.trim(),"rcon_command":rcon_line(line.trim()),
                "known":false,"destructive":false,
                "notes":["Custom command. Check the syntax and effects on this build before sending."]}),
            );
        }
        return Err(ApiError::bad(
            "Unknown command name. See GET /paldefender/commands",
        ));
    };
    if !spec.rcon {
        return Err(ApiError::bad("This command requires in-game chat"));
    }
    let args = if raw.is_some() {
        parse_line(spec, tail)?
    } else if let Some(a) = body.get("args") {
        a.as_object()
            .cloned()
            .ok_or_else(|| ApiError::bad("args must be an object"))?
    } else {
        Args::new()
    };
    let (variant, form) = spec
        .forms
        .iter()
        .enumerate()
        .find(|(_, form)| {
            args.keys()
                .all(|k| form.iter().any(|field| field.trim_end_matches('?') == k))
                && form
                    .iter()
                    .all(|k| k.ends_with('?') || args.contains_key(k))
        })
        .ok_or_else(|| {
            ApiError::bad(format!(
                "Check the required fields for /{name}. Expected {}",
                spec.forms
                    .iter()
                    .map(|f| f.join(", "))
                    .collect::<Vec<_>>()
                    .join(" or ")
            ))
        })?;

    let mut parts = vec![format!("/{name}")];
    let mut notes = Vec::new();
    if name == "setting" {
        if variant == 1 {
            parts.push("list".into());
        } else if args["operation"]
            .as_str()
            .is_some_and(|op| op.eq_ignore_ascii_case("get"))
            == args.contains_key("value")
        {
            return Err(ApiError::bad("Supply a value for set/add/sub only"));
        }
    }
    if name == "spawnnpc" && args.contains_key("level") && !args.contains_key("z") {
        return Err(ApiError::bad("Include Z before the NPC level"));
    }
    for key in form {
        let key = key.trim_end_matches('?');
        if let Some(value) = args.get(key) {
            let normalized = field(key, value, &mut notes)?;
            if key == "level" && name != "level" && normalized.parse::<u8>().is_err() {
                return Err(ApiError::bad("Pal and NPC levels must be in 1–255"));
            }
            parts.push(normalized);
        }
    }
    if name == "level" {
        let goal = game::xp(
            parts[2]
                .parse()
                .map_err(|_| ApiError::bad("Invalid target level"))?,
        )?;
        let current = parts[3]
            .parse::<u32>()
            .map_err(|_| ApiError::bad("Invalid total XP"))?;
        if goal <= current {
            return Err(ApiError::bad("Target level must be above current XP"));
        }
        notes.push(format!(
            "Level {} starts at {goal} total XP. Check current XP, rate and server cap.",
            parts[2]
        ));
        parts = vec![
            "/give_exp".into(),
            parts[1].clone(),
            (goal - current).to_string(),
        ];
    }
    let command = parts.join(" ");
    check_line(&command)?;
    Ok(
        json!({"name":name,"args":args,"variant":variant,"known":true,
        "command":command,"rcon_command":rcon_line(&command),"destructive":spec.destructive,"notes":notes}),
    )
}
