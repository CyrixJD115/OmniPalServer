export interface ServerStatus {
  status: 'stopped' | 'starting' | 'running' | 'stopping' | 'crashed';
  /** PID of the panel's docker-logs reader (not the game process). */
  pid: number | null;
  uptime: number;
  /** Installed Palworld build id from the Steam manifest. */
  build_id: string | null;
  container: string;
  rest_ok?: boolean;
  crash_count: number;
  auto_restart: boolean;
  limits?: { memory_mb: number | null; cpus: number | null };
}

export interface ServerActionResponse {
  success: boolean;
  message: string;
}

export interface ConsoleLine {
  text: string;
  level: 'info' | 'warn' | 'error' | 'debug' | 'local';
  timestamp: number;
  sequence?: number;
  stream_id?: string;
  source?: 'stdout' | 'stderr' | 'panel';
  continued?: boolean;
}

export interface ErrorStat {
  signature: string;
  count: number;
  first_seen: number;
  last_seen: number;
}

export interface Metrics {
  timestamp: number;
  status: string;
  cpu_percent: number;
  memory_mb: number;
  memory_percent: number;
  /** Game-reported server FPS (null while stopped / before REST answers). */
  fps: number | null;
  players: number | null;
  max_players?: number | null;
  frame_time_ms?: number | null;
  server_uptime?: number | null;
  version?: string | null;
  disk_mb?: number;
  usage_source?: string;
  limits?: { memory_mb: number | null; cpus: number | null; enforcement: string };
}

export interface BackupMeta {
  tag: string;
  created_at: string;
  duration_ms: number;
  /** Taken while the server ran (REST save first). */
  live: boolean;
  files: number;
  bytes: number;
  size_bytes: number;
  compression: string;
  verified: boolean | null;
  verified_at?: string;
  build_id: string | null;
}

export interface Backup {
  filename: string;
  size_bytes: number;
  modified: string;
  kind: 'auto' | 'manual';
  meta: BackupMeta | null;
}

/** One online player, as the game REST API reports it. */
export interface Player {
  name: string;
  account_name?: string | null;
  playerId?: string | null;
  userId: string;
  ip?: string | null;
  ping?: number | null;
  level?: number | null;
  steam_id64?: number | null;
  loading?: boolean;
}

/** Persistent join/leave history record (players.json). */
export interface PlayerRecord {
  key: string;
  name: string;
  user_id: string | null;
  player_id: string | null;
  account_name?: string | null;
  level?: number | null;
  last_ip?: string | null;
  first_seen: number;
  last_seen: number;
  sessions: number;
  playtime_secs: number;
  online_since: number | null;
  whitelisted: boolean;
  banned: boolean;
}

export interface WhitelistEntry {
  userid?: string | null;
  name?: string | null;
  added_at: string;
  added_by: string;
}

export interface WhitelistDoc {
  enabled: boolean;
  message: string;
  entries: WhitelistEntry[];
}

export interface BanEntry {
  userid: string;
  name?: string | null;
  reason?: string | null;
  banned_at: string;
  banned_by: string;
}

export type WorldSettingKind = 'bool' | 'int' | 'float' | 'str' | 'enum' | 'list';

export interface WorldSettingEntry {
  key: string;
  kind: WorldSettingKind;
  group: 'server' | 'access' | 'world' | 'rates' | 'players' | 'pvp' | 'network';
  description: string;
  default: string;
  /** Raw value as written in the file ("" → the default applies). */
  raw: string;
  value: unknown;
  min: number | null;
  max: number | null;
  choices: string[] | null;
  /** Re-pinned by the panel on every start (RESTAPIEnabled, bUseAuth). */
  managed: boolean;
}

export type EngineKind = 'bool' | 'int' | 'float' | 'raw';

export interface EngineEntry {
  section: string;
  key: string;
  kind: EngineKind;
  value: unknown;
  raw: string;
  default: string | null;
  min: number | null;
  max: number | null;
  description: string;
}

export interface Ue4ssMod {
  name: string;
  enabled: boolean;
  listed: boolean;
  /** Listed in mods.txt but the folder is gone. */
  orphan?: boolean;
  has_scripts: boolean;
  has_enabled_txt: boolean;
  size_bytes: number;
  modified: number;
  order: number | null;
}

export type LogicMod = { name: string; size_bytes: number; modified: number | null };
export type NativeMod = { name: string; is_dir?: boolean; size_bytes: number; modified: number | null };

export interface SavePlayerFact {
  file: string;
  name: string | null;
  level: number | null;
}

export interface SaveWorld {
  id: string;
  group: string;
  name: string | null;
  /** WorldOption.sav present — overrides PalWorldSettings.ini in-game. */
  has_world_option: boolean;
  player_files: number;
  players: SavePlayerFact[];
  backup_bytes: number;
  size_bytes: number;
  modified: number;
}

// --- Panel / instance types ---

export interface ApiKeyRecord {
  id: string;
  user: string;
  name: string;
  scope: 'full' | 'read_only';
  prefix: string;
  created_at: string;
  last_used: string;
  last_ip: string;
  expires_at: string;
  expired: boolean;
}

export interface ResourcePolicy {
  memory_mb: number | null;
  cpus: number | null;
}

export interface LaunchFlags {
  multithreading: boolean;
  worker_threads: number | null;
  community: boolean;
  public_ip: string | null;
  public_port: number | null;
  extra_args: string[];
}

export interface PalworldConfig {
  timezone: string;
  query_port: number;
  flags: LaunchFlags;
  enable_ue4ss: boolean;
  ue4ss_version: string;
  ue4ss_force_update: boolean;
  log_filter: boolean;
  log_format: string;
  discord_webhook_url: string | null;
  steam_configured?: boolean;
}

export interface Instance {
  id: string;
  name: string;
  owner: string;
  created_at: string;
  /** Game (UDP) port; also pinned as PublicPort in PalWorldSettings.ini. */
  port: number;
  query_port: number;
  docker?: { image?: string | null; extra_mounts?: string[]; bind_ip?: string | null } | null;
  resources: ResourcePolicy;
  palworld: PalworldConfig;
  access: Array<{ user: string; roles: string[] }>;
  autostart: boolean;
  status: string;
  uptime: number;
  pid: number | null;
  rest_ok?: boolean;
  usage?: { cpu_percent: number; memory_mb: number; disk_mb: number; fps?: number | null; players?: number | null; usage_source: string };
}

export interface DeployCapabilities {
  docker: string | null;
  platform: string;
}

export interface HostInfo {
  memory_total_mb: number;
  memory_used_mb: number;
  memory_percent: number;
  cpu_count: number;
  load_1: number;
  disk_total_mb?: number;
  disk_used_mb?: number;
  disk_percent?: number;
  capabilities: DeployCapabilities;
  docker?: string | null;
  allocated: { memory_mb: number; cpus: number; instances: number };
  reserve_mb: number;
  overcommit: {
    memory_exceeded: boolean;
    memory_warning: string | null;
    cpu_exceeded: boolean;
    cpu_warning: string | null;
  };
}

// --- Backup types ---

export interface CommandEntry {
  type: 'command' | 'wait' | 'comment' | 'announce';
  value: string | number;
}

export interface PrePostConfig {
  before: CommandEntry[];
  after: CommandEntry[];
}

export interface BackupSettings {
  manual: Record<string, unknown>;
  auto: Record<string, unknown>;
  pre_post: PrePostConfig;
}

export interface BackupEvent {
  type: string;
  phase?: string;
  message?: string;
  percent?: number;
  stream?: string;
  line?: string;
  success?: boolean;
  filename?: string | null;
  active?: boolean;
}

export interface SchedulerConfig {
  enabled: boolean;
  interval_minutes?: number;
  keep_count?: number;
  keep_days?: number;
  trash_days?: number;
  skip_if_idle?: boolean;
  verify?: boolean;
  compression?: 'deflate' | 'store';
  save_first?: boolean;
  status?: { last_run: string | null; next_run: string | null; last_result: string | null; deferred: boolean };
}

export interface UserInfo {
  username: string;
  display_name: string;
  role: string;
  roles: string[];
  created_at: string;
}

// --- Permissions ---

export const ALL_PERMISSIONS = [
  'CONSOLE_VIEW', 'CONSOLE_SEND',
  'SERVER_VIEW', 'SERVER_MANAGE',
  'PLAYERS_VIEW', 'PLAYERS_KICK', 'PLAYERS_BAN',
  'PROPERTIES_VIEW', 'PROPERTIES_EDIT',
  'MODS_VIEW', 'MODS_MANAGE',
  'BACKUPS_VIEW', 'BACKUPS_CREATE', 'BACKUPS_RESTORE', 'BACKUPS_DELETE',
  'USERS_VIEW', 'USERS_CREATE', 'USERS_EDIT', 'USERS_DELETE',
  'ROLES_MANAGE',
  'FILES_VIEW', 'FILES_WRITE',
  'AUDIT_VIEW',
  'SETTINGS_VIEW', 'SETTINGS_EDIT',
  'INSTANCES_CREATE', 'INSTANCES_VIEW_ALL', 'INSTANCES_SHARE', 'INSTANCES_DELETE',
  'INSTANCES_LIMITS',
] as const;

/** Permissions that mean something on a single shared instance. */
export const INSTANCE_PERMISSIONS = [
  'CONSOLE_VIEW', 'CONSOLE_SEND',
  'SERVER_VIEW', 'SERVER_MANAGE',
  'PLAYERS_VIEW', 'PLAYERS_KICK', 'PLAYERS_BAN',
  'PROPERTIES_VIEW', 'PROPERTIES_EDIT',
  'MODS_VIEW', 'MODS_MANAGE',
  'BACKUPS_VIEW', 'BACKUPS_CREATE', 'BACKUPS_RESTORE', 'BACKUPS_DELETE',
  'FILES_VIEW', 'FILES_WRITE',
  'INSTANCES_SHARE', 'INSTANCES_DELETE', 'INSTANCES_LIMITS',
] as const;

export type Permission = typeof ALL_PERMISSIONS[number];

export interface RoleInfo {
  name: string;
  display_name: string;
  description: string;
  color: string;
  permissions: string[];
  position: number;
  is_default: boolean;
  builtin: boolean;
  grants_owner: boolean;
  user_count: number;
  created_at: string;
}

export interface AccessEntry {
  user: string;
  roles: string[];
}

/** One entry of an explorer directory listing (symlinks are inert files). */
export interface ExplorerEntry {
  name: string;
  is_dir: boolean;
  size: number;
  modified: number;
}

export interface FolderEntry {
  name: string;
  path: string;
}

export interface ExplorerListing {
  path: string;
  entries: ExplorerEntry[];
  truncated: boolean;
}
