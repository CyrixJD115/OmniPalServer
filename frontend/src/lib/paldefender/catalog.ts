/**
 * PalDefender's admin commands, exactly as its wiki lists them (78
 * commands in 10 sections), and the keys of its `Config.json` with their
 * types, defaults and meaning.
 *
 * Generated from the wiki's command table and `Config.json` reference
 * (docs/en/Commands and docs/en/FileTypes/Config.md, PalDefender 1.9.x).
 * The panel sends commands over RCON, which has no player character: a
 * target player or coordinates must always be passed explicitly.
 *
 * Nothing here is a guess about behaviour the wiki does not describe — when
 * a command's effect is undocumented the summary says so.
 */

export interface PdCommand {
  name: string;
  /** The wiki's syntax line, verbatim. */
  syntax: string;
  /** Argument labels in order, as written (`UserId`, `Amount=1`, …). */
  args: string[];
  category: string;
  /** The wiki lists RCON for this command (the others are chat-only). */
  rcon: boolean;
  /** Several alternative forms: typed free-hand rather than field by field. */
  multi: boolean;
  summary: string;
}

export const PD_COMMANDS: PdCommand[] = [
  { name: "/getrconcmds", syntax: "/getrconcmds", args: [], category: "RCON only", rcon: true, multi: false, summary: "Lists every RCON-usable command with its required arg count" },
  { name: "/version", syntax: "/version", args: [], category: "Server Management", rcon: true, multi: false, summary: "Shows Palworld game version and PalDefender version; RCON returns JSON" },
  { name: "/reloadcfg", syntax: "/reloadcfg", args: [], category: "Server Management", rcon: true, multi: false, summary: "Reloads Config.json, WhiteList.json, and PalDefender ban data" },
  { name: "/addadminip", syntax: "/addadminip <IP>", args: ["IP"], category: "Server Management", rcon: true, multi: false, summary: "Adds an IP address to admin whitelist" },
  { name: "/setadmin", syntax: "/setadmin <UserId>", args: ["UserId"], category: "Server Management", rcon: true, multi: false, summary: "Temporarily grants/revokes admin from a player" },
  { name: "/pgbroadcast", syntax: "/pgbroadcast <Message>", args: ["Message"], category: "Server Management", rcon: true, multi: false, summary: "Send a message to all players in the server" },
  { name: "/adminlogin", syntax: "/adminlogin <password>", args: ["password"], category: "Server Management", rcon: false, multi: false, summary: "Logs you into admin mode" },
  { name: "/adminlogout", syntax: "/adminlogout", args: [], category: "Server Management", rcon: false, multi: false, summary: "Logs you out of admin mode" },
  { name: "/iwantplayerlist", syntax: "/iwantplayerlist", args: [], category: "Server Management", rcon: true, multi: false, summary: "Enables in-game player list overlay (ESC) showing every player's UserId and Player UID" },
  { name: "/getpos", syntax: "/getpos [UserId]", args: ["UserId"], category: "Server Management", rcon: true, multi: false, summary: "Gets your current position in the world; with [UserId], that player's position" },
  { name: "/settime", syntax: "/settime <hour>", args: ["hour"], category: "Server Management", rcon: true, multi: false, summary: "Changes the time in Palworld. Hour can have following values: 0 to 23, day and night." },
  { name: "/togglepvp", syntax: "/togglepvp", args: [], category: "Server Management", rcon: false, multi: false, summary: "Toggles server PvP on or off for the current running session" },
  { name: "/alert", syntax: "/alert <message>", args: ["message"], category: "Server Management", rcon: true, multi: false, summary: "Sends an alert message to all players on the server (\"usually displayed prominently on their screens\")" },
  { name: "/send", syntax: "/send <type> <UserId> <Message>", args: ["type", "UserId", "Message"], category: "Server Management", rcon: true, multi: false, summary: "Send a message or log message to a specific player" },
  { name: "/resetoilrig", syntax: "/resetoilrig <lv30\\|lv55\\|lv60\\|all>", args: ["lv30\\|lv55\\|lv60\\|all"], category: "Server Management", rcon: false, multi: false, summary: "Resets the selected Oil Rig or every currently managed Oil Rig" },
  { name: "/setting", syntax: "/setting list [filter]` or `/setting <setting_name> <get\\|set\\|add\\|sub> [value]", args: ["filter", "setting_name", "get\\|set\\|add\\|sub", "value"], category: "Server Management", rcon: true, multi: false, summary: "Inspects or changes supported live UPalGameSetting values (experimental)" },
  { name: "/resetbosstower", syntax: "/resetbosstower <BossType\\|all>", args: ["BossType\\|all"], category: "Server Management", rcon: true, multi: false, summary: "Debug-build-only; resets one boss-tower instance or all resettable boss towers. Not in public Release builds" },
  { name: "/showbosses", syntax: "/showbosses", args: [], category: "Server Management", rcon: true, multi: false, summary: "Debug-build-only; writes boss static info to PalDefender/Logs/BossInfo.json. Not in public Release builds" },
  { name: "/findbases / /findunusedbases", syntax: "/findbases [empty\\|inactive\\|unused\\|all] [days=N] [builds<=N]`; interactive: `/findbases visit [filters]`, `/findbases next`, `/findbases kill [next]", args: ["empty\\|inactive\\|unused\\|all", "days=N", "builds<=N", "filters", "next"], category: "Base Management", rcon: true, multi: false, summary: "Scans for empty, inactive, or otherwise unused bases; interactive visit/next/kill review queue" },
  { name: "/getnearestbase", syntax: "/getnearestbase [X] [Y] [Z]", args: ["X", "Y", "Z"], category: "Base Management", rcon: true, multi: false, summary: "Tells you the guild name which owns the base nearest to your character" },
  { name: "/gotonearestbase", syntax: "/gotonearestbase [X] [Y] [Z]", args: ["X", "Y", "Z"], category: "Base Management", rcon: false, multi: false, summary: "Teleports you to the nearest base of the location" },
  { name: "/killnearestbase", syntax: "/killnearestbase [X] [Y] [Z]", args: ["X", "Y", "Z"], category: "Base Management", rcon: true, multi: false, summary: "Destroys the nearest base (**Use with caution!**)" },
  { name: "/kick", syntax: "/kick <UserId> [Reason=\"Kicked by Admin.\"]", args: ["UserId", "Reason=\"Kicked by Admin.\""], category: "Player Management", rcon: true, multi: false, summary: "Kicks a player from the server" },
  { name: "/ban", syntax: "/ban <UserId> [Reason=\"Banned by Admin.\"]", args: ["UserId", "Reason=\"Banned by Admin.\""], category: "Player Management", rcon: true, multi: false, summary: "Bans and kicks a player from the server" },
  { name: "/ipban", syntax: "/ipban <UserId> [Reason=\"Banned by Admin.\"]", args: ["UserId", "Reason=\"Banned by Admin.\""], category: "Player Management", rcon: true, multi: false, summary: "Bans a player's IP address and then kicks them from the server" },
  { name: "/banip", syntax: "/banip <IP>", args: ["IP"], category: "Player Management", rcon: true, multi: false, summary: "Bans an IP address from the server" },
  { name: "/unbanip", syntax: "/unbanip <IP>", args: ["IP"], category: "Player Management", rcon: true, multi: false, summary: "Removes an IP address from the banlist" },
  { name: "/unban", syntax: "/unban <UserId> [Reason=\"Unbanned by admin.\"]", args: ["UserId", "Reason=\"Unbanned by admin.\""], category: "Player Management", rcon: true, multi: false, summary: "Removes a UserId from the PalDefender ban list" },
  { name: "/getip", syntax: "/getip <UserId>", args: ["UserId"], category: "Player Management", rcon: true, multi: false, summary: "Shows you the IP address of a player" },
  { name: "/whitelist_add", syntax: "/whitelist_add <UserId>", args: ["UserId"], category: "Player Management", rcon: true, multi: false, summary: "Adds a UserId to the whitelist" },
  { name: "/whitelist_remove", syntax: "/whitelist_remove <UserId>", args: ["UserId"], category: "Player Management", rcon: true, multi: false, summary: "Removes a UserId from the whitelist" },
  { name: "/whitelist_get", syntax: "/whitelist_get", args: [], category: "Player Management", rcon: true, multi: false, summary: "Shows the full list of the whitelisted players" },
  { name: "/imcheater", syntax: "/imcheater", args: [], category: "Player Management", rcon: false, multi: false, summary: "Use this to test how your server responds to a cheater" },
  { name: "/spectate", syntax: "/spectate", args: [], category: "Player Management", rcon: false, multi: false, summary: "Turns spectate mode on" },
  { name: "/tp", syntax: "/tp <UserId>` \u00b7 `/tp <UserId1> <UserId2>` \u00b7 `/tp <X> <Y>` \u00b7 `/tp <X> <Y> <Z>` \u00b7 `/tp <UserId> <X> <Y>` \u00b7 `/tp <UserId> <X> <Y> <Z>` \u00b7 `/tp home` \u00b7 `/tp oilrig` \u00b7 `/tp oilrig:Lv30` \u00b7 `/tp oilrig:Lv55` \u00b7 `/tp oilrig:Lv60", args: ["UserId", "UserId1", "UserId2", "X", "Y", "X", "Y", "Z", "UserId", "X", "Y", "UserId", "X", "Y", "Z"], category: "Player Character", rcon: true, multi: true, summary: "Teleports yourself, or a specified player, to another player, coordinates, the nearest owned base, or an oilrig destination" },
  { name: "/give_exp", syntax: "/give_exp <UserId> <Amount>", args: ["UserId", "Amount"], category: "Player Character", rcon: true, multi: false, summary: "Gives experience points to a player" },
  { name: "/giveme_exp", syntax: "/giveme_exp <Amount>", args: ["Amount"], category: "Player Character", rcon: false, multi: false, summary: "Gives experience points to yourself" },
  { name: "/renameplayer", syntax: "/renameplayer <UserId> <NewName>", args: ["UserId", "NewName"], category: "Player Character", rcon: true, multi: false, summary: "Renames a player's nickname" },
  { name: "/givestats", syntax: "/givestats <UserId> [Count=1]", args: ["UserId", "Count=1"], category: "Player Character", rcon: true, multi: false, summary: "Gives the player one or more Unused Status Points (negative value will subtract). Does not affect points that are already spent." },
  { name: "/givemestats", syntax: "/givemestats [Count=1]", args: ["Count=1"], category: "Player Character", rcon: false, multi: false, summary: "Same as /givestats for yourself" },
  { name: "/godmode", syntax: "/godmode [on/off]", args: ["on/off"], category: "Player Character", rcon: false, multi: false, summary: "Grants invulnerability \u2026" },
  { name: "/admingun", syntax: "/admingun", args: [], category: "Player Character", rcon: false, multi: false, summary: "Gives an active in-game administrator a protected Admin Gun" },
  { name: "/setguildleader", syntax: "/setguildleader <UserId>", args: ["UserId"], category: "Guild Management", rcon: true, multi: false, summary: "Makes target player the leader of his current guild" },
  { name: "/exportguilds", syntax: "/exportguilds", args: [], category: "Guild Management", rcon: true, multi: false, summary: "Dumps every guild of the server into Pal/Binaries/Win64/PalDefender/guildexport.json" },
  { name: "/give", syntax: "/give <UserId> <ItemId> [Amount=1]", args: ["UserId", "ItemId", "Amount=1"], category: "Items", rcon: true, multi: false, summary: "Gives a player an item and if specified how many" },
  { name: "/giveitems", syntax: "/giveitems <UserId> <ItemId>[:<Amount>] ...", args: ["UserId", "ItemId", ":<Amount>"], category: "Items", rcon: true, multi: false, summary: "Gives a player more than 1 item in one command" },
  { name: "/giveme", syntax: "/giveme <ItemId> [Amount=1]", args: ["ItemId", "Amount=1"], category: "Items", rcon: false, multi: false, summary: "Gives yourself an item" },
  { name: "/delitem", syntax: "/delitem <UserId> <ItemId> [Amount=1]", args: ["UserId", "ItemId", "Amount=1"], category: "Items", rcon: true, multi: false, summary: "Deletes an item from a player" },
  { name: "/give_relic", syntax: "/give_relic <UserId> <RelicType> [Amount]", args: ["UserId", "RelicType", "Amount"], category: "Items", rcon: true, multi: false, summary: "Gives the player one or more relic points of the selected type" },
  { name: "/giveme_relic", syntax: "/giveme_relic <RelicType> [Amount]", args: ["RelicType", "Amount"], category: "Items", rcon: false, multi: false, summary: "Gives yourself one or more relic points of the selected type" },
  { name: "/delitems", syntax: "/delitems <UserId> <ItemId>[:<Amount>] ...", args: ["UserId", "ItemId", ":<Amount>"], category: "Items", rcon: true, multi: false, summary: "Deletes more than 1 item from a player in one command" },
  { name: "/clearinv", syntax: "/clearinv <UserId> [Container=items] ...", args: ["UserId", "Container=items"], category: "Items", rcon: true, multi: false, summary: "Clears specified containers from a player's inventory" },
  { name: "/givepal", syntax: "/givepal <UserId> <PalId> [Level=1]", args: ["UserId", "PalId", "Level=1"], category: "Pals", rcon: true, multi: false, summary: "Gives a Pal to a player at the specified level" },
  { name: "/givepal_j", syntax: "/givepal_j <UserID> <PalTemplate>", args: ["UserID", "PalTemplate"], category: "Pals", rcon: true, multi: false, summary: "Gives a player a Pal defined by a PalTemplate file" },
  { name: "/givemepal", syntax: "/givemepal <PalId> [Level=1]", args: ["PalId", "Level=1"], category: "Pals", rcon: false, multi: false, summary: "Gives yourself a Pal at the specified level" },
  { name: "/givemepal_j", syntax: "/givemepal_j <PalTemplate>", args: ["PalTemplate"], category: "Pals", rcon: false, multi: false, summary: "Gives yourself a Pal defined by a PalTemplate file" },
  { name: "/spawnpal", syntax: "/spawnpal <PalID>` \u00b7 `/spawnpal <PalID> [Level]` \u00b7 `/spawnpal <PalID> [x] [y] [z]` \u00b7 `/spawnpal <PalID> [x] [y] [z] [Level]", args: ["PalID", "PalID", "Level", "PalID", "x", "y", "z", "PalID", "x", "y", "z", "Level"], category: "Pals", rcon: true, multi: true, summary: "Spawns a Pal relative or absolute to you. \"All stats, except level, are randomized.\"" },
  { name: "/spawnpal_ex", syntax: "Same as `/spawnpal`.", args: [], category: "Pals", rcon: true, multi: false, summary: "Like /spawnpal but enables damage tracking; no PalTemplate/PalSummon, no rewards" },
  { name: "/spawnnpc", syntax: "/spawnnpc <NPCID\\|CharacterID> [Level=1]` or `/spawnnpc <NPCID\\|CharacterID> <X> <Y> [Z] [Level=1]", args: ["NPCID\\|CharacterID", "Level=1", "NPCID\\|CharacterID", "X", "Y", "Z", "Level=1"], category: "Pals", rcon: true, multi: true, summary: "Spawns an NPC with AI" },
  { name: "/spawnpal_j", syntax: "/spawnpal_j <PalTemplate>` \u00b7 `/spawnpal_j <PalTemplate> [x] [y] [z]", args: ["PalTemplate", "PalTemplate", "x", "y", "z"], category: "Pals", rcon: true, multi: false, summary: "Spawns a Pal from a PalTemplate file" },
  { name: "/spawnpal_ex_j", syntax: "/spawnpal_ex_j <PalTemplate> [x] [y] [z]", args: ["PalTemplate", "x", "y", "z"], category: "Pals", rcon: true, multi: false, summary: "Like /spawnpal_j but enables damage tracking; no PalSummon rewards" },
  { name: "/summon", syntax: "/summon <PalSummon>", args: ["PalSummon"], category: "Pals", rcon: true, multi: false, summary: "Spawns a Pal using the provided PalSummon file" },
  { name: "/giveegg", syntax: "/giveegg <UserId> <EggId> <PalId> [Level]", args: ["UserId", "EggId", "PalId", "Level"], category: "Pals", rcon: true, multi: false, summary: "Gives target user a pal egg with the specific pal inside" },
  { name: "/givemeegg", syntax: "/givemeegg <EggId> <PalId> [Level]", args: ["EggId", "PalId", "Level"], category: "Pals", rcon: false, multi: false, summary: "Gives yourself a pal egg" },
  { name: "/giveegg_j", syntax: "/giveegg_j <EggId> <PalTemplate> [Level]", args: ["EggId", "PalTemplate", "Level"], category: "Pals", rcon: true, multi: false, summary: "Gives a pal egg with a Pal defined by a PalTemplate file (no target UserId in syntax \u2014 see Gaps)" },
  { name: "/givemeegg_j", syntax: "/givemeegg_j <EggId> <PalTemplate> [Level]", args: ["EggId", "PalTemplate", "Level"], category: "Pals", rcon: false, multi: false, summary: "Gives yourself a pal egg with a Pal defined by a PalTemplate file" },
  { name: "/jetragon", syntax: "/jetragon", args: [], category: "Pals", rcon: false, multi: false, summary: "Gives you an Admin-Jetragon Pal" },
  { name: "/catwaifu", syntax: "/catwaifu", args: [], category: "Pals", rcon: false, multi: false, summary: "Gives you an Admin-Cat-Waifu that buffs your character stats" },
  { name: "/exportpals", syntax: "/exportpals [UserId]", args: ["UserId"], category: "Pals", rcon: true, multi: false, summary: "Export every Pal of a player to a PalTemplate file at Pal/Binaries/Win64/PalDefender/pals/exported/<UserId>/" },
  { name: "/deletepals", syntax: "/deletepals <UserId> <PalFilter>", args: ["UserId", "PalFilter"], category: "Pals", rcon: true, multi: false, summary: "Deletes Pals from the specified user using advanced filters" },
  { name: "/learntech", syntax: "/learntech <UserId> <TechID>", args: ["UserId", "TechID"], category: "Research Tree", rcon: true, multi: false, summary: "Lets a player learn a specific technology" },
  { name: "/unlearntech", syntax: "/unlearntech <UserId> <TechID>", args: ["UserId", "TechID"], category: "Research Tree", rcon: true, multi: false, summary: "Makes a player forget a specific technology" },
  { name: "/givetechpoints", syntax: "/givetechpoints <UserId> [Amount=1]", args: ["UserId", "Amount=1"], category: "Research Tree", rcon: true, multi: false, summary: "Gives the target user X technology points" },
  { name: "/givebosstechpoints", syntax: "/givebosstechpoints <UserId> [Amount=1]", args: ["UserId", "Amount=1"], category: "Research Tree", rcon: true, multi: false, summary: "Gives the target user X ancient technology points" },
  { name: "/givemetechpoints", syntax: "/givemetechpoints [Amount=1]", args: ["Amount=1"], category: "Research Tree", rcon: false, multi: false, summary: "Gives yourself X technology points" },
  { name: "/givemebosstechpoints", syntax: "/givemebosstechpoints [Amount=1]", args: ["Amount=1"], category: "Research Tree", rcon: false, multi: false, summary: "Gives yourself X ancient technology points" },
  { name: "/gettechids", syntax: "/gettechids", args: [], category: "Data mining", rcon: true, multi: false, summary: "Returns a list of all available technology IDs. RCON gets JSON output." },
  { name: "/getskinids", syntax: "/getskinids", args: [], category: "Data mining", rcon: true, multi: false, summary: "Returns a list of all available Pal Skin IDs. RCON gets JSON output." },
];

export const PD_CATEGORIES = [...new Set(PD_COMMANDS.map((c) => c.category))];

/** Commands the wiki describes as removing player data for good. */
const DESTRUCTIVE = /^(\/)?(deletepals|clearinv|delitems?|killnearestbase|unlearntech|resetoilrig|resetbosstower)\b/;

export function isDestructive(command: string): boolean {
  return DESTRUCTIVE.test(command.trim());
}

/** Assemble a command from one input per argument; empty inputs are skipped. */
export function buildCommand(command: PdCommand, values: string[]): string {
  const parts = values.map((v) => v.trim()).filter(Boolean);
  return parts.length ? `${command.name} ${parts.join(' ')}` : command.name;
}

export type ConfigKeyType = 'bool' | 'int' | 'float' | 'string' | 'string[]' | 'webhooks';

export interface ConfigKey {
  key: string;
  type: ConfigKeyType;
  /** The wiki's default, as display text. */
  fallback: string;
  description: string;
  /** Generated for compatibility but inactive in current builds. */
  legacy: boolean;
}

export interface ConfigGroup {
  id: string;
  label: string;
  keys: ConfigKey[];
}

/** Every documented `Config.json` key, in the wiki's sections. */
export const CONFIG_GROUPS: ConfigGroup[] = [
  { id: "general_and_enforcement", label: "General and enforcement", keys: [
    { key: "version", type: "string", fallback: "Current version", legacy: false, description: "Config schema/version marker maintained by PalDefender." },
    { key: "MOTD", type: "string[]", fallback: "Three messages", legacy: false, description: "Join messages. Supports {ServerName}, {PlayerName}, {Difficulty}, {DeathPenalty}, {AllowGlobalPalboxExport}, {AllowGlobalPalboxImport}, {IsPvP}, {IsHardcore},\u2026" },
    { key: "exitServerOnStartupFailure", type: "bool", fallback: "true", legacy: false, description: "Stops the server if PalDefender cannot initialize." },
    { key: "preventAdminPasswordInChat", type: "bool", fallback: "true", legacy: false, description: "Blocks the admin password from being sent as chat text." },
    { key: "shouldWarnCheaters", type: "bool", fallback: "true", legacy: false, description: "Warns a player when an automatic detection triggers." },
    { key: "shouldWarnCheatersReason", type: "bool", fallback: "false", legacy: false, description: "Includes the detection reason in that warning." },
    { key: "shouldKickCheaters", type: "bool", fallback: "true", legacy: false, description: "Kicks detected cheaters unless a stronger enabled action applies." },
    { key: "shouldBanCheaters", type: "bool", fallback: "false", legacy: false, description: "Account-bans detected cheaters." },
    { key: "shouldIPBanCheaters", type: "bool", fallback: "false", legacy: false, description: "IP-bans detected cheaters." },
    { key: "blockEmergencyRespawn", type: "bool", fallback: "true", legacy: false, description: "Blocks the Menu \u2192 Emergency Respawn action." },
  ] },
  { id: "rcon_and_logging", label: "RCON and logging", keys: [
    { key: "RCONTimeout", type: "float", fallback: "31.0", legacy: false, description: "Seconds before an inactive RCON connection times out." },
    { key: "RCONbase64", type: "bool", fallback: "false", legacy: false, description: "Enables base64-encoded RCON commands." },
    { key: "logNetworking", type: "bool", fallback: "false", legacy: true, description: "Writes supported network logging. Network logging is disabled in the current public build." },
    { key: "logNetworkingToConsole", type: "bool", fallback: "true", legacy: true, description: "Mirrors network logging to the console when network logging is available." },
    { key: "logChat", type: "bool", fallback: "true", legacy: false, description: "Logs Global, Guild, and Say chat." },
    { key: "logRCON", type: "bool", fallback: "false", legacy: false, description: "Logs RCON commands." },
    { key: "logPlayerUID", type: "bool", fallback: "false", legacy: false, description: "Includes PlayerUID in relevant logs and anti-cheat webhooks." },
    { key: "logPlayerIP", type: "bool", fallback: "true", legacy: false, description: "Includes IP addresses in relevant logs and anti-cheat webhooks." },
    { key: "logPlayerDeaths", type: "bool", fallback: "true", legacy: false, description: "Logs player deaths and kills." },
    { key: "logPlayerLogins", type: "bool", fallback: "true", legacy: false, description: "Logs player joins and leaves." },
    { key: "logPlayerBuildings", type: "bool", fallback: "true", legacy: false, description: "Logs supported build, cancellation, dismantle, and Palbox-move activity." },
    { key: "logPlayerSummons", type: "bool", fallback: "true", legacy: false, description: "Logs player raid-boss summons." },
    { key: "logPlayerCaptures", type: "bool", fallback: "true", legacy: true, description: "Reserved compatibility setting. Capture logging is disabled in 1.9.0 because the available event is unreliable." },
    { key: "logPlayerDamage", type: "bool", fallback: "false", legacy: false, description: "Logs player-originated damage events and their reported native/base damage values to the server console." },
    { key: "BannedCampWorker", type: "string[]", fallback: "Panthalus variants", legacy: false, description: "Character IDs that cannot be assigned at a base." },
    { key: "logHelicopterKills", type: "bool", fallback: "true", legacy: false, description: "Logs combat-helicopter kills." },
    { key: "logCraftings", type: "bool", fallback: "true", legacy: false, description: "Logs player crafting." },
    { key: "logTechUnlocks", type: "bool", fallback: "true", legacy: false, description: "Logs technology unlocks." },
    { key: "logOpenOilrigBoxes", type: "bool", fallback: "true", legacy: false, description: "Logs Oil Rig End Goal Box events." },
    { key: "OilrigGoalBoxLocktime", type: "int", fallback: "300", legacy: false, description: "Seconds the Oil Rig End Goal Box remains locked." },
  ] },
  { id: "discord_webhooks", label: "Discord webhooks", keys: [
    { key: "PalWebhooks.webhookURL_Chat", type: "string", fallback: "", legacy: false, description: "Sends Global and Say chat messages." },
    { key: "PalWebhooks.webhookURL_GuildChat", type: "string", fallback: "", legacy: false, description: "Sends Guild chat messages with the guild name." },
    { key: "PalWebhooks.webhookURL_Commands", type: "string", fallback: "", legacy: false, description: "Sends commands run through in-game chat, including the administrator and full command." },
    { key: "PalWebhooks.webhookURL_Deaths", type: "string", fallback: "", legacy: false, description: "Sends deaths and kills. Requires announcePlayerDeaths or logPlayerDeaths." },
    { key: "PalWebhooks.webhookURL_JoinLeave", type: "string", fallback: "", legacy: false, description: "Sends join/leave events when announceConnections is enabled." },
    { key: "PalWebhooks.webhookURL_Summons", type: "string", fallback: "", legacy: false, description: "Sends player/admin summon announcements and summon damage results." },
    { key: "PalWebhooks.webhookURL_Oilrig", type: "string", fallback: "", legacy: false, description: "Sends Oil Rig boxes and helicopter kills when the matching announce setting is on." },
    { key: "PalWebhooks.webhookURL_AntiCheats", type: "string", fallback: "", legacy: false, description: "Sends automatic and manual-review anti-cheat detections." },
  ] },
  { id: "discord_webhooks", label: "Discord webhooks", keys: [
  ] },
  { id: "administration_chat_and_announcements", label: "Administration, chat, and announcements", keys: [
    { key: "useAdminWhitelist", type: "bool", fallback: "true", legacy: false, description: "Restricts admin login/commands to adminIPs." },
    { key: "adminAutoLogin", type: "bool", fallback: "false", legacy: false, description: "Automatically enables admin mode for a joining whitelisted IP." },
    { key: "adminIPs", type: "string[]", fallback: "127.0.0.1", legacy: false, description: "Exact IPs and supported wildcard entries allowed to administer the server." },
    { key: "bannedChatWords", type: "string[]", fallback: "Common RMT terms", legacy: false, description: "Case-insensitive chat filter terms." },
    { key: "bannedNames", type: "string[]", fallback: "Known abuse names", legacy: false, description: "Player names rejected during login." },
    { key: "allowAdminCheats", type: "bool", fallback: "false", legacy: false, description: "Allows administrators to use commands in adminCheats and bypass selected protections." },
    { key: "allowGodmodeOnehit", type: "bool", fallback: "false", legacy: false, description: "Allows Godmode users to deal one-hit damage." },
    { key: "adminCheats", type: "string[]", fallback: "Generated list", legacy: false, description: "Commands treated as admin cheats when allowAdminCheats is disabled." },
    { key: "announceConnections", type: "bool", fallback: "false", legacy: false, description: "Announces joins/leaves in chat and enables the join/leave webhook source." },
    { key: "dontAnnounceAdminConnections", type: "bool", fallback: "true", legacy: false, description: "Hides administrator joins/leaves from those announcements." },
    { key: "announcePunishments", type: "bool", fallback: "false", legacy: false, description: "Announces automatic cheat kicks/bans." },
    { key: "announcePlayerDeaths", type: "bool", fallback: "false", legacy: false, description: "Announces player deaths in chat." },
    { key: "announceOpenOilrigBoxes", type: "bool", fallback: "false", legacy: false, description: "Announces Oil Rig box events and enables their webhook source." },
    { key: "announceHelicopterKills", type: "bool", fallback: "false", legacy: false, description: "Announces helicopter kills and enables their webhook source." },
    { key: "announcePlayerSummons", type: "bool", fallback: "false", legacy: false, description: "Announces player raid-boss summons." },
    { key: "announceAdminSummons", type: "bool", fallback: "false", legacy: false, description: "Announces Pals spawned through administrative summon features." },
    { key: "announceAdminSummonsKill", type: "bool", fallback: "true", legacy: false, description: "Announces kills/deaths of administratively summoned Pals." },
    { key: "chatBypassWait", type: "bool", fallback: "true", legacy: false, description: "Removes the normal chat wait between messages." },
    { key: "chatMessageMaxLen", type: "int", fallback: "128", legacy: false, description: "Maximum accepted chat-message length." },
    { key: "useWhitelist", type: "bool", fallback: "false", legacy: false, description: "Enables WhiteList.json." },
    { key: "whitelistMessage", type: "string", fallback: "Generated text", legacy: false, description: "Message shown to a rejected non-whitelisted player." },
    { key: "steamidProtection", type: "bool", fallback: "true", legacy: false, description: "Rejects duplicate simultaneous use of a UserId." },
  ] },
  { id: "gameplay_validation", label: "Gameplay validation", keys: [
    { key: "pvpMaxToBuildingDamage", type: "int", fallback: "100", legacy: false, description: "Maximum permitted PvP damage to buildings." },
    { key: "pvpMaxToPalDamage", type: "int", fallback: "1000", legacy: false, description: "Maximum permitted PvP damage to Pals." },
    { key: "pveMaxToPalBanThreshold", type: "int", fallback: "900000", legacy: false, description: "PvE Pal-damage threshold used by cheat detection." },
    { key: "droppedPalPickupRange", type: "int", fallback: "99999", legacy: false, description: "Maximum accepted distance for a dropped-Pal pickup." },
    { key: "treeLimiter", type: "float", fallback: "0.1", legacy: false, description: "Minimum seconds between tree destruction events used to limit foliage bursts." },
    { key: "disableIllegalItemProtection", type: "bool", fallback: "false", legacy: false, description: "Disables invalid/modded item protection." },
    { key: "disableButchering", type: "bool", fallback: "false", legacy: false, description: "Blocks Pal butchering." },
    { key: "disableRenaming", type: "bool", fallback: "false", legacy: false, description: "Blocks player renaming." },
    { key: "disablePalRenaming", type: "bool", fallback: "false", legacy: false, description: "Blocks Pal renaming." },
    { key: "doActionUponIllegalPalStats", type: "bool", fallback: "true", legacy: false, description: "Applies the configured cheat action for impossible Pal stats." },
    { key: "preventUnsupportedWorkbenchRecipes", type: "bool", fallback: "true", legacy: false, description: "Blocks recipes unsupported by the requested workbench." },
    { key: "preventDoctorSurgiExploit", type: "bool", fallback: "true", legacy: false, description: "Detects/blocks the Doctor Surgi exploit." },
    { key: "doActionUponDoctorSurgiExploit", type: "bool", fallback: "true", legacy: false, description: "Applies the configured cheat action for that exploit." },
    { key: "palStatsMaxRank", type: "int", fallback: "-1", legacy: false, description: "Maximum Pal enhancement rank; -1 uses automatic/current game limits." },
    { key: "bannedTechnologies", type: "string[]", fallback: "Empty", legacy: false, description: "Technology IDs blocked from learning and removed when detected." },
  ] },
  { id: "anti_cheat_feature_switches", label: "Anti-cheat feature switches", keys: [
    { key: "antiDupeEnabled", type: "bool", fallback: "true", legacy: true, description: "Compatibility switch for the legacy AntiDupe feature;" },
    { key: "antiDupeBuildRateLimitSeconds", type: "float", fallback: "1.5", legacy: true, description: "Legacy minimum interval between builds; currently inactive." },
    { key: "antiDupeDismantleRateLimitSeconds", type: "float", fallback: "1.5", legacy: true, description: "Legacy minimum interval between dismantles; currently inactive." },
    { key: "antiDupeShowBlockMessage", type: "bool", fallback: "true", legacy: true, description: "Legacy block-message switch; currently inactive." },
    { key: "antiDupeBuildMessage", type: "string", fallback: "Generated text", legacy: true, description: "Legacy build-block message; currently inactive." },
    { key: "antiDupeDismantleMessage", type: "string", fallback: "Generated text", legacy: true, description: "Legacy dismantle-block message; currently inactive." },
    { key: "antiVacuumEnabled", type: "bool", fallback: "true", legacy: false, description: "Enables remote pickup (vacuum) protection." },
    { key: "antiVacuumBlockAutoPickup", type: "bool", fallback: "true", legacy: false, description: "Applies anti-vacuum checks to normal auto-pickups." },
    { key: "antiVacuumBlockRelicObtain", type: "bool", fallback: "true", legacy: false, description: "Applies checks to relic collection." },
    { key: "antiVacuumBlockNoteObtain", type: "bool", fallback: "true", legacy: false, description: "Applies checks to note collection." },
    { key: "antiVacuumBlockEggPickup", type: "bool", fallback: "true", legacy: false, description: "Applies checks to egg pickup." },
    { key: "antiVacuumMaxPickupDistance", type: "float", fallback: "800.0", legacy: false, description: "Maximum permitted pickup distance for protected requests." },
    { key: "antiVacuumShowBlockMessage", type: "bool", fallback: "true", legacy: false, description: "Shows a player-facing message when a pickup is blocked." },
    { key: "antiVacuumBlockMessage", type: "string", fallback: "Generated text", legacy: false, description: "Message shown for a blocked remote pickup." },
    { key: "staminaCheatDetectionEnabled", type: "bool", fallback: "true", legacy: false, description: "Enables suspicious stamina-action detection." },
    { key: "baseCampDupeDetectionEnabled", type: "bool", fallback: "true", legacy: false, description: "Enables base-camp duplication detection." },
    { key: "damageCheatDetectionEnabled", type: "bool", fallback: "true", legacy: false, description: "Enables damage cheat detection." },
    { key: "damageCheatDetectionTolerancePercent", type: "float", fallback: "5.0", legacy: false, description: "Permitted percentage difference between reported native damage and the reconstructed BasePower \u00d7 AttackWithBuff value." },
    { key: "damageCheatDetectionWeaponBasePowerMultiplier", type: "float", fallback: "1.5", legacy: false, description: "Maximum permitted weapon BasePower as a multiplier of the equipped weapon's static AttackValue." },
    { key: "ammoCheatDetectionEnabled", type: "bool", fallback: "true", legacy: false, description: "Enables ammunition/weapon-state cheat detection." },
  ] },
  { id: "legacy_migration_keys_and_removed_keys", label: "Legacy migration keys and removed keys", keys: [
  ] },
];

/** Description and type for one `Config.json` key (null for keys the wiki does not list). */
export function configKey(key: string): ConfigKey | null {
  for (const group of CONFIG_GROUPS) {
    const found = group.keys.find((k) => k.key === key || k.key === `PalWebhooks.${key}`);
    if (found) return found;
  }
  return null;
}
