//! `PalWorldSettings.ini` — the world settings document.
//!
//! File shape (exactly two real lines):
//!
//! ```ini
//! [/Script/Pal.PalGameWorldSettings]
//! OptionSettings=(Difficulty=None,DayTimeSpeedRate=1.000000,ServerName="My Server",…)
//! ```
//!
//! The game parses the whole line or nothing: one malformed value silently
//! reverts every setting to defaults, so this module validates every write
//! against the schema and re-renders the whole tuple. Key order, defaults,
//! and the float formatting (six decimals) follow the canonical template of
//! [psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server),
//! the game image this panel runs — the file it generates and the file the
//! panel generates are interchangeable.
//!
//! Panel-managed keys (`RESTAPIEnabled`, `bUseAuth`) are re-pinned at every
//! container start because the panel's player/backup/shutdown integrations
//! depend on the game REST API.

use super::ueini::{self, Entry, Ini};
use anyhow::{Context, bail};
use serde::Serialize;
use serde_json::{Value, json};

pub const SECTION: &str = "/Script/Pal.PalGameWorldSettings";
pub const TUPLE_KEY: &str = "OptionSettings";

/// The REST API the panel depends on must stay on; these are re-pinned at
/// every start and shown as "managed" in the UI.
pub const MANAGED_KEYS: &[&str] = &["RESTAPIEnabled", "bUseAuth"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Bool,
    Int,
    Float,
    Str,
    Enum,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Server,
    Access,
    World,
    Rates,
    Players,
    Pvp,
    Network,
}

#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub key: &'static str,
    pub kind: ValueKind,
    /// The raw ini value psp-palworld-server writes by default.
    pub default: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: &'static [&'static str],
    pub group: Group,
    pub description: &'static str,
}

const fn d(
    key: &'static str,
    kind: ValueKind,
    default: &'static str,
    group: Group,
    description: &'static str,
) -> Def {
    Def {
        key,
        kind,
        default,
        min: None,
        max: None,
        choices: &[],
        group,
        description,
    }
}

const fn r(
    key: &'static str,
    kind: ValueKind,
    default: &'static str,
    min: f64,
    max: f64,
    group: Group,
    description: &'static str,
) -> Def {
    Def {
        key,
        kind,
        default,
        min: Some(min),
        max: Some(max),
        choices: &[],
        group,
        description,
    }
}

const fn c(
    key: &'static str,
    default: &'static str,
    choices: &'static [&'static str],
    group: Group,
    description: &'static str,
) -> Def {
    Def {
        key,
        kind: ValueKind::Enum,
        default,
        min: None,
        max: None,
        choices,
        group,
        description,
    }
}

/// The canonical setting list, in psp-palworld-server's template order.
pub static DEFS: &[Def] = &[
    d(
        "Difficulty",
        ValueKind::Enum,
        "None",
        Group::World,
        "Game difficulty (None keeps per-world defaults).",
    ),
    c(
        "RandomizerType",
        "None",
        &["None", "Region", "All"],
        Group::World,
        "Randomizes world layout: regions or the whole map.",
    ),
    d(
        "RandomizerSeed",
        ValueKind::Str,
        "\"\"",
        Group::World,
        "Seed for the randomizer (empty = automatic).",
    ),
    d(
        "bIsRandomizerPalLevelRandom",
        ValueKind::Bool,
        "False",
        Group::World,
        "Randomize wild Pal levels.",
    ),
    r(
        "DayTimeSpeedRate",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Daytime speed multiplier.",
    ),
    r(
        "NightTimeSpeedRate",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Night time speed multiplier.",
    ),
    r(
        "ExpRate",
        ValueKind::Float,
        "1.000000",
        0.1,
        20.0,
        Group::Rates,
        "Experience gain multiplier.",
    ),
    r(
        "PalCaptureRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "Pal capture success multiplier.",
    ),
    r(
        "PalSpawnNumRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "Wild Pal spawn density multiplier.",
    ),
    r(
        "PalDamageRateAttack",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Damage dealt by Pals.",
    ),
    r(
        "PalDamageRateDefense",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Damage taken by Pals.",
    ),
    r(
        "PlayerDamageRateAttack",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Damage dealt by players.",
    ),
    r(
        "PlayerDamageRateDefense",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Damage taken by players.",
    ),
    r(
        "PlayerStomachDecreaceRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "How fast player hunger drains (spelling is the game's).",
    ),
    r(
        "PlayerStaminaDecreaceRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "How fast player stamina drains.",
    ),
    r(
        "PlayerAutoHPRegeneRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Player passive HP regeneration.",
    ),
    r(
        "PlayerAutoHpRegeneRateInSleep",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Player HP regeneration while sleeping.",
    ),
    r(
        "PalStomachDecreaceRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "How fast Pal hunger drains.",
    ),
    r(
        "PalStaminaDecreaceRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "How fast Pal stamina drains.",
    ),
    r(
        "PalAutoHPRegeneRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Pal passive HP regeneration.",
    ),
    r(
        "PalAutoHpRegeneRateInSleep",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Pal HP regeneration while sleeping.",
    ),
    r(
        "BuildObjectHpRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Structure health multiplier.",
    ),
    r(
        "BuildObjectDamageRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Damage structures take.",
    ),
    r(
        "BuildObjectDeteriorationDamageRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Structure decay rate.",
    ),
    r(
        "CollectionDropRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "Resource gathering yield.",
    ),
    r(
        "CollectionObjectHpRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "Gatherable object health.",
    ),
    r(
        "CollectionObjectRespawnSpeedRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "How fast gatherables respawn.",
    ),
    r(
        "EnemyDropItemRate",
        ValueKind::Float,
        "1.000000",
        0.5,
        3.0,
        Group::Rates,
        "Enemy loot drop multiplier.",
    ),
    c(
        "DeathPenalty",
        "All",
        &["None", "Item", "ItemAndEquipment", "All"],
        Group::World,
        "What a player loses on death.",
    ),
    d(
        "bEnablePlayerToPlayerDamage",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Allow direct player damage (PvP basics).",
    ),
    d(
        "bEnableFriendlyFire",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Damage between guild members.",
    ),
    d(
        "bEnableInvaderEnemy",
        ValueKind::Bool,
        "True",
        Group::World,
        "Raid events attack bases.",
    ),
    d(
        "bActiveUNKO",
        ValueKind::Bool,
        "False",
        Group::World,
        "Enable the joke dung-drop item.",
    ),
    d(
        "bEnableAimAssistPad",
        ValueKind::Bool,
        "True",
        Group::Players,
        "Aim assist for controllers.",
    ),
    d(
        "bEnableAimAssistKeyboard",
        ValueKind::Bool,
        "False",
        Group::Players,
        "Aim assist for keyboard and mouse.",
    ),
    r(
        "DropItemMaxNum",
        ValueKind::Int,
        "3000",
        0.0,
        5000.0,
        Group::World,
        "Maximum dropped items in the world.",
    ),
    r(
        "DropItemMaxNum_UNKO",
        ValueKind::Int,
        "100",
        0.0,
        5000.0,
        Group::World,
        "Maximum dropped dung items.",
    ),
    r(
        "BaseCampMaxNum",
        ValueKind::Int,
        "128",
        1.0,
        4096.0,
        Group::Players,
        "Total base camps per world.",
    ),
    r(
        "BaseCampWorkerMaxNum",
        ValueKind::Int,
        "15",
        1.0,
        20.0,
        Group::Players,
        "Pals working per base camp (the game caps this at 20).",
    ),
    r(
        "DropItemAliveMaxHours",
        ValueKind::Float,
        "1.000000",
        0.0,
        240.0,
        Group::World,
        "Hours before dropped items despawn.",
    ),
    d(
        "bAutoResetGuildNoOnlinePlayers",
        ValueKind::Bool,
        "False",
        Group::Players,
        "Disband guilds whose members are all offline past the limit.",
    ),
    r(
        "AutoResetGuildTimeNoOnlinePlayers",
        ValueKind::Float,
        "72.000000",
        0.0,
        240.0,
        Group::Players,
        "Hours offline before an idle guild resets.",
    ),
    r(
        "GuildPlayerMaxNum",
        ValueKind::Int,
        "20",
        1.0,
        100.0,
        Group::Players,
        "Players per guild.",
    ),
    r(
        "BaseCampMaxNumInGuild",
        ValueKind::Int,
        "4",
        1.0,
        16.0,
        Group::Players,
        "Base camps per guild.",
    ),
    r(
        "PalEggDefaultHatchingTime",
        ValueKind::Float,
        "72.000000",
        0.0,
        240.0,
        Group::Rates,
        "Hours for an egg to hatch.",
    ),
    r(
        "WorkSpeedRate",
        ValueKind::Float,
        "1.000000",
        0.1,
        5.0,
        Group::Rates,
        "Pal work speed multiplier.",
    ),
    r(
        "AutoSaveSpan",
        ValueKind::Float,
        "30.000000",
        30.0,
        120.0,
        Group::World,
        "Seconds between automatic saves.",
    ),
    d(
        "bIsMultiplay",
        ValueKind::Bool,
        "False",
        Group::World,
        "Allow multiple players per world instance.",
    ),
    d(
        "bIsPvP",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Enable PvP mode.",
    ),
    d(
        "bHardcore",
        ValueKind::Bool,
        "False",
        Group::World,
        "Hardcore: dead characters are gone.",
    ),
    d(
        "bCharacterRecreateInHardcore",
        ValueKind::Bool,
        "False",
        Group::World,
        "Allow recreating a character after a hardcore death.",
    ),
    d(
        "bPalLost",
        ValueKind::Bool,
        "False",
        Group::World,
        "Pals are lost on death.",
    ),
    d(
        "bCanPickupOtherGuildDeathPenaltyDrop",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Other guilds may loot your death drops.",
    ),
    d(
        "bEnableNonLoginPenalty",
        ValueKind::Bool,
        "True",
        Group::Players,
        "Penalty applied to players who do not log in.",
    ),
    d(
        "bEnableFastTravel",
        ValueKind::Bool,
        "True",
        Group::Players,
        "Fast travel waypoints work.",
    ),
    d(
        "bIsStartLocationSelectByMap",
        ValueKind::Bool,
        "True",
        Group::Players,
        "New players choose the start location on the map.",
    ),
    d(
        "bExistPlayerAfterLogout",
        ValueKind::Bool,
        "False",
        Group::Players,
        "Keep player characters in the world after logout.",
    ),
    d(
        "bEnableDefenseOtherGuildPlayer",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Defend against players of other guilds.",
    ),
    d(
        "bInvisibleOtherGuildBaseCampAreaFX",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Hide other guilds' base camp area effects.",
    ),
    d(
        "bBuildAreaLimit",
        ValueKind::Bool,
        "False",
        Group::Players,
        "Restrict building around other guilds' camps.",
    ),
    r(
        "ItemWeightRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Item weight multiplier.",
    ),
    r(
        "CoopPlayerMaxNum",
        ValueKind::Int,
        "4",
        1.0,
        4.0,
        Group::Players,
        "Co-op players per guild instance.",
    ),
    r(
        "ServerPlayerMaxNum",
        ValueKind::Int,
        "32",
        1.0,
        128.0,
        Group::Server,
        "Maximum players on the server.",
    ),
    d(
        "ServerName",
        ValueKind::Str,
        "\"Default Palworld Server\"",
        Group::Server,
        "Server name shown in the browser and the in-game list.",
    ),
    d(
        "ServerDescription",
        ValueKind::Str,
        "\"\"",
        Group::Server,
        "Server description.",
    ),
    d(
        "AdminPassword",
        ValueKind::Str,
        "\"\"",
        Group::Access,
        "Admin and REST API password (the panel generates one).",
    ),
    d(
        "ServerPassword",
        ValueKind::Str,
        "\"\"",
        Group::Access,
        "Join password (empty = public).",
    ),
    r(
        "PublicPort",
        ValueKind::Int,
        "8211",
        1.0,
        65535.0,
        Group::Server,
        "Port advertised to the community list. Managed by the panel: the instance's game port, or its public_port launch flag.",
    ),
    d(
        "PublicIP",
        ValueKind::Str,
        "\"\"",
        Group::Server,
        "IP advertised to the community list (empty = the game detects it). Pinned when the instance sets a public_ip launch flag.",
    ),
    d(
        "Region",
        ValueKind::Str,
        "\"\"",
        Group::Server,
        "Server region tag.",
    ),
    d(
        "bUseAuth",
        ValueKind::Bool,
        "True",
        Group::Access,
        "Require authentication on admin features and the REST API (managed by the panel).",
    ),
    d(
        "BanListURL",
        ValueKind::Str,
        "\"https://api.palworldgame.com/api/banlist.txt\"",
        Group::Access,
        "Upstream ban list applied at startup.",
    ),
    d(
        "RESTAPIEnabled",
        ValueKind::Bool,
        "True",
        Group::Network,
        "Game REST API (players, metrics, save, shutdown) — the panel requires this.",
    ),
    r(
        "RESTAPIPort",
        ValueKind::Int,
        "8212",
        1.0,
        65535.0,
        Group::Network,
        "Game REST API TCP port (internal only — never port-forward).",
    ),
    d(
        "bShowPlayerList",
        ValueKind::Bool,
        "True",
        Group::Server,
        "Show the player list in-game.",
    ),
    r(
        "ChatPostLimitPerMinute",
        ValueKind::Int,
        "10",
        1.0,
        100.0,
        Group::Players,
        "Chat messages per minute per player.",
    ),
    d(
        "CrossplayPlatforms",
        ValueKind::List,
        "(Steam,Xbox,PS5,Mac)",
        Group::Server,
        "Platforms allowed to join (parenthesised list).",
    ),
    d(
        "bIsUseBackupSaveData",
        ValueKind::Bool,
        "True",
        Group::Network,
        "Keep the game's own rolling save backups.",
    ),
    r(
        "SupplyDropSpan",
        ValueKind::Int,
        "180",
        30.0,
        3600.0,
        Group::World,
        "Seconds between supply drops.",
    ),
    d(
        "EnablePredatorBossPal",
        ValueKind::Bool,
        "True",
        Group::World,
        "Predator boss Pals appear.",
    ),
    r(
        "MaxBuildingLimitNum",
        ValueKind::Int,
        "0",
        0.0,
        100000.0,
        Group::Players,
        "Maximum buildable structures per player (0 = unlimited).",
    ),
    r(
        "ServerReplicatePawnCullDistance",
        ValueKind::Float,
        "15000.000000",
        1000.0,
        100000.0,
        Group::Network,
        "Cull distance for replicated Pawns.",
    ),
    r(
        "ServerReplicatePawnCullDistanceInBaseCamp",
        ValueKind::Float,
        "5000.000000",
        1000.0,
        100000.0,
        Group::Network,
        "Cull distance for replicated Pawns inside base camps.",
    ),
    d(
        "bAllowGlobalPalboxExport",
        ValueKind::Bool,
        "True",
        Group::Network,
        "Allow exporting the Palbox.",
    ),
    d(
        "bAllowGlobalPalboxImport",
        ValueKind::Bool,
        "False",
        Group::Network,
        "Allow importing into the Palbox.",
    ),
    r(
        "EquipmentDurabilityDamageRate",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "How fast equipment loses durability.",
    ),
    r(
        "ItemContainerForceMarkDirtyInterval",
        ValueKind::Float,
        "1.000000",
        0.0,
        60.0,
        Group::Network,
        "Seconds between container persistence flushes.",
    ),
    r(
        "ItemCorruptionMultiplier",
        ValueKind::Float,
        "1.000000",
        0.0,
        5.0,
        Group::Rates,
        "Item corruption growth rate.",
    ),
    r(
        "GuildRejoinCooldownMinutes",
        ValueKind::Int,
        "60",
        0.0,
        10080.0,
        Group::Pvp,
        "Minutes before a player may rejoin a guild they left.",
    ),
    r(
        "BlockRespawnTime",
        ValueKind::Float,
        "5.000000",
        0.0,
        3600.0,
        Group::Pvp,
        "Seconds a dead player cannot respawn.",
    ),
    r(
        "RespawnPenaltyDurationThreshold",
        ValueKind::Float,
        "1800.000000",
        0.0,
        86400.0,
        Group::Pvp,
        "Respawn penalty threshold in seconds.",
    ),
    r(
        "RespawnPenaltyTimeScale",
        ValueKind::Float,
        "2.000000",
        1.0,
        10.0,
        Group::Pvp,
        "Respawn penalty time scale.",
    ),
    d(
        "bEnableFastTravelOnlyBaseCamp",
        ValueKind::Bool,
        "False",
        Group::Players,
        "Fast travel only to base camps.",
    ),
    d(
        "bAdditionalDropItemWhenPlayerKillingInPvPMode",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Drop a bonus item when a player kills a player.",
    ),
    d(
        "AdditionalDropItemWhenPlayerKillingInPvPMode",
        ValueKind::Str,
        "\"\"",
        Group::Pvp,
        "The bonus PvP kill drop item ID.",
    ),
    r(
        "AdditionalDropItemNumWhenPlayerKillingInPvPMode",
        ValueKind::Int,
        "1",
        1.0,
        1000.0,
        Group::Pvp,
        "How many bonus PvP kill drops.",
    ),
    d(
        "bDisplayPvPItemNumOnWorldMap_BaseCamp",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Show PvP item counts on the world map for base camps.",
    ),
    d(
        "bDisplayPvPItemNumOnWorldMap_Player",
        ValueKind::Bool,
        "False",
        Group::Pvp,
        "Show PvP item counts on the world map for players.",
    ),
    d(
        "bAllowEnhanceStat_Health",
        ValueKind::Bool,
        "True",
        Group::Rates,
        "Allow raising max HP with stat points.",
    ),
    d(
        "bAllowEnhanceStat_Attack",
        ValueKind::Bool,
        "True",
        Group::Rates,
        "Allow raising attack with stat points.",
    ),
    d(
        "bAllowEnhanceStat_Stamina",
        ValueKind::Bool,
        "True",
        Group::Rates,
        "Allow raising stamina with stat points.",
    ),
    d(
        "bAllowEnhanceStat_Weight",
        ValueKind::Bool,
        "True",
        Group::Rates,
        "Allow raising carry weight with stat points.",
    ),
    d(
        "bAllowEnhanceStat_WorkSpeed",
        ValueKind::Bool,
        "True",
        Group::Rates,
        "Allow raising work speed with stat points.",
    ),
    d(
        "bAllowClientMod",
        ValueKind::Bool,
        "False",
        Group::Network,
        "Allow clients with mods to join.",
    ),
    d(
        "bIsShowJoinLeftMessage",
        ValueKind::Bool,
        "True",
        Group::Players,
        "Broadcast join/leave messages.",
    ),
    d(
        "RCONEnabled",
        ValueKind::Bool,
        "False",
        Group::Network,
        "Legacy RCON (optional; the panel uses the REST API instead).",
    ),
    r(
        "RCONPort",
        ValueKind::Int,
        "25575",
        1.0,
        65535.0,
        Group::Network,
        "RCON TCP port.",
    ),
];

pub fn def(key: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.key == key)
}

/// One world setting as the UI renders it.
#[derive(Serialize)]
pub struct SettingView {
    pub key: &'static str,
    pub kind: ValueKind,
    pub group: Group,
    pub description: &'static str,
    pub default: String,
    /// Raw value as written in the file ("" when absent → the default).
    pub raw: String,
    pub value: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: Option<&'static [&'static str]>,
    /// Re-pinned by the panel on every start; editing is possible but the
    /// panel will restore these values at next start.
    pub managed: bool,
}

/// An ordered `PalWorldSettings.ini` document.
#[derive(Clone, Debug, Default)]
pub struct WorldSettings {
    pub entries: Vec<Entry>,
    /// Lines between the header and the tuple (comments) are kept verbatim.
    pub header_comments: Vec<String>,
}

impl WorldSettings {
    /// Parse an existing file, keeping key order. An empty or unparseable
    /// file yields the defaults — the game itself silently reverts to
    /// defaults in that case.
    pub fn parse(text: &str) -> Self {
        let ini = Ini::parse(text);
        let mut header_comments = Vec::new();
        if let Some(section) = ini.section(SECTION) {
            for line in &section.lines {
                if let ueini::Line::Comment(c) = line {
                    header_comments.push(c.clone());
                } else if let ueini::Line::Kv { key, value } = line
                    && key == TUPLE_KEY
                    && value.starts_with('(')
                    && value.ends_with(')')
                {
                    let inner = &value[1..value.len() - 1];
                    let mut entries = ueini::parse_tuple(inner);
                    // psp's template duplicated two keys (SupplyDropSpan,
                    // ChatPostLimitPerMinute); dedupe on load, keeping the
                    // last occurrence.
                    let mut seen = std::collections::HashSet::new();
                    let mut deduped = Vec::new();
                    for e in entries.drain(..).rev() {
                        if seen.insert(e.key.clone()) {
                            deduped.push(e);
                        }
                    }
                    deduped.reverse();
                    return Self {
                        entries: deduped,
                        header_comments,
                    };
                }
            }
        }
        Self::default_with_comments(header_comments)
    }

    /// The document psp-palworld-server would generate from its defaults.
    pub fn defaults() -> Self {
        Self {
            entries: DEFS
                .iter()
                .map(|d| Entry {
                    key: d.key.to_owned(),
                    raw: d.default.to_owned(),
                })
                .collect(),
            header_comments: Vec::new(),
        }
    }

    fn default_with_comments(comments: Vec<String>) -> Self {
        let mut s = Self::defaults();
        s.header_comments = comments;
        s
    }

    /// The seed file for a fresh instance: defaults plus the panel-managed
    /// pins and the server identity.
    pub fn seed(
        server_name: &str,
        admin_password: &str,
        max_players: u32,
        public_port: u16,
    ) -> Self {
        let mut s = Self::defaults();
        let _ = s.set_str("ServerName", server_name);
        let _ = s.set_str("AdminPassword", admin_password);
        let _ = s.set_int("ServerPlayerMaxNum", max_players as i64);
        let _ = s.set_int("PublicPort", public_port as i64);
        let _ = s.set_bool("RESTAPIEnabled", true);
        let _ = s.set_bool("bUseAuth", true);
        s
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.key == key)
            .map(|e| e.raw.as_str())
    }

    /// Typed view over the raw value of a key.
    pub fn typed(&self, key: &str) -> Option<Value> {
        let raw = self.get(key)?;
        Some(parse_typed(key, raw))
    }

    fn set_raw(&mut self, key: &str, raw: String) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.key == key) {
            e.raw = raw;
        } else {
            self.entries.push(Entry {
                key: key.to_owned(),
                raw,
            });
        }
    }

    /// Validate and set by kind: the game reverts the WHOLE file on one bad
    /// value, so every write is checked against the schema first.
    pub fn set(&mut self, key: &str, value: &Value) -> anyhow::Result<()> {
        let Some(defn) = def(key) else {
            bail!("'{key}' is not a known Palworld setting");
        };
        let raw = format_typed(defn, value)?;
        self.set_raw(key, raw);
        Ok(())
    }

    pub fn set_str(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        self.set(key, &json!(value))
    }
    pub fn set_bool(&mut self, key: &str, value: bool) -> anyhow::Result<()> {
        self.set(key, &json!(value))
    }
    pub fn set_int(&mut self, key: &str, value: i64) -> anyhow::Result<()> {
        self.set(key, &json!(value))
    }
    pub fn set_float(&mut self, key: &str, value: f64) -> anyhow::Result<()> {
        self.set(key, &json!(value))
    }

    /// The admin password the panel passes to `rest-cli` for REST auth.
    pub fn admin_password(&self) -> String {
        self.get("AdminPassword")
            .map(ueini::unquote)
            .unwrap_or_default()
    }
    pub fn rest_api_port(&self) -> u16 {
        self.get("RESTAPIPort")
            .and_then(|v| v.parse().ok())
            .unwrap_or(8212)
    }

    pub fn to_ini_text(&self) -> String {
        let mut text = String::from("[");
        text.push_str(SECTION);
        text.push_str("]\n");
        for c in &self.header_comments {
            text.push_str(c);
            text.push('\n');
        }
        text.push_str(TUPLE_KEY);
        text.push_str("=(");
        text.push_str(&ueini::format_tuple(&self.entries));
        text.push_str(")\n");
        text
    }

    /// Every setting for the UI: schema order first (with file values), then
    /// any file-only keys as raw entries.
    pub fn describe(&self) -> Vec<SettingView> {
        let mut out = Vec::new();
        for defn in DEFS {
            let raw = self.get(defn.key).unwrap_or(defn.default).to_owned();
            out.push(SettingView {
                key: defn.key,
                kind: defn.kind,
                group: defn.group,
                description: defn.description,
                default: display_default(defn),
                value: parse_typed(defn.key, &raw),
                raw,
                min: defn.min,
                max: defn.max,
                choices: (!defn.choices.is_empty()).then_some(defn.choices),
                managed: MANAGED_KEYS.contains(&defn.key),
            });
        }
        let known: std::collections::HashSet<&str> = DEFS.iter().map(|d| d.key).collect();
        for e in &self.entries {
            if !known.contains(e.key.as_str()) {
                out.push(SettingView {
                    key: "",
                    kind: ValueKind::Str,
                    group: Group::World,
                    description: "Unknown setting preserved from the file.",
                    default: String::new(),
                    raw: format!("{}={}", e.key, e.raw),
                    value: json!(e.raw),
                    min: None,
                    max: None,
                    choices: None,
                    managed: false,
                });
            }
        }
        out
    }
}

fn display_default(defn: &Def) -> String {
    match defn.kind {
        ValueKind::Bool => defn.default.eq_ignore_ascii_case("true").to_string(),
        ValueKind::Int => defn
            .default
            .parse::<i64>()
            .map(|v| v.to_string())
            .unwrap_or_default(),
        ValueKind::Float => defn
            .default
            .parse::<f64>()
            .map(|v| v.to_string())
            .unwrap_or_default(),
        ValueKind::Str => ueini::unquote(defn.default),
        ValueKind::List => ueini::parse_list(defn.default).join(","),
        ValueKind::Enum => ueini::unquote(defn.default),
    }
}

/// Parse a raw ini value into typed JSON for the UI.
pub fn parse_typed(key: &str, raw: &str) -> Value {
    match scalar_kind_for(key) {
        ValueKind::Bool => json!(raw.trim().eq_ignore_ascii_case("true")),
        ValueKind::Int => json!(raw.trim().parse::<i64>().unwrap_or(0)),
        ValueKind::Float => json!(raw.trim().parse::<f64>().unwrap_or(0.0)),
        ValueKind::Str => json!(ueini::unquote(raw)),
        ValueKind::List => json!(ueini::parse_list(raw)),
        ValueKind::Enum => json!(ueini::unquote(raw)),
    }
}

fn scalar_kind_for(key: &str) -> ValueKind {
    def(key).map(|d| d.kind).unwrap_or(ValueKind::Str)
}

/// Validate a UI value against the schema and render the raw ini text.
fn format_typed(defn: &Def, value: &Value) -> anyhow::Result<String> {
    let check = |n: f64, label: &str| -> anyhow::Result<()> {
        if let Some(min) = defn.min
            && n < min
        {
            bail!("{label} must be at least {min}");
        }
        if let Some(max) = defn.max
            && n > max
        {
            bail!("{label} must be at most {max}");
        }
        Ok(())
    };
    match defn.kind {
        ValueKind::Bool => {
            let v = value.as_bool().context("'value' must be a boolean")?;
            Ok(if v { "True".into() } else { "False".into() })
        }
        ValueKind::Int => {
            let v = value
                .as_i64()
                .or_else(|| value.as_str()?.parse().ok())
                .context("'value' must be an integer")?;
            check(v as f64, defn.key)?;
            Ok(v.to_string())
        }
        ValueKind::Float => {
            let v = value
                .as_f64()
                .or_else(|| value.as_str()?.parse().ok())
                .context("'value' must be a number")?;
            check(v, defn.key)?;
            Ok(format!("{v:.6}"))
        }
        ValueKind::Str => {
            let v = value.as_str().context("'value' must be a string")?;
            Ok(ueini::quote(v))
        }
        ValueKind::Enum => {
            let v = value.as_str().context("'value' must be a string")?;
            if !defn.choices.is_empty() && !defn.choices.contains(&v) {
                bail!("{} must be one of: {}", defn.key, defn.choices.join(", "));
            }
            Ok(v.to_owned())
        }
        ValueKind::List => {
            let items: Vec<String> = value
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .or_else(|| {
                    value
                        .as_str()
                        .map(|s| s.split(',').map(str::trim).map(str::to_owned).collect())
                })
                .context("'value' must be an array of strings")?;
            Ok(ueini::format_list(&items))
        }
    }
}

/// Warnings derived from the document + world state, shown on the settings
/// page: `WorldOption.sav` silently overrides every value here.
pub fn warnings(document: &WorldSettings, world_option_present: bool) -> Vec<String> {
    let mut out = Vec::new();
    if world_option_present {
        out.push(
            "WorldOption.sav exists in the active world — the game uses it \
             instead of this file for most settings. Delete it (via Backups → \
             Files) to make PalWorldSettings.ini authoritative."
                .to_string(),
        );
    }
    if let Some(raw) = document.get("RESTAPIEnabled")
        && !raw.eq_ignore_ascii_case("true")
    {
        out.push("RESTAPIEnabled is off — players, backups, and graceful shutdown will not work until the next start re-pins it.".to_string());
    }
    if let Some(pw) = document.get("AdminPassword")
        && ueini::unquote(pw).is_empty()
    {
        out.push(
            "AdminPassword is empty — the REST API accepts no requests without it.".to_string(),
        );
    }
    out
}

/// Sanity test helper used by the launch path: make sure the file parses and
/// carries the two keys the panel depends on.
pub fn validate_for_start(document: &WorldSettings) -> anyhow::Result<()> {
    let raw_rest = document.get("RESTAPIEnabled").unwrap_or("True");
    anyhow::ensure!(
        raw_rest.eq_ignore_ascii_case("true"),
        "RESTAPIEnabled must be true"
    );
    let port = document.rest_api_port();
    anyhow::ensure!((1..=65535).contains(&port), "RESTAPIPort {port} is invalid");
    anyhow::ensure!(
        !document.admin_password().is_empty(),
        "AdminPassword must not be empty (the panel generates one on instance create)"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[/Script/Pal.PalGameWorldSettings]\nOptionSettings=(Difficulty=None,DayTimeSpeedRate=1.000000,ServerName=\"My, Server\",CrossplayPlatforms=(Steam,Xbox,PS5,Mac),RESTAPIEnabled=True,RESTAPIPort=8212)\n";

    #[test]
    fn unknown_keys_survive_a_rewrite() {
        // A key the panel does not know (added by hand or through the raw
        // editor) must come back out exactly as it went in: the boot-time
        // pin step re-renders the file and must not strip it.
        let text = SAMPLE.replace(
            "RESTAPIPort=8212)",
            "RESTAPIPort=8212,bIsUseCommunity=True)",
        );
        let mut doc = WorldSettings::parse(&text);
        doc.set_bool("bUseAuth", true).unwrap();
        doc.set_int("PublicPort", 15919).unwrap();
        let out = doc.to_ini_text();
        assert!(out.contains("bIsUseCommunity=True"), "{out}");
        assert_eq!(
            WorldSettings::parse(&out).get("bIsUseCommunity"),
            Some("True")
        );
        // Still unknown to the schema: editable only as raw text.
        assert!(doc.set_bool("bIsUseCommunity", false).is_err());
    }

    #[test]
    fn parse_keeps_order_and_quotes() {
        let doc = WorldSettings::parse(SAMPLE);
        let keys: Vec<_> = doc.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Difficulty",
                "DayTimeSpeedRate",
                "ServerName",
                "CrossplayPlatforms",
                "RESTAPIEnabled",
                "RESTAPIPort"
            ]
        );
        assert_eq!(doc.get("ServerName"), Some("\"My, Server\""));
        assert_eq!(doc.typed("ServerName"), Some(json!("My, Server")));
        assert_eq!(
            doc.typed("CrossplayPlatforms"),
            Some(json!(["Steam", "Xbox", "PS5", "Mac"]))
        );
        assert_eq!(doc.typed("RESTAPIPort"), Some(json!(8212)));
        assert_eq!(doc.admin_password(), "");
        assert_eq!(doc.rest_api_port(), 8212);
    }

    #[test]
    fn defaults_render_and_reparse_stably() {
        let doc = WorldSettings::defaults();
        let text = doc.to_ini_text();
        assert!(
            text.starts_with(
                "[/Script/Pal.PalGameWorldSettings]\nOptionSettings=(Difficulty=None,"
            )
        );
        let reparsed = WorldSettings::parse(&text);
        assert_eq!(reparsed.to_ini_text(), text, "round trip is stable");
        // A couple of psp defaults survive.
        assert_eq!(reparsed.get("DeathPenalty"), Some("All"));
        assert_eq!(reparsed.get("bEnableInvaderEnemy"), Some("True"));
        assert_eq!(
            reparsed.get("ServerName"),
            Some("\"Default Palworld Server\"")
        );
    }

    #[test]
    fn set_validates_every_kind() {
        let mut doc = WorldSettings::defaults();
        doc.set_bool("bIsPvP", true).unwrap();
        assert_eq!(doc.get("bIsPvP"), Some("True"));
        doc.set_str("ServerName", "Pal \"World\"").unwrap();
        assert_eq!(doc.get("ServerName"), Some("\"Pal World\""));
        doc.set_float("DayTimeSpeedRate", 2.5).unwrap();
        assert_eq!(doc.get("DayTimeSpeedRate"), Some("2.500000"));
        doc.set_int("ServerPlayerMaxNum", 16).unwrap();
        assert_eq!(doc.get("ServerPlayerMaxNum"), Some("16"));
        doc.set("CrossplayPlatforms", &json!(["Steam"])).unwrap();
        assert_eq!(doc.get("CrossplayPlatforms"), Some("(Steam)"));
        // Out of range and bad enum are refused.
        assert!(doc.set_float("ExpRate", 99.0).is_err());
        assert!(doc.set("DeathPenalty", &json!("Never")).is_err());
        assert!(doc.set("NotASetting", &json!(1)).is_err());
        assert!(doc.set("ServerPlayerMaxNum", &json!("fast")).is_err());
        // Int accepts a string form (typed inputs round-trip as strings).
        doc.set("ServerPlayerMaxNum", &json!("20")).unwrap();
        assert_eq!(doc.get("ServerPlayerMaxNum"), Some("20"));
    }

    #[test]
    fn seed_carries_the_panel_pins() {
        let doc = WorldSettings::seed("Pal HQ", "hunter2", 16, 8211);
        assert_eq!(doc.get("ServerName"), Some("\"Pal HQ\""));
        assert_eq!(doc.get("AdminPassword"), Some("\"hunter2\""));
        assert_eq!(doc.get("ServerPlayerMaxNum"), Some("16"));
        assert_eq!(doc.get("PublicPort"), Some("8211"));
        assert_eq!(doc.get("RESTAPIEnabled"), Some("True"));
        assert_eq!(doc.get("bUseAuth"), Some("True"));
        assert!(validate_for_start(&doc).is_ok());
    }

    #[test]
    fn empty_or_malformed_files_fall_back_to_defaults() {
        assert_eq!(WorldSettings::parse("").entries.len(), DEFS.len());
        assert_eq!(WorldSettings::parse("nonsense").entries.len(), DEFS.len());
    }

    #[test]
    fn warnings_flag_the_world_option_override() {
        let doc = WorldSettings::seed("x", "p", 16, 8211);
        let mut w = warnings(&doc, true);
        assert!(w.iter().any(|s| s.contains("WorldOption.sav")));
        w = warnings(&doc, false);
        assert!(w.is_empty());
        let mut broken = WorldSettings::defaults();
        broken.set_bool("RESTAPIEnabled", false).unwrap();
        assert!(
            warnings(&broken, false)
                .iter()
                .any(|s| s.contains("RESTAPIEnabled"))
        );
    }

    #[test]
    fn duplicated_keys_are_deduped_on_load() {
        let text = "[/Script/Pal.PalGameWorldSettings]\nOptionSettings=(SupplyDropSpan=180,ChatPostLimitPerMinute=10,SupplyDropSpan=90,ChatPostLimitPerMinute=20)\n";
        let doc = WorldSettings::parse(text);
        assert_eq!(doc.entries.len(), 2);
        assert_eq!(doc.get("SupplyDropSpan"), Some("90"));
        assert_eq!(doc.get("ChatPostLimitPerMinute"), Some("20"));
    }
}
