/** PalDefender Config.json keys, types and defaults from the 1.9.x wiki. */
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
