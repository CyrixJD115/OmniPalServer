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
//! (typed edits and raw saves alike) against the schema and re-renders the
//! whole tuple. Keys, order and defaults follow the game's own
//! `DefaultPalWorldSettings.ini`; floats keep its six-decimal form. See
//! [`Def`] for the sources each value was checked against.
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

/// Overwritten from the instance's own config at every start, so editing
/// them here would be undone: shown locked.
const INSTANCE_SET_KEYS: &[&str] = &["PublicPort"];

/// Per-instance identity: editable, but "reset to the game's default"
/// would be meaningless (ServerName) or break the panel (AdminPassword).
const NO_RESET_KEYS: &[&str] = &["ServerName", "AdminPassword"];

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

/// UI grouping, roughly following the sections of the official
/// configuration page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Name, player cap, listing, chat.
    Server,
    /// Passwords, authentication, ban list.
    Access,
    /// Time, events, spawns, world rules.
    World,
    /// Gameplay multipliers.
    Rates,
    /// Survival, death, travel, stats, voice.
    Players,
    /// Base camps, building, guilds.
    Bases,
    Pvp,
    /// Settings the official docs flag as costing server performance.
    Performance,
    /// REST API, RCON, logs, backups.
    Network,
    /// Engine knobs and legacy fields most servers never touch.
    Advanced,
}

/// One `OptionSettings` key.
///
/// Sources, checked 2026-12-05: the game's own `DefaultPalWorldSettings.ini`
/// (v1.0.2.100933, 119 keys) for every key and default; the official
/// configuration page (docs.palworldgame.com, v1.0.4) for meanings and the
/// only documented hard limits (BaseCampWorkerMaxNum ≤ 50,
/// BaseCampMaxNumInGuild ≤ 10, ServerReplicatePawnCullDistance
/// 5000–15000, FishingDifficultyRate 0.1–1.0) and the two keys added after
/// v1.0.2 (bAllowEnemyCampSpawnNearBaseCamp, FishingDifficultyRate).
/// Anything else gets only a sanity floor (no negative multipliers, valid
/// ports): the game accepts multipliers far outside the in-game sliders,
/// and inventing ceilings is how this list once capped workers at 20.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub key: &'static str,
    pub kind: ValueKind,
    /// The raw ini value the game ships in DefaultPalWorldSettings.ini.
    pub default: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: &'static [&'static str],
    /// Friendly names for `choices`, same order.
    pub choice_labels: &'static [&'static str],
    pub group: Group,
    /// Friendly name for the UI.
    pub label: &'static str,
    pub description: &'static str,
    /// Unit suffix for the UI ("×", "h", "min", "s", "cm", "days").
    pub unit: &'static str,
    /// The official docs say raising this costs server performance.
    pub perf: bool,
    /// Rendered as a password field.
    pub secret: bool,
}

const fn s(
    key: &'static str,
    kind: ValueKind,
    default: &'static str,
    group: Group,
    label: &'static str,
    description: &'static str,
) -> Def {
    Def {
        key,
        kind,
        default,
        min: None,
        max: None,
        choices: &[],
        choice_labels: &[],
        group,
        label,
        description,
        unit: "",
        perf: false,
        secret: false,
    }
}

/// A boolean setting.
const fn b(
    key: &'static str,
    default: &'static str,
    group: Group,
    label: &'static str,
    description: &'static str,
) -> Def {
    s(key, ValueKind::Bool, default, group, label, description)
}

/// A gameplay multiplier: float, never negative, default 1.
const fn x(key: &'static str, group: Group, label: &'static str, description: &'static str) -> Def {
    s(key, ValueKind::Float, "1.000000", group, label, description)
        .min(0.0)
        .unit("×")
}

impl Def {
    const fn min(mut self, min: f64) -> Self {
        self.min = Some(min);
        self
    }
    const fn range(mut self, min: f64, max: f64) -> Self {
        self.min = Some(min);
        self.max = Some(max);
        self
    }
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }
    const fn perf(mut self) -> Self {
        self.perf = true;
        self
    }
    const fn secret(mut self) -> Self {
        self.secret = true;
        self
    }
    const fn choices(
        mut self,
        choices: &'static [&'static str],
        labels: &'static [&'static str],
    ) -> Self {
        self.choices = choices;
        self.choice_labels = labels;
        self
    }
}

use Group as G;
use ValueKind as K;

pub const PLATFORMS: &[&str] = &["Steam", "Xbox", "PS5", "Mac"];

/// The canonical setting list, in the game's DefaultPalWorldSettings.ini
/// order (keys added since v1.0.2 sit next to their relatives).
pub static DEFS: &[Def] = &[
    s("Difficulty", K::Enum, "None", G::Advanced, "Difficulty preset (unused)",
        "Legacy field the game no longer reads. Leave it at None and tune the individual rates instead."),
    s("RandomizerType", K::Enum, "None", G::World, "Pal spawn randomizer",
        "Shuffles which Pals spawn where.")
        .choices(&["None", "Region", "All"], &["Off", "Shuffle per region", "Shuffle the whole map"]),
    s("RandomizerSeed", K::Str, "\"\"", G::World, "Randomizer seed",
        "Makes the shuffle repeatable. Leave blank for a random one."),
    b("bIsRandomizerPalLevelRandom", "False", G::World, "Fully random Pal levels",
        "With the randomizer on, Pals of any level can appear anywhere instead of levels suited to each area."),
    s("DayTimeSpeedRate", K::Float, "1.000000", G::World, "Day speed",
        "How fast daytime passes. 2 makes days go by twice as fast.").min(0.0).unit("×"),
    s("NightTimeSpeedRate", K::Float, "1.000000", G::World, "Night speed",
        "How fast night passes. 2 makes nights go by twice as fast.").min(0.0).unit("×"),
    x("ExpRate", G::Rates, "XP gain", "Experience earned by players and Pals."),
    x("PalCaptureRate", G::Rates, "Capture chance", "How easily Pals are caught."),
    x("PalSpawnNumRate", G::Rates, "Wild Pal amount",
        "How many wild Pals spawn. Higher values cost server performance.").perf(),
    x("WorkSpeedRate", G::Rates, "Pal work speed", "How fast Pals work at bases."),
    x("CollectionDropRate", G::Rates, "Gathering yield", "Items from trees, rocks and ore."),
    x("CollectionObjectHpRate", G::Rates, "Gatherable toughness", "Health of trees, rocks and ore."),
    x("CollectionObjectRespawnSpeedRate", G::Rates, "Gatherable respawn time",
        "Time before trees, rocks and ore grow back. Lower means faster."),
    x("EnemyDropItemRate", G::Rates, "Enemy drops", "Items dropped by defeated enemies and Pals."),
    x("ItemWeightRate", G::Rates, "Item weight", "How heavy items are."),
    x("EquipmentDurabilityDamageRate", G::Rates, "Equipment wear", "How fast equipment loses durability."),
    x("ItemCorruptionMultiplier", G::Rates, "Spoilage speed", "How fast food and other perishables spoil."),
    x("MonsterFarmActionSpeedRate", G::Rates, "Ranch production",
        "How fast Pals at the Ranch produce items."),
    s("FishingDifficultyRate", K::Float, "1.000000", G::Rates, "Fishing difficulty",
        "Difficulty of the fishing minigame, from 0.1 (easiest) to 1.0.").range(0.1, 1.0),
    s("PalEggDefaultHatchingTime", K::Float, "1.000000", G::Rates, "Huge Egg hatch time",
        "Hours to hatch a Huge Egg. Smaller eggs hatch faster.").min(0.0).unit("h"),
    x("PalDamageRateAttack", G::Rates, "Pal damage dealt", "Damage Pals deal."),
    x("PalDamageRateDefense", G::Rates, "Pal damage taken", "Damage Pals take. Lower makes Pals tougher."),
    x("PlayerDamageRateAttack", G::Rates, "Player damage dealt", "Damage players deal."),
    x("PlayerDamageRateDefense", G::Rates, "Player damage taken",
        "Damage players take. Lower makes players tougher."),
    x("BuildObjectHpRate", G::Bases, "Structure health", "Health of player-built structures."),
    x("BuildObjectDamageRate", G::Bases, "Damage to structures", "Damage structures take."),
    x("BuildObjectDeteriorationDamageRate", G::Bases, "Structure decay",
        "How fast structures outside a base decay. 0 stops decay."),
    x("PlayerStomachDecreaceRate", G::Players, "Player hunger", "How fast players get hungry."),
    x("PlayerStaminaDecreaceRate", G::Players, "Player stamina drain", "How fast player stamina drains."),
    x("PlayerAutoHPRegeneRate", G::Players, "Player HP regen", "Players' natural health regeneration."),
    x("PlayerAutoHpRegeneRateInSleep", G::Players, "Player HP regen in bed",
        "Players' health regeneration while sleeping."),
    x("PalStomachDecreaceRate", G::Players, "Pal hunger", "How fast Pals get hungry."),
    x("PalStaminaDecreaceRate", G::Players, "Pal stamina drain", "How fast Pal stamina drains."),
    x("PalAutoHPRegeneRate", G::Players, "Pal HP regen", "Pals' natural health regeneration."),
    x("PalAutoHpRegeneRateInSleep", G::Players, "Pal HP regen in Palbox",
        "Pals' health regeneration while resting in the Palbox."),
    s("DeathPenalty", K::Enum, "Item", G::Players, "Death penalty", "What a player drops on death.")
        .choices(
            &["None", "Item", "ItemAndEquipment", "All"],
            &[
                "Drop nothing",
                "Drop items (keep equipment)",
                "Drop items and equipment",
                "Drop items, equipment and party Pals",
            ],
        ),
    b("bPalLost", "False", G::Players, "Lose Pals on death",
        "Party Pals are lost for good when their player dies."),
    b("bHardcore", "False", G::Players, "Hardcore", "Players cannot respawn after dying."),
    b("bCharacterRecreateInHardcore", "False", G::Players, "New character after hardcore death",
        "Lets a player who died in hardcore mode make a new character."),
    b("bCanPickupOtherGuildDeathPenaltyDrop", "False", G::Pvp, "Loot other guilds' death drops",
        "Players may pick up what members of other guilds dropped on death."),
    b("bEnableNonLoginPenalty", "True", G::Players, "Offline penalty",
        "Penalties for players who stay offline a long time (not described in the official docs)."),
    s("BlockRespawnTime", K::Float, "5.000000", G::Players, "Respawn cooldown",
        "Seconds before a dead player can respawn.").min(0.0).unit("s"),
    s("RespawnPenaltyDurationThreshold", K::Float, "0.000000", G::Players, "Quick-death window",
        "Dying again within this many seconds of respawning multiplies the respawn cooldown. 0 turns it off.")
        .min(0.0).unit("s"),
    s("RespawnPenaltyTimeScale", K::Float, "2.000000", G::Players, "Quick-death cooldown multiplier",
        "How much longer the respawn cooldown gets after a quick death.").min(0.0).unit("×"),
    s("BaseCampMaxNum", K::Int, "128", G::Performance, "Total bases on the server",
        "Base camps allowed across the whole server, all guilds combined.").min(1.0).perf(),
    s("BaseCampWorkerMaxNum", K::Int, "15", G::Performance, "Pals working per base",
        "Up to 50. Each extra worker adds server load.").range(1.0, 50.0).perf(),
    s("BaseCampMaxNumInGuild", K::Int, "4", G::Performance, "Bases per guild",
        "Up to 10. More bases add server load.").range(1.0, 10.0).perf(),
    s("MaxBuildingLimitNum", K::Int, "0", G::Performance, "Structures per player",
        "Building limit for each player. 0 means unlimited.").min(0.0).perf(),
    b("bBuildAreaLimit", "False", G::Bases, "No building near landmarks",
        "Blocks building close to structures such as fast-travel points."),
    b("bEnableDefenseOtherGuildPlayer", "False", G::Pvp, "Base defense against other guilds",
        "Base defenders also fight players from other guilds (not described in the official docs)."),
    b("bInvisibleOtherGuildBaseCampAreaFX", "False", G::Bases, "Hide other guilds' base borders",
        "Hides the boundary effect around other guilds' bases."),
    b("bAllowEnemyCampSpawnNearBaseCamp", "False", G::World, "Enemy camps near bases",
        "Lets enemy camps spawn close to player bases."),
    b("bEnableBuildingPlayerUIdDisplay", "False", G::Bases, "Show who built structures",
        "Displays the builder's player ID on structures."),
    s("BuildingNameDisplayCacheTTLSeconds", K::Int, "60", G::Advanced, "Builder name cache",
        "Seconds the builder names shown on structures are cached.").min(0.0).unit("s"),
    s("DropItemMaxNum", K::Int, "3000", G::Performance, "Items on the ground",
        "Most dropped items that can exist in the world at once.").min(0.0).perf(),
    s("PhysicsActiveDropItemMaxNum", K::Int, "-1", G::Performance, "Dropped items with physics",
        "Most dropped items that simulate physics. -1 uses the game's default.").min(-1.0).perf(),
    s("DropItemMaxNum_UNKO", K::Int, "100", G::Advanced, "Droppings on the ground",
        "Most Pal droppings that can exist at once (legacy).").min(0.0),
    s("DropItemAliveMaxHours", K::Float, "1.000000", G::World, "Dropped item lifetime",
        "Hours before items on the ground disappear.").min(0.0).unit("h"),
    b("bActiveUNKO", "False", G::Advanced, "Pal droppings",
        "Legacy toggle for Pal droppings; not described in the official docs."),
    s("GuildPlayerMaxNum", K::Int, "20", G::Bases, "Players per guild",
        "Most members a guild can have.").min(1.0),
    b("bAutoResetGuildNoOnlinePlayers", "False", G::Bases, "Clean up inactive guilds",
        "Deletes the structures and base Pals of guilds whose members all stay offline too long."),
    s("AutoResetGuildTimeNoOnlinePlayers", K::Float, "72.000000", G::Bases, "Inactive guild cleanup after",
        "Hours every member must be offline before cleanup. Only used when cleanup is on.").min(0.0).unit("h"),
    s("GuildRejoinCooldownMinutes", K::Int, "0", G::Bases, "Guild rejoin cooldown",
        "Minutes a player must wait after leaving a guild before joining one again.").min(0.0).unit("min"),
    s("AutoTransferMasterCheckIntervalSeconds", K::Float, "3600.000000", G::Advanced,
        "Guild leader check interval",
        "Seconds between checks for guild masters who have been away too long.").min(0.0).unit("s"),
    s("AutoTransferMasterThresholdDays", K::Int, "14", G::Bases, "Hand over absent guild leader after",
        "Days a guild master can stay offline before leadership passes to another member.")
        .min(0.0).unit("days"),
    s("MaxGuildsPerFrame", K::Int, "10", G::Advanced, "Guild updates per frame",
        "Engine throttle for guild processing.").min(1.0),
    s("CoopPlayerMaxNum", K::Int, "4", G::Advanced, "Co-op party size",
        "Only for co-op worlds hosted from the game. Dedicated servers use Max players.").min(1.0),
    s("ServerPlayerMaxNum", K::Int, "32", G::Server, "Max players",
        "Players who can be online at the same time.").min(1.0),
    b("bIsPvP", "False", G::Pvp, "PvP mode", "Turns on player-versus-player rules."),
    b("bEnablePlayerToPlayerDamage", "False", G::Pvp, "Player damage to players",
        "Players can hurt other players."),
    b("bEnableFriendlyFire", "False", G::Pvp, "Friendly fire", "Guild members can hurt each other."),
    b("bAdditionalDropItemWhenPlayerKillingInPvPMode", "False", G::Pvp, "Extra drop on PvP kills",
        "A player killed in PvP drops a bonus item."),
    s("AdditionalDropItemWhenPlayerKillingInPvPMode", K::Str, "\"PlayerDropItem\"", G::Pvp,
        "PvP kill drop item", "Item ID of the bonus drop."),
    s("AdditionalDropItemNumWhenPlayerKillingInPvPMode", K::Int, "1", G::Pvp, "PvP kill drop amount",
        "How many of the bonus item drop.").min(0.0),
    b("bDisplayPvPItemNumOnWorldMap_BaseCamp", "False", G::Pvp, "Show bases' PvP items on the map",
        "The world map shows how many PvP-only items each base holds."),
    b("bDisplayPvPItemNumOnWorldMap_Player", "False", G::Pvp, "Show players' PvP items on the map",
        "The world map shows player locations and their PvP-only items."),
    b("bEnableFastTravel", "True", G::Players, "Fast travel",
        "Teleport between bases and Great Eagle Statues."),
    b("bEnableFastTravelOnlyBaseCamp", "False", G::Players, "Fast travel to bases only",
        "Fast travel works only between bases."),
    b("bIsStartLocationSelectByMap", "False", G::Players, "Choose start location",
        "New players pick where they start on the map."),
    b("bEnableInvaderEnemy", "True", G::World, "Base raids", "Enemy raids attack player bases."),
    s("SupplyDropSpan", K::Int, "180", G::World, "Meteorite and supply drop interval",
        "Minutes between meteorites and supply drops.").min(1.0).unit("min"),
    b("EnablePredatorBossPal", "True", G::World, "Predator Pals",
        "Aggressive predator Pals roam the world."),
    b("bExistPlayerAfterLogout", "False", G::Players, "Characters stay after logout",
        "Logged-out players sleep where they logged off."),
    b("bAllowEnhanceStat_Health", "True", G::Players, "Stat points: Health",
        "Players may spend stat points on max HP."),
    b("bAllowEnhanceStat_Attack", "True", G::Players, "Stat points: Attack",
        "Players may spend stat points on attack."),
    b("bAllowEnhanceStat_Stamina", "True", G::Players, "Stat points: Stamina",
        "Players may spend stat points on stamina."),
    b("bAllowEnhanceStat_Weight", "True", G::Players, "Stat points: Carry weight",
        "Players may spend stat points on carry weight."),
    b("bAllowEnhanceStat_WorkSpeed", "True", G::Players, "Stat points: Work speed",
        "Players may spend stat points on work speed."),
    b("bIsMultiplay", "False", G::Advanced, "Multiplayer flag", "Set by the game. Leave it as is."),
    s("ServerName", K::Str, "\"Default Palworld Server\"", G::Server, "Server name",
        "Shown in the server browser and the in-game list."),
    s("ServerDescription", K::Str, "\"\"", G::Server, "Server description",
        "Shown under the name in the server browser."),
    s("AdminPassword", K::Str, "\"\"", G::Access, "Admin password",
        "Unlocks admin commands and the REST API. The panel generates one.").secret(),
    s("ServerPassword", K::Str, "\"\"", G::Access, "Join password",
        "Players must enter this to join. Leave blank for a public server.").secret(),
    s("PublicPort", K::Int, "8211", G::Server, "Public port",
        "Port shown in the community server list (not the port the server listens on). Set from the instance's port or its public-port launch option at every start.")
        .range(1.0, 65535.0),
    s("PublicIP", K::Str, "\"\"", G::Server, "Public IP",
        "IP shown in the community server list. Blank lets the game detect it."),
    b("RCONEnabled", "False", G::Network, "RCON", "Legacy remote console. The panel uses the REST API instead."),
    s("RCONPort", K::Int, "25575", G::Network, "RCON port", "TCP port for RCON.").range(1.0, 65535.0),
    b("RESTAPIEnabled", "False", G::Network, "REST API",
        "The panel needs this for players, saves and clean shutdowns, and turns it back on at every start."),
    s("RESTAPIPort", K::Int, "8212", G::Network, "REST API port",
        "TCP port for the REST API. Internal only: never port-forward it.").range(1.0, 65535.0),
    s("Region", K::Str, "\"\"", G::Server, "Region", "Optional region tag for the server list."),
    b("bUseAuth", "True", G::Access, "Authentication",
        "Server-side authentication. The panel keeps it on."),
    s("BanListURL", K::Str, "\"https://b.palworldgame.com/api/banlist.txt\"", G::Access, "Ban list URL",
        "Shared ban list the server downloads. Pocketpair's list by default."),
    b("bShowPlayerList", "False", G::Server, "Player list in the ESC menu",
        "Players can see who is online from the ESC menu."),
    s("ChatPostLimitPerMinute", K::Int, "30", G::Server, "Chat messages per minute",
        "Per-player chat rate limit.").min(1.0).unit("/min"),
    s("CrossplayPlatforms", K::List, "(Steam,Xbox,PS5,Mac)", G::Server, "Allowed platforms",
        "Platforms whose players may join.").choices(PLATFORMS, PLATFORMS),
    b("bAllowClientMod", "True", G::Server, "Allow modded clients",
        "Players running client-side mods may join."),
    s("LogFormatType", K::Enum, "Text", G::Network, "Log format", "Format of the server log.")
        .choices(&["Text", "Json"], &["Text", "JSON"]),
    b("bIsShowJoinLeftMessage", "True", G::Server, "Join and leave messages",
        "Announce players joining and leaving in chat."),
    s("AutoSaveSpan", K::Float, "30.000000", G::Performance, "Auto-save interval",
        "Seconds between world saves.").min(1.0).unit("s"),
    b("bIsUseBackupSaveData", "True", G::Network, "Rolling world backups",
        "Keeps the game's own backups in the world folder. Adds disk load."),
    s("ServerReplicatePawnCullDistance", K::Float, "15000.000000", G::Performance, "Pal sync distance",
        "How far from a player Pals are kept in sync, from 5000 to 15000 cm. Lower saves bandwidth and CPU.")
        .range(5000.0, 15000.0).unit("cm").perf(),
    s("ItemContainerForceMarkDirtyInterval", K::Float, "1.000000", G::Advanced, "Container re-sync interval",
        "Seconds between forced re-syncs while a container is open.").min(0.0).unit("s"),
    s("PlayerDataPalStorageUpdateCheckTickInterval", K::Float, "1.000000", G::Advanced,
        "Pal storage sync check", "Seconds between Pal storage sync checks.").min(0.0).unit("s"),
    s("DenyTechnologyList", K::List, "", G::World, "Disabled technologies",
        "Technology IDs players cannot unlock, for example PALBOX or RepairBench."),
    b("bAllowGlobalPalboxExport", "True", G::Players, "Global Palbox: save Pals",
        "Players may store Pals in the Global Palbox, shared across worlds."),
    b("bAllowGlobalPalboxImport", "False", G::Players, "Global Palbox: bring Pals in",
        "Players may bring Pals from the Global Palbox into this world."),
    b("bEnableAimAssistPad", "True", G::Players, "Aim assist (controller)", "Aim assist for gamepads."),
    b("bEnableAimAssistKeyboard", "False", G::Players, "Aim assist (keyboard and mouse)",
        "Aim assist for keyboard and mouse."),
    b("bEnableVoiceChat", "False", G::Players, "Voice chat", "In-game proximity voice chat."),
    s("VoiceChatMaxVolumeDistance", K::Float, "3000.000000", G::Players, "Voice full-volume distance",
        "Within this distance, voices play at full volume.").min(0.0).unit("cm"),
    s("VoiceChatZeroVolumeDistance", K::Float, "15000.000000", G::Players, "Voice cut-off distance",
        "Beyond this distance, voices are silent.").min(0.0).unit("cm"),
];

pub fn def(key: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.key == key)
}

/// One world setting as the UI renders it.
#[derive(Serialize)]
pub struct SettingView {
    pub key: String,
    pub kind: ValueKind,
    pub group: Group,
    /// Friendly name.
    pub label: &'static str,
    pub description: &'static str,
    /// The default as display text (kept for the CLI).
    pub default: String,
    /// The default in the same typed form as `value`, for "reset".
    pub default_value: Value,
    /// `value` differs from the game's default.
    pub modified: bool,
    pub unit: &'static str,
    /// Raising it costs server performance (official docs).
    pub perf: bool,
    pub secret: bool,
    /// Not in the schema: preserved from the file, editable only as raw text.
    pub unknown: bool,
    /// Offer "reset to default" (false for managed and per-instance keys).
    pub resettable: bool,
    /// Raw value as written in the file ("" when absent → the default).
    pub raw: String,
    pub value: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: Option<&'static [&'static str]>,
    pub choice_labels: Option<&'static [&'static str]>,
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
    /// `RCONEnabled` (off unless the ini says True).
    pub fn rcon_enabled(&self) -> bool {
        self.get("RCONEnabled")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
    pub fn rcon_port(&self) -> u16 {
        self.get("RCONPort")
            .and_then(|v| v.parse().ok())
            .unwrap_or(25575)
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
        // Always `Key=Value`, even when the value is empty: the game writes
        // `DenyTechnologyList=` that way, and a bare `Key` is not valid here.
        let tuple = self
            .entries
            .iter()
            .map(|e| format!("{}={}", e.key, e.raw))
            .collect::<Vec<_>>()
            .join(",");
        text.push_str(&tuple);
        text.push_str(")\n");
        text
    }

    /// Every setting for the UI: schema order first (with file values), then
    /// any file-only keys as raw entries.
    pub fn describe(&self) -> Vec<SettingView> {
        let mut out = Vec::new();
        for defn in DEFS {
            let raw = self.get(defn.key).unwrap_or(defn.default).to_owned();
            let value = parse_typed(defn.key, &raw);
            let default_value = parse_typed(defn.key, defn.default);
            let managed = MANAGED_KEYS.contains(&defn.key) || INSTANCE_SET_KEYS.contains(&defn.key);
            out.push(SettingView {
                key: defn.key.to_owned(),
                kind: defn.kind,
                group: defn.group,
                label: defn.label,
                description: defn.description,
                default: display_default(defn),
                modified: value != default_value,
                default_value,
                unit: defn.unit,
                perf: defn.perf,
                secret: defn.secret,
                unknown: false,
                resettable: !managed && !NO_RESET_KEYS.contains(&defn.key),
                value,
                raw,
                min: defn.min,
                max: defn.max,
                choices: (!defn.choices.is_empty()).then_some(defn.choices),
                choice_labels: (!defn.choice_labels.is_empty()).then_some(defn.choice_labels),
                managed,
            });
        }
        for e in &self.entries {
            if def(&e.key).is_none() {
                out.push(SettingView {
                    key: e.key.clone(),
                    kind: ValueKind::Str,
                    group: Group::Advanced,
                    label: "",
                    description: "Not a setting this panel knows (possibly from an older or newer game version). Kept as is; edit it in Raw INI.",
                    default: String::new(),
                    default_value: Value::Null,
                    modified: false,
                    unit: "",
                    perf: false,
                    secret: false,
                    unknown: true,
                    resettable: false,
                    value: json!(e.raw),
                    raw: e.raw.clone(),
                    min: None,
                    max: None,
                    choices: None,
                    choice_labels: None,
                    managed: false,
                });
            }
        }
        out
    }

    /// Every value in the file that the game would choke on, as readable
    /// messages. One bad value makes the game ignore the WHOLE file, so a
    /// raw save with any of these is refused.
    pub fn problems(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| {
                let defn = def(&e.key)?;
                check_raw(defn, &e.raw)
                    .err()
                    .map(|err| format!("{} ({}): {err}", defn.label, defn.key))
            })
            .collect()
    }
}

/// Validate a value exactly as it appears in the file.
fn check_raw(defn: &Def, raw: &str) -> anyhow::Result<()> {
    let t = raw.trim();
    let value = match defn.kind {
        ValueKind::Bool => {
            anyhow::ensure!(
                t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false"),
                "'{t}' is not True or False"
            );
            return Ok(());
        }
        ValueKind::Int => json!(
            t.parse::<i64>()
                .map_err(|_| anyhow::anyhow!("'{t}' is not a whole number"))?
        ),
        ValueKind::Float => json!(
            t.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| anyhow::anyhow!("'{t}' is not a number"))?
        ),
        ValueKind::Str => {
            if t.starts_with('"') || t.ends_with('"') {
                anyhow::ensure!(
                    t.len() >= 2
                        && t.starts_with('"')
                        && t.ends_with('"')
                        && !t[1..t.len() - 1].contains('"'),
                    "unbalanced quotes"
                );
            } else {
                anyhow::ensure!(
                    !t.contains([',', '(', ')']),
                    "text containing , ( or ) must be in double quotes"
                );
            }
            return Ok(());
        }
        ValueKind::Enum => json!(t),
        ValueKind::List => {
            if t.is_empty() {
                return Ok(());
            }
            anyhow::ensure!(
                t.starts_with('(') && t.ends_with(')'),
                "a list must be written as (A,B,…)"
            );
            json!(ueini::parse_list(t))
        }
    };
    // Range and choice checks are shared with typed writes.
    format_typed(defn, &value).map(|_| ())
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
                .or_else(|| value.as_str()?.trim().parse().ok())
                .context("'value' must be a whole number")?;
            check(v as f64, defn.key)?;
            Ok(v.to_string())
        }
        ValueKind::Float => {
            let v = value
                .as_f64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .filter(|v: &f64| v.is_finite())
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
            let items: Vec<String> = items
                .iter()
                .map(|i| i.trim().trim_matches('"').trim().to_owned())
                .filter(|i| !i.is_empty())
                .collect();
            if !defn.choices.is_empty() {
                if let Some(bad) = items.iter().find(|i| !defn.choices.contains(&i.as_str())) {
                    bail!(
                        "{} accepts only: {} (got '{bad}')",
                        defn.key,
                        defn.choices.join(", ")
                    );
                }
                Ok(ueini::format_list(&items))
            } else if items.is_empty() {
                // The game's own form for an empty list.
                Ok(String::new())
            } else {
                // Free-form IDs (DenyTechnologyList) are written quoted, as in
                // the official example ("PALBOX","RepairBench").
                anyhow::ensure!(
                    items
                        .iter()
                        .all(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')),
                    "{} items must be IDs made of letters, digits and _",
                    defn.key
                );
                Ok(format!(
                    "({})",
                    items
                        .iter()
                        .map(|i| format!("\"{i}\""))
                        .collect::<Vec<_>>()
                        .join(",")
                ))
            }
        }
    }
}

/// Warnings derived from the document + world state, shown on the settings
/// page: `WorldOption.sav` silently overrides every value here.
pub fn warnings(document: &WorldSettings, world_option_present: bool) -> Vec<String> {
    let mut out = Vec::new();
    for p in document.problems() {
        out.push(format!(
            "Invalid value: {p}. The game ignores the whole file while any value is invalid."
        ));
    }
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
    // Both are TCP listeners in the same container: the second one to bind
    // fails, and the game does not say so.
    anyhow::ensure!(
        !document.rcon_enabled() || document.rcon_port() != port,
        "RCONPort and RESTAPIPort are both TCP port {port} inside the container; \
         change one of them in World Settings"
    );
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
        // The game's own defaults.
        assert_eq!(reparsed.get("DeathPenalty"), Some("Item"));
        assert_eq!(reparsed.get("BaseCampWorkerMaxNum"), Some("15"));
        assert!(reparsed.problems().is_empty(), "{:?}", reparsed.problems());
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
        // Multipliers have no invented ceiling (the game accepts them)…
        doc.set_float("ExpRate", 99.0).unwrap();
        assert_eq!(doc.get("ExpRate"), Some("99.000000"));
        // …but never go negative, and documented limits hold.
        assert!(doc.set_float("ExpRate", -1.0).is_err());
        assert!(doc.set_float("FishingDifficultyRate", 1.5).is_err());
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
    fn worker_and_guild_base_caps_follow_the_official_docs() {
        let mut doc = WorldSettings::defaults();
        // The old schema capped workers at 20; the official limit is 50.
        doc.set_int("BaseCampWorkerMaxNum", 50).unwrap();
        assert!(doc.set_int("BaseCampWorkerMaxNum", 51).is_err());
        assert!(doc.set_int("BaseCampWorkerMaxNum", 0).is_err());
        doc.set_int("BaseCampMaxNumInGuild", 10).unwrap();
        assert!(doc.set_int("BaseCampMaxNumInGuild", 11).is_err());
        assert!(
            doc.set_float("ServerReplicatePawnCullDistance", 4000.0)
                .is_err()
        );
        doc.set_float("ServerReplicatePawnCullDistance", 5000.0)
            .unwrap();
    }

    #[test]
    fn every_game_key_is_known_with_its_shipped_default() {
        // Spot checks against DefaultPalWorldSettings.ini v1.0.2.
        for (key, default) in [
            ("PalEggDefaultHatchingTime", "1.000000"),
            ("bIsStartLocationSelectByMap", "False"),
            ("bAllowClientMod", "True"),
            ("ChatPostLimitPerMinute", "30"),
            ("GuildRejoinCooldownMinutes", "0"),
            ("RespawnPenaltyDurationThreshold", "0.000000"),
            (
                "BanListURL",
                "\"https://b.palworldgame.com/api/banlist.txt\"",
            ),
            ("MonsterFarmActionSpeedRate", "1.000000"),
            ("LogFormatType", "Text"),
            ("PhysicsActiveDropItemMaxNum", "-1"),
            ("VoiceChatZeroVolumeDistance", "15000.000000"),
        ] {
            assert_eq!(def(key).map(|d| d.default), Some(default), "{key}");
        }
        // Not a real game key: it was invented by an older schema.
        assert!(def("ServerReplicatePawnCullDistanceInBaseCamp").is_none());
        assert_eq!(DEFS.len(), 121);
        for d in DEFS {
            assert!(
                !d.label.is_empty() && !d.description.is_empty(),
                "{}",
                d.key
            );
            let parsed = WorldSettings::parse(&format!(
                "[{SECTION}]\nOptionSettings=({}={})\n",
                d.key, d.default
            ));
            assert!(
                parsed.problems().is_empty(),
                "{}: {:?}",
                d.key,
                parsed.problems()
            );
        }
    }

    #[test]
    fn lists_render_the_way_the_game_writes_them() {
        let mut doc = WorldSettings::defaults();
        let text = doc.to_ini_text();
        assert!(
            text.contains(",DenyTechnologyList=,"),
            "empty list keeps its '='"
        );
        assert!(!text.contains(",DenyTechnologyList,"));
        doc.set("DenyTechnologyList", &json!(["PALBOX", "RepairBench"]))
            .unwrap();
        assert_eq!(
            doc.get("DenyTechnologyList"),
            Some("(\"PALBOX\",\"RepairBench\")")
        );
        assert_eq!(
            doc.typed("DenyTechnologyList"),
            Some(json!(["PALBOX", "RepairBench"]))
        );
        assert!(doc.set("DenyTechnologyList", &json!(["bad id"])).is_err());
        assert!(
            doc.set("CrossplayPlatforms", &json!(["Steam", "Switch"]))
                .is_err()
        );
        doc.set("CrossplayPlatforms", &json!(["Steam", "PS5"]))
            .unwrap();
        assert_eq!(doc.get("CrossplayPlatforms"), Some("(Steam,PS5)"));
    }

    #[test]
    fn raw_values_the_game_would_reject_are_reported() {
        let text = "[/Script/Pal.PalGameWorldSettings]\nOptionSettings=(ExpRate=fast,bIsPvP=yes,DeathPenalty=Never,BaseCampWorkerMaxNum=80,ServerName=\"ok\",ServerDescription=a,b,CrossplayPlatforms=(Steam,Xbox),Mystery=1)\n";
        let doc = WorldSettings::parse(text);
        let problems = doc.problems();
        for needle in ["ExpRate", "bIsPvP", "DeathPenalty", "BaseCampWorkerMaxNum"] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:?}"
            );
        }
        assert!(
            !problems
                .iter()
                .any(|p| p.contains("ServerName") || p.contains("CrossplayPlatforms"))
        );
        // Unknown keys are not errors; they are shown and preserved.
        assert!(!problems.iter().any(|p| p.contains("Mystery")));
        let view = doc.describe();
        let unknown = view
            .iter()
            .filter(|v| v.unknown)
            .map(|v| v.key.as_str())
            .collect::<Vec<_>>();
        assert!(unknown.contains(&"Mystery"), "{unknown:?}");
        assert!(warnings(&doc, false).iter().any(|w| w.contains("ExpRate")));
    }

    #[test]
    fn describe_marks_modified_values_and_carries_typed_defaults() {
        let mut doc = WorldSettings::defaults();
        doc.set_float("ExpRate", 2.0).unwrap();
        let view = doc.describe();
        let exp = view.iter().find(|v| v.key == "ExpRate").unwrap();
        assert!(exp.modified);
        assert_eq!(exp.default_value, json!(1.0));
        assert_eq!(exp.label, "XP gain");
        let port = view.iter().find(|v| v.key == "PublicPort").unwrap();
        assert!(port.managed && !port.resettable);
        let name = view.iter().find(|v| v.key == "ServerName").unwrap();
        assert!(!name.managed && !name.resettable);
        let pvp = view.iter().find(|v| v.key == "bIsPvP").unwrap();
        assert!(!pvp.modified);
        assert_eq!(pvp.default_value, json!(false));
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
