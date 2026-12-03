//! GVAS (Unreal Engine save) parsing for Palworld `.sav` files, built on
//! [uesave-rs](https://github.com/oMaN-Rod/uesave-rs) — a Rust library to
//! read and write Unreal Engine save files, by the same author as the game
//! image this panel runs (psp-palworld-server).
//!
//! Palworld's `.sav` files are a 12-byte compression header (`PlZ` = zlib,
//! `PlM` = Oodle) followed by compressed GVAS. This module:
//!
//! 1. strips the header and zlib-decompresses `PlZ` payloads (`flate2`);
//!    `PlM` (Oodle, the 1.0 default for big worlds) cannot be decompressed
//!    without the Oodle SDK, so those are left unparsed and callers fall
//!    back to metadata-only facts (sizes, counts) — never invented values;
//! 2. walks the parsed property tree generically, collecting
//!    `(field name, value)` pairs, so schema drift in game updates only ever
//!    means "field missing", not a crash.
//!
//! Used for the world name in `LevelMeta.sav` and the character name/level
//! in `Players/<guid>.sav`. Parsing failures are always `None`, never an
//! error: save facts are display sugar, not operational data.

use std::io::{Cursor, Read as IoRead};

use uesave::{Properties, Property, Save, StructValue, ValueVec};

/// Compression magic of a Palworld `.sav` blob.
pub const MAGIC_ZLIB: &[u8; 3] = b"PlZ";
pub const MAGIC_OODLE: &[u8; 3] = b"PlM";
/// GVAS magic of an uncompressed blob.
pub const MAGIC_GVAS: &[u8; 4] = b"GVAS";
/// Palworld save header: 3-byte magic, 1-byte compression type, u64 size.
pub const SAVE_HEADER_LEN: usize = 12;
/// Decompressed blobs larger than this are skipped (a world blob can be
/// huge; the facts we extract live in small metas).
const MAX_PARSE_BYTES: usize = 96 * 1024 * 1024;
/// Walker caps so a hostile/oversized save cannot exhaust memory.
const MAX_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 24;

/// Strip the Palworld header and decompress. `None` for Oodle payloads and
/// any malformed framing.
pub fn decompress_sav(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() >= 4 && &bytes[0..4] == MAGIC_GVAS {
        return Some(bytes.to_vec());
    }
    if bytes.len() < SAVE_HEADER_LEN {
        return None;
    }
    let (magic, compressed): (&[u8], bool) = match &bytes[0..3] {
        m if m == MAGIC_ZLIB => (MAGIC_ZLIB, true),
        m if m == MAGIC_OODLE => (MAGIC_OODLE, false),
        _ => return None,
    };
    let _ = magic;
    // bytes[3] is the compression "version" byte (0x31/0x32), bytes[4..12]
    // the decompressed length — informational only.
    let _uncompressed_len = u64::from_le_bytes(bytes[4..12].try_into().ok()?);
    if !compressed {
        return None;
    }
    let mut decoder = flate2::read::ZlibDecoder::new(&bytes[SAVE_HEADER_LEN..]);
    let mut out = Vec::new();
    IoRead::read_to_end(&mut decoder, &mut out).ok()?;
    Some(out)
}

/// Generic (field, value) facts collected from one parsed save.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Facts {
    pub strings: Vec<(String, String)>,
    pub ints: Vec<(String, i64)>,
}

impl Facts {
    /// First string whose field name matches (case-insensitive).
    pub fn string(&self, field: &str) -> Option<&str> {
        let field = field.to_ascii_lowercase();
        self.strings
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == field)
            .map(|(_, v)| v.as_str())
    }
    /// First integer whose field name matches (case-insensitive).
    pub fn int(&self, field: &str) -> Option<i64> {
        let field = field.to_ascii_lowercase();
        self.ints
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == field)
            .map(|(_, v)| *v)
    }
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty() && self.ints.is_empty()
    }
}

/// Parse a decompressed GVAS blob into generic facts.
pub fn parse_facts(decompressed: &[u8]) -> Option<Facts> {
    if decompressed.len() > MAX_PARSE_BYTES {
        return None;
    }
    let mut cursor = Cursor::new(decompressed);
    // uesave logs parse failures to stderr only under its `tracing` feature;
    // stay quiet and degrade to None instead.
    let save = Save::read(&mut cursor).ok()?;
    let mut facts = Facts::default();
    collect_properties(&save.root.properties, 0, &mut facts);
    Some(facts)
}

/// Parse a `.sav` blob (with compression header) into generic facts.
pub fn facts_from_sav(bytes: &[u8]) -> Option<Facts> {
    let decompressed = decompress_sav(bytes)?;
    parse_facts(&decompressed)
}

/// The world name from `LevelMeta.sav` (`SaveData.WorldName`).
pub fn world_name(level_meta: &[u8]) -> Option<String> {
    let facts = facts_from_sav(level_meta)?;
    facts
        .string("WorldName")
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
}

/// Character facts from `Players/<guid>.sav`. The save calls the field
/// `NickName` (newer builds also carry `LastOnlineDateTime`); the level is
/// `Level`. Both are looked up generically so a rename in a game update
/// degrades to `None` instead of a wrong value.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PlayerFacts {
    pub name: Option<String>,
    pub level: Option<i64>,
}

pub fn player_facts(player_sav: &[u8]) -> PlayerFacts {
    let Some(facts) = facts_from_sav(player_sav) else {
        return PlayerFacts::default();
    };
    let name = facts
        .string("NickName")
        .or_else(|| facts.string("CharacterName"))
        .or_else(|| facts.string("PlayerName"))
        .map(str::to_owned)
        .filter(|s| !s.is_empty());
    let level = facts.int("Level").filter(|l| (1..=1000).contains(l));
    PlayerFacts { name, level }
}

/// Recursively collect string/int facts. Depth- and size-capped.
fn collect_properties(props: &Properties, depth: usize, out: &mut Facts) {
    if depth > MAX_DEPTH || (out.strings.len() >= MAX_ENTRIES && out.ints.len() >= MAX_ENTRIES) {
        return;
    }
    for (key, prop) in &props.0 {
        if out.strings.len() >= MAX_ENTRIES && out.ints.len() >= MAX_ENTRIES {
            return;
        }
        let name = key.1.as_str();
        match prop {
            Property::Str(v) | Property::Name(v) | Property::Enum(v) => {
                if !v.is_empty() && out.strings.len() < MAX_ENTRIES {
                    out.strings.push((name.to_owned(), v.clone()));
                }
            }
            Property::Int(v) => push_int(out, name, *v as i64),
            Property::Int8(v) => push_int(out, name, *v as i64),
            Property::Int16(v) => push_int(out, name, *v as i64),
            Property::Int64(v) => push_int(out, name, *v),
            Property::UInt8(v) => push_int(out, name, *v as i64),
            Property::UInt16(v) => push_int(out, name, *v as i64),
            Property::UInt32(v) => push_int(out, name, *v as i64),
            Property::UInt64(v) => push_int(out, name, (*v).min(i64::MAX as u64) as i64),
            Property::Struct(StructValue::Struct(nested)) => {
                collect_properties(nested, depth + 1, out);
            }
            Property::Map(entries) => {
                for entry in entries.iter().take(256) {
                    if let Property::Struct(StructValue::Struct(nested)) = &entry.value {
                        collect_properties(nested, depth + 1, out);
                    }
                }
            }
            Property::Array(ValueVec::Str(values)) => {
                for v in values.iter().take(64) {
                    if !v.is_empty() && out.strings.len() < MAX_ENTRIES {
                        out.strings.push((name.to_owned(), v.clone()));
                    }
                }
            }
            Property::Set(ValueVec::Str(values)) => {
                for v in values.iter().take(64) {
                    if !v.is_empty() && out.strings.len() < MAX_ENTRIES {
                        out.strings.push((name.to_owned(), v.clone()));
                    }
                }
            }
            // Byte blobs, raw data, engine structs (vectors, curves, …) hold
            // nothing the facts care about.
            _ => {}
        }
    }
}

fn push_int(out: &mut Facts, name: &str, value: i64) {
    if out.ints.len() < MAX_ENTRIES {
        out.ints.push((name.to_owned(), value));
    }
}

/// Build a minimal GVAS blob (via uesave's own writer) for tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::io::Write as IoWrite;
    use uesave::{
        Header, PackageVersion, PropertyKey, PropertySchemas, PropertyTagDataPartial,
        PropertyTagPartial, PropertyType, Root, StructType,
    };

    pub fn props(entries: &[(&str, Property)]) -> Properties {
        let mut properties = Properties::default();
        for (name, value) in entries {
            properties.insert(PropertyKey::from(*name), value.clone());
        }
        properties
    }

    fn tag(value: &Property) -> PropertyTagPartial {
        let data = match value {
            Property::Array(ValueVec::Str(_)) => PropertyTagDataPartial::Array(Box::new(
                PropertyTagDataPartial::Other(PropertyType::StrProperty),
            )),
            Property::Struct(StructValue::Struct(_)) => PropertyTagDataPartial::Struct {
                // A user-defined struct needs its full type name in the tag
                // ("Struct(None)" is unreachable in the writer).
                struct_type: StructType::Struct(Some("/Script/Pal.SaveData".into())),
                id: uesave::FGuid::nil(),
            },
            other => PropertyTagDataPartial::Other(match other {
                Property::Str(_) | Property::Name(_) | Property::Enum(_) => {
                    PropertyType::StrProperty
                }
                Property::Int(_) => PropertyType::IntProperty,
                Property::Int64(_) => PropertyType::Int64Property,
                // Bool partials are filled from the property itself on write.
                Property::Bool(_) => PropertyType::BoolProperty,
                _ => PropertyType::ObjectProperty,
            }),
        };
        PropertyTagPartial { id: None, data }
    }

    /// Record a schema for every property path (the writer requires one per
    /// dotted path; normally they are recorded while reading).
    fn schemas_for(properties: &Properties) -> PropertySchemas {
        let mut schemas = PropertySchemas::new();
        fn walk(prefix: &str, properties: &Properties, schemas: &mut PropertySchemas) {
            for (key, value) in &properties.0 {
                let path = if prefix.is_empty() {
                    key.1.clone()
                } else {
                    format!("{prefix}.{}", key.1)
                };
                schemas.record(path.clone(), tag(value));
                if let Property::Struct(StructValue::Struct(nested)) = value {
                    walk(&path, nested, schemas);
                }
            }
        }
        walk("", properties, &mut schemas);
        schemas
    }

    pub fn test_save_blob(properties: Properties) -> Vec<u8> {
        let schemas = schemas_for(&properties);
        let save = Save {
            header: Header {
                magic: u32::from_le_bytes(*b"GVAS"),
                save_game_version: 3,
                package_version: PackageVersion {
                    ue4: 522,
                    ue5: Some(1008),
                },
                engine_version_major: 5,
                engine_version_minor: 1,
                engine_version_patch: 1,
                engine_version_build: 0,
                engine_version: "++UE5+Release-5.1".into(),
                custom_version: Some((1, Vec::new())),
            },
            schemas,
            root: Root {
                save_game_type: "/Script/Pal.PalTestSaveData".into(),
                properties,
            },
            extra: Vec::new(),
        };
        let mut blob = Cursor::new(Vec::new());
        save.write(&mut blob).expect("write test save");
        blob.into_inner()
    }

    pub fn zlib_frame(gvas: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(gvas).expect("zlib compress");
        let compressed = encoder.finish().expect("zlib finish");
        let mut out = MAGIC_ZLIB.to_vec();
        out.push(0x31);
        out.extend_from_slice(&(gvas.len() as u64).to_le_bytes());
        out.extend_from_slice(&compressed);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{props, test_save_blob, zlib_frame};
    use super::*;

    #[test]
    fn decompression_framing() {
        // Uncompressed GVAS passes through.
        assert_eq!(decompress_sav(b"GVASxx"), Some(b"GVASxx".to_vec()));
        // Oodle is refused (no SDK), malformed framing refused.
        assert_eq!(decompress_sav(b"PlMxx"), None);
        assert_eq!(decompress_sav(&[0u8; 4]), None);
        assert_eq!(decompress_sav(b""), None);
        // A zlib-framed blob decompresses.
        let blob = test_save_blob(props(&[("WorldName", Property::Str("Pal HQ".into()))]));
        let framed = zlib_frame(&blob);
        assert_eq!(decompress_sav(&framed).unwrap(), blob);
    }

    #[test]
    fn facts_round_trip_through_uesave_writer() {
        let nested = props(&[
            ("NickName", Property::Str("Pal Trainer".into())),
            ("Level", Property::Int(42)),
            ("Hidden", Property::Bool(true)),
        ]);
        let blob = test_save_blob(props(&[
            ("WorldName", Property::Str("Pal HQ".into())),
            ("SaveData", Property::Struct(StructValue::Struct(nested))),
            (
                "Tags",
                Property::Array(ValueVec::Str(vec![
                    "alpha".into(),
                    String::new(),
                    "beta".into(),
                ])),
            ),
            ("BigNum", Property::Int64(9_000_000_000)),
        ]));
        let facts = parse_facts(&blob).expect("parse");
        assert_eq!(facts.string("WorldName"), Some("Pal HQ"));
        assert_eq!(facts.string("NickName"), Some("Pal Trainer"));
        assert_eq!(facts.int("Level"), Some(42));
        assert_eq!(facts.int("BigNum"), Some(9_000_000_000));
        assert_eq!(facts.string("Tags"), Some("alpha"));
        // World-name and player-facts helpers on the framed blob.
        assert_eq!(world_name(&zlib_frame(&blob)).as_deref(), Some("Pal HQ"));
        let player = player_facts(&zlib_frame(&blob));
        assert_eq!(player.name.as_deref(), Some("Pal Trainer"));
        assert_eq!(player.level, Some(42));
    }

    #[test]
    fn failures_degrade_to_none() {
        assert_eq!(world_name(b"PlM-not-parseable"), None);
        assert_eq!(world_name(b""), None);
        // Parseable but missing the field.
        let blob = test_save_blob(props(&[("Other", Property::Str("x".into()))]));
        assert_eq!(world_name(&blob), None);
        let player = player_facts(&blob);
        assert_eq!(player, PlayerFacts::default());
    }
}
