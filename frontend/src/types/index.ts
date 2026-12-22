export type ServerStatusName = 'stopped' | 'starting' | 'running' | 'restarting' | 'updating' | 'stopping' | 'crashed';

/** The last game-build update run (SteamCMD job run by the panel). */
export interface UpdateReport {
  at: string;
  trigger: 'manual' | 'on_start' | 'install' | 'auto' | string;
  ok: boolean;
  from_build: string | null;
  to_build: string | null;
  /** anonymous · steam_account (saved password) · steam_signin (the
   *  panel's remembered sign-in) · qr · password (one-time) · none */
  login: 'anonymous' | 'steam_account' | 'steam_signin' | 'qr' | 'password' | string;
  error?: string | null;
  hint?: string | null;
  details?: string[];
}

/** The panel-wide Steam sign-in (only Steam's login token is kept). */
export interface SteamSession {
  /** Shown to panel administrators only; null for everyone else. */
  account: string | null;
  saved_at: string;
  via: 'qr' | 'password' | string;
}

/** What a running Steam job waits for from a person. */
export interface SteamPrompt {
  kind: 'qr' | 'code' | 'confirm' | 'password' | string;
  message: string;
  code_kind?: 'authenticator' | 'email' | string;
  /** For `qr`: rows of '0'/'1' modules (1 = dark). */
  qr?: string[];
}

/** A running (or the last) update or sign-in job, as the browser follows it. */
export interface LiveJob {
  kind: 'update' | 'signin' | '';
  running: boolean;
  login: string;
  started_at: string | null;
  finished_at: string | null;
  prompt: SteamPrompt | null;
  lines: string[];
  ok: boolean | null;
  outcome: string | null;
}

export interface UpdateJobStatus {
  status: string;
  live: LiveJob;
  last_update: UpdateReport | null;
  steam_session: SteamSession | null;
  steam_login: boolean;
  /** "Stay signed in" is offered: it replaces the panel's sign-in, so it
   *  needs the global SETTINGS_EDIT permission. */
  can_remember: boolean;
}

/** One instance in the administrators' update overview. */
export interface UpdatesOverviewEntry {
  id: string;
  name: string;
  status: string;
  installed: { build_id: string | null; manifest_id: string | null };
  update_available: boolean;
  updating: boolean;
  last_update: UpdateReport | null;
  policy: UpdatePolicy;
  steam_login: boolean;
  /** This account holds SERVER_MANAGE on the instance. */
  can_update: boolean;
}

export interface UpdatesOverview {
  latest: ServerVersion['latest'];
  instances: UpdatesOverviewEntry[];
  steam_session: SteamSession | null;
}

export interface SteamSessionStatus {
  session: SteamSession | null;
  live: LiveJob;
}

/** Which Steam login an update uses. */
export type UpdateLogin = 'auto' | 'anonymous' | 'account' | 'session' | 'qr' | 'password';

export interface UpdateOptions {
  login?: UpdateLogin;
  username?: string;
  password?: string;
  /** Keep Steam's login token (never the password) for later updates. */
  remember?: boolean;
  guard_code?: string;
}

/** How the panel keeps the game build current (server settings `updates`). */
export interface UpdatePolicy {
  on_start: boolean;
  auto: boolean;
  check_minutes: number;
}

/** `GET /server/version`. */
export interface ServerVersion {
  installed: { build_id: string | null; manifest_id: string | null };
  latest: { ok: boolean; build_id?: string | null; manifest_id?: string | null; error?: string };
  update_available: boolean;
  /** The running server's own version string (e.g. v0.4.12), when it is up. */
  game_version: string | null;
  policy: UpdatePolicy;
  last_update: UpdateReport | null;
  updating: boolean;
  /** A Steam account is configured for updates (otherwise anonymous). */
  steam_login: boolean;
  /** Who is signed in to Steam on this panel, if anyone. */
  steam_session: SteamSession | null;
  ue4ss_version: string;
  image: string;
}

/** The most recent lifecycle action and how it ended. A restart is `running`
 *  from the moment it is accepted until the new server's world is ready. */
export interface ActionState {
  id: string;
  kind: 'start' | 'stop' | 'kill' | 'restart' | 'update' | string;
  state: 'running' | 'done' | 'failed' | string;
  requested_at: number;
  finished_at: number | null;
  message?: string | null;
}

/** Live state of the scheduled restart. */
export interface RestartStatus {
  next_run: string | null;
  last_run: string | null;
  last_result: string | null;
  deferred: boolean;
}

export interface ServerStatus {
  status: ServerStatusName;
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
  action?: ActionState | null;
  restart?: RestartStatus;
  /** The last game-build update run, if any. */
  update?: UpdateReport | null;
  /** Players online right now (null when the game REST API is not answering). */
  players_online?: number | null;
}

export interface ServerActionResponse {
  success: boolean;
  message: string;
  /** Id of the action this request started; follow it in /server/status. */
  action_id?: string | null;
  /** `running` means accepted and still being carried out. */
  state?: string;
  /** Who the action disconnects (null when unknown). */
  players_online?: number | null;
}

/** Scheduled restart: every `every_minutes`, counted on the wall clock of
 *  `timezone` from the local time of day `at` ("every 6 hours from 2 PM"). */
export interface RestartSchedule {
  enabled: boolean;
  every_minutes: number;
  /** 24-hour `HH:MM`. */
  at: string;
  /** IANA zone the time is expressed in. */
  timezone: string;
  /** Minutes before the restart the first in-game warning goes out (0 = off). */
  warn_minutes: number;
  /** Announcement text; `{m}` becomes the minutes remaining. */
  message: string;
  status?: RestartStatus;
}

export interface SupervisorSettings {
  auto_restart: boolean;
  auto_restart_delay: number;
  max_crashes: number;
  stop_timeout: number;
  kill_timeout: number;
  /** The game REST API must keep answering this long before the instance
   *  counts as running (it listens before the world has loaded). */
  ready_settle_seconds: number;
  restart_schedule: RestartSchedule;
  crash_count?: number;
  ready?: boolean;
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
  /** Optional sections the archive carries: `configs`, `whitelist_bans`, `mods`. */
  includes?: string[];
  /** Where the contents came from. */
  source?: 'live' | 'scheduled' | 'native' | 'pre-restore';
  /** `<account>/<world>` for an export of a Palworld backup. */
  world?: string;
  /** The Palworld snapshot an export was made from. */
  native?: string;
  native_name?: string;
  native_created?: string;
}

export type BackupKind = 'auto' | 'manual' | 'safety';

export interface Backup {
  filename: string;
  size_bytes: number;
  modified: string;
  kind: BackupKind;
  meta: BackupMeta | null;
}

/** One of Palworld's own rolling backups, as the game left it on disk. */
export interface NativeBackup {
  /** `<account>/<world>/backup/<…>`; the only handle the native routes take. */
  id: string;
  account: string;
  world: string;
  /** Folder or file name inside `backup/`. */
  name: string;
  /** `world` holds the whole world; `level_only` is a bare Level.sav copy. */
  kind: 'world' | 'level_only';
  created: string;
  bytes: number;
  files: number;
  /** Belongs to the world the server loads. */
  active: boolean;
}

export interface NativeWorld {
  id: string;
  name: string;
  active: boolean;
  count: number;
  bytes: number;
}

export interface NativeBackups {
  /** Whether the game's rolling backups are switched on (bIsUseBackupSaveData). */
  enabled: boolean;
  active_world: string | null;
  total: number;
  worlds: NativeWorld[];
  backups: NativeBackup[];
}

/** Tickable archive sections. Defaults: configs and whitelist/bans on, mods off. */
export interface ExportInclude {
  include_configs: boolean;
  include_whitelist_bans: boolean;
  include_mods: boolean;
}

export const DEFAULT_EXPORT_INCLUDE: ExportInclude = {
  include_configs: true,
  include_whitelist_bans: true,
  include_mods: false,
};

/** What the restore dialog may be confirming. */
export type RestoreTarget =
  | { kind: 'archive'; backup: Backup }
  | { kind: 'native'; backup: NativeBackup };

/** One online player, as the game REST API reports it. */
export interface Player {
  name: string;
  account_name?: string | null;
  player_id?: string | null;
  user_id: string;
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

export type WorldSettingGroup =
  | 'server' | 'access' | 'world' | 'rates' | 'players'
  | 'bases' | 'pvp' | 'performance' | 'network' | 'advanced';

export interface WorldSettingEntry {
  key: string;
  kind: WorldSettingKind;
  group: WorldSettingGroup;
  /** Friendly name ("Pals working per base"). */
  label: string;
  description: string;
  /** The game's default as display text. */
  default: string;
  /** The game's default, typed like `value` (null for unknown keys). */
  default_value: unknown;
  /** The saved value differs from the game's default. */
  modified: boolean;
  /** Unit suffix: ×, h, min, s, cm, days, /min. */
  unit: string;
  /** Raising it costs server performance (official docs). */
  perf: boolean;
  /** Rendered as a password field. */
  secret: boolean;
  /** Not in the schema; preserved from the file, editable as raw text only. */
  unknown: boolean;
  /** Offer "reset to default" (false for managed and per-instance keys). */
  resettable: boolean;
  choice_labels: string[] | null;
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
  /** Position among lines repeating this key (`Paths=` twice); null for the known keys. */
  index: number | null;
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
  /** Name stored in the save itself, when it could be read. */
  name: string | null;
  /** Friendly name given in the panel. */
  label: string | null;
  /** A new world the game creates at the next start; it has no files yet. */
  waiting: boolean;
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
  docker?: {
    image?: string | null;
    extra_mounts?: string[];
    bind_ip?: string | null;
    /** Extra published ports; `container` 0 or absent means the same as `host`. */
    extra_ports?: PortPublish[];
    game_expose?: Exposure;
    query_expose?: Exposure;
    rest?: ServicePort;
    rcon?: ServicePort;
  } | null;
  /** How each port is reachable (exposure, host/container port, address). */
  network?: InstanceNetwork;
  /** Security warnings and port-forward notes (create/update responses only). */
  notices?: Array<{ level: 'danger' | 'info'; text: string }>;
  resources: ResourcePolicy;
  palworld: PalworldConfig;
  access: Array<{ user: string; roles: string[] }>;
  autostart: boolean;
  status: string;
  uptime: number;
  pid: number | null;
  rest_ok?: boolean;
  /** What the signed-in account may do with this instance (server-computed). */
  capabilities?: InstanceCapabilities;
  /** The permissions THIS account holds on this instance (server-computed).
   *  Ownership and access entries grant instance-scoped permissions that the
   *  global role does not list — gate instance UI on these, not on the global list. */
  permissions?: string[];
  /** The PalDefender anti-cheat mod: its page only exists when installed. */
  paldefender?: { installed: boolean; loadable: boolean };
  usage?: { cpu_percent: number; memory_mb: number; disk_mb: number; fps?: number | null; players?: number | null; usage_source: string };
}

export interface InstanceCapabilities {
  /** Start/stop/restart. */
  control: boolean;
  /** Name, ports, launch options, autostart. */
  configure: boolean;
  /** CPU/memory limits and Docker options (panel owner or global INSTANCES_LIMITS). */
  resources: boolean;
  /** Edit the shared-access list. */
  share: boolean;
  delete: boolean;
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
  include_configs?: boolean;
  include_whitelist_bans?: boolean;
  include_mods?: boolean;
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
  'INSTANCES_LIMITS', 'INSTANCES_CONFIGURE',
] as const;

/**
 * Permissions that mean something on a single shared instance. INSTANCES_LIMITS
 * (CPU/memory/Docker) is panel-level only and is never granted per instance.
 */
export const INSTANCE_PERMISSIONS = [
  'CONSOLE_VIEW', 'CONSOLE_SEND',
  'SERVER_VIEW', 'SERVER_MANAGE',
  'PLAYERS_VIEW', 'PLAYERS_KICK', 'PLAYERS_BAN',
  'PROPERTIES_VIEW', 'PROPERTIES_EDIT',
  'MODS_VIEW', 'MODS_MANAGE',
  'BACKUPS_VIEW', 'BACKUPS_CREATE', 'BACKUPS_RESTORE', 'BACKUPS_DELETE',
  'FILES_VIEW', 'FILES_WRITE',
  'INSTANCES_SHARE', 'INSTANCES_DELETE', 'INSTANCES_CONFIGURE',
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
  /** Which tree this listing came from: 'panel' (the panel's own files) or
   * 'game' (the server files, instances/<id>/game = /palworld). */
  root?: string;
  entries: ExplorerEntry[];
  truncated: boolean;
}

/**
 * Who can reach one of an instance's container ports: `internal` = inside
 * Docker only (the panel still uses it through docker exec), `local` =
 * 127.0.0.1 on the host, `public` = the bind IP or every interface.
 */
export type Exposure = 'internal' | 'local' | 'public';

/** The REST API's or RCON's exposure and host-side port. */
export interface ServicePort {
  expose: Exposure;
  /** Host-side port; 0 while internal. */
  host_port: number;
}

export interface NetworkPort {
  expose: Exposure;
  host_port: number;
  /** The port inside the container (REST/RCON: from PalWorldSettings.ini). */
  container_port: number;
  /** Published address: null while internal, `0.0.0.0` for every interface. */
  address: string | null;
  /** RCON only: RCONEnabled in the ini. */
  enabled?: boolean;
}

export interface InstanceNetwork {
  bind_ip: string | null;
  game: NetworkPort;
  query: NetworkPort;
  rest: NetworkPort;
  rcon: NetworkPort;
}

/** One extra port published on an instance's container (RCON, REST, an alias). */
export interface PortPublish {
  host: number;
  container?: number;
  proto?: 'tcp' | 'udp';
}
