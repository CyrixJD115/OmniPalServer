/**
 * Typed calls for the PalDefender endpoints. Every one is instance-scoped:
 * `rawHeaders` adds the X-Instance header of the active instance. The
 * backend answers 404 "not installed" when the mod is absent, so callers
 * only need to handle that one case.
 */
import { API_BASE as BASE, errorDetail, rawHeaders } from '$lib/api/client';


async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    ...init,
    headers: rawHeaders({ 'Content-Type': 'application/json' }, path),
  });
  if (!res.ok) throw new Error(errorDetail(await res.text()));
  return res.json() as Promise<T>;
}

const json = (method: 'POST' | 'PUT', body?: unknown): RequestInit => ({
  method,
  body: JSON.stringify(body ?? {}),
});

export interface PdOverview {
  installed: boolean;
  /** The DLL is there AND its proxy (d3d9/version) is beside it. */
  loadable: boolean;
  proxy_dll: string | null;
  /** PalDefender has written its config (the server ran once). */
  configured: boolean;
  version: string | null;
  rcon_base64: boolean;
  rest: { exists: boolean; enabled: boolean; port: number; tokens: number };
  logs: { main: boolean; restapi: boolean };
  pals: { templates: number; summons: number; rules: number };
  running: boolean;
}

export interface PdToken {
  name: string;
  permissions: string[];
  example: boolean;
}

export interface PdRestStatus {
  exists: boolean;
  enabled: boolean;
  port: number;
  config: Record<string, unknown>;
  tokens: PdToken[];
  restart_required: boolean;
  panel_token: boolean;
}

export interface PdTestReport {
  ok: boolean;
  port: number;
  enabled: boolean;
  token: string | null;
  problem: string | null;
  message: string;
  version: unknown;
}

export interface PdCommand {
  name: string;
  category: string;
  summary: string;
  syntax: string;
  forms: string[][];
  rcon: boolean;
  destructive?: boolean;
  helper?: boolean;
}

export interface PdCatalog {
  rcon: PdRcon;
  running: boolean;
  commands: PdCommand[];
  player_xp: number[];
  choices: Record<string, string[]>;
}

export type CommandRequest = { command: string } | { name: string; args: Record<string, unknown> };
export interface CommandPreview {
  name: string;
  command: string;
  rcon_command: string;
  args?: Record<string, string | { item: string; amount?: string }[]>;
  variant?: number;
  known: boolean;
  destructive: boolean;
  notes: string[];
}

export interface Suggestion { id: string; name: string; x?: number; y?: number }

export interface PdRcon {
  enabled: boolean;
  port: number;
  password_set: boolean;
  base64: boolean;
}

export type PalsKind = 'template' | 'summon' | 'rule';

export interface PalsFile {
  name: string;
  size: number;
  modified: number;
  example: boolean;
  json: Record<string, unknown> | null;
}

/** One known player as PalDefender lists them (online or saved). */
export interface PdPlayer {
  Name?: string;
  IP?: string;
  PlayerUID?: string;
  UserId?: string;
  GuildName?: string;
  GuildUUID?: string;
  Status?: string;
  WorldLocation?: { x?: number; y?: number; z?: number };
  MapLocation?: { x?: number; y?: number; z?: number };
}

/** Every permission the wiki documents for tokens; `REST.*` covers all. */
export const PD_PERMISSIONS = [
  'REST.*',
  'REST.Players.Read', 'REST.Player.Read', 'REST.Pals.Read', 'REST.Items.Read', 'REST.Techs.Read',
  'REST.Progression.Read', 'REST.Guilds.Read', 'REST.Guild.Read', 'REST.Banlist.Read', 'REST.Version.Read',
  'REST.Items.Give', 'REST.Pals.Give', 'REST.PalTemplates.Give', 'REST.PalEggs.Give', 'REST.Progression.Give',
  'REST.Summon.Pal', 'REST.Summon.NPC', 'REST.Techs.Learn', 'REST.Techs.Forget', 'REST.Base.Delete',
  'REST.Punishments.Ban', 'REST.Punishments.Unban', 'REST.Punishments.BanIP', 'REST.Punishments.UnbanIP',
  'REST.Punishments.Kick',
  'REST.Messages.Broadcast', 'REST.Messages.Alert',
  'REST.Messages.Send.PlayerChat', 'REST.Messages.Send.GlobalChat', 'REST.Messages.Send.GuildChat',
  'REST.Messages.Send.Log.Normal', 'REST.Messages.Send.Log.Important', 'REST.Messages.Send.Log.VeryImportant',
  'REST.Reload.Config',
];

/** Message types of `SendPlayerMessage` (which token permission each one
 *  needs is not documented; one of the six `REST.Messages.Send.*`). */
export const PD_SEND_TYPES = [
  'PlayerChat', 'PlayerGlobalChat', 'PlayerGuildChat',
  'PlayerLogNormal', 'PlayerLogImportant', 'PlayerLogVeryImportant',
];

export const pd = {
  overview: () => request<PdOverview>('/paldefender'),
  rest: () => request<PdRestStatus>('/paldefender/rest'),
  saveRest: (body: { enabled?: boolean; port?: number }) =>
    request<{ message: string; enabled: boolean; port: number }>('/paldefender/rest', json('PUT', body)),
  createToken: (body: { name?: string; permissions?: string | string[] }) =>
    request<{ message: string; token: PdToken & { token: string } }>('/paldefender/rest/tokens', json('POST', body)),
  deleteToken: (name: string) =>
    request<{ message: string }>(`/paldefender/rest/tokens/${encodeURIComponent(name)}`, { method: 'DELETE' }),
  testRest: () => request<PdTestReport>('/paldefender/rest/test', json('POST')),

  config: () => request<{ exists: boolean; config: Record<string, unknown> | null; running: boolean }>('/paldefender/config'),
  saveConfig: (values: Record<string, unknown>) =>
    request<{ message: string; changed: string[]; config: Record<string, unknown> }>('/paldefender/config', json('PUT', { values })),
  banlist: () => request<{ exists: boolean; banlist: Record<string, unknown> | null }>('/paldefender/banlist'),

  pals: (kind: PalsKind) => request<{ files: PalsFile[] }>(`/paldefender/pals/${kind}`),
  savePal: (kind: PalsKind, name: string, content: string) =>
    request<{ message: string }>(`/paldefender/pals/${kind}/${encodeURIComponent(name)}`, json('PUT', { content })),
  deletePal: (kind: PalsKind, name: string) =>
    request<{ message: string }>(`/paldefender/pals/${kind}/${encodeURIComponent(name)}`, { method: 'DELETE' }),

  commands: () => request<PdCatalog>('/paldefender/commands'),
  search: (kind: string, q: string) =>
    request<{ results: Suggestion[] }>(`/paldefender/catalog?${new URLSearchParams({ kind, q, limit: '16' })}`),
  preview: (body: CommandRequest) => request<CommandPreview>('/paldefender/command/preview', json('POST', body)),
  runCommand: (body: CommandRequest, confirm = false) =>
    request<{ command: string; rcon_command: string; output: string; data: unknown; success: boolean; error?: { code: string; message: string } }>('/paldefender/command', json('POST', { ...body, confirm })),
  enableRcon: () => request<{ message: string }>('/paldefender/rcon/enable', json('POST')),

  /** The proxy: relays to the mod's `/v1/pdapi/<route>`. Route names are
   *  case-sensitive (`Broadcast`, `Alert`, `SendPlayerMessage`, `ReloadConfig`). */
  call: <T>(method: 'GET' | 'POST', route: string, body?: unknown) =>
    request<T>(`/server/rest/pdapi/${route}`, { method, ...(method === 'POST' ? { body: JSON.stringify(body ?? {}) } : {}) }),
};

/** Where PalDefender writes its logs, relative to the server's game tree. */
export const PD_LOG_DIRS = {
  main: 'Pal/Binaries/Win64/PalDefender/Logs',
  restapi: 'Pal/Binaries/Win64/PalDefender/Logs/RESTAPI',
} as const;

export function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1048576) return `${(n / 1024).toFixed(1)} KiB`;
  return `${(n / 1048576).toFixed(1)} MiB`;
}
