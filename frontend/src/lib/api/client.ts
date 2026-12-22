import type { ServerStatus, ServerActionResponse, Backup, NativeBackups, ExportInclude, Player, WorldSettingEntry, EngineEntry, Ue4ssMod, LogicMod, NativeMod, SaveWorld, WhitelistDoc, BanEntry, PlayerRecord, Instance, HostInfo, ExplorerListing, ApiKeyRecord, BackupSettings, SchedulerConfig, CommandEntry, ServerVersion, UpdateOptions, UpdateJobStatus, SteamSessionStatus, UpdatesOverview } from '$types/index';

export let API_BASE = '/api/v1';

// Most panels use /api/v1. Only request the public discovery document
// when that prefix failed, before sending any credentials.
export async function discoverApiBase() {
  const res = await fetch('/openapi.json');
  if (!res.ok) return;
  const prefix = (await res.json()).servers?.[0]?.url;
  if (typeof prefix === 'string' && /^(?:\/[a-zA-Z0-9_.-]+)+$/.test(prefix)
      && new URL(prefix, location.origin).pathname === prefix) API_BASE = prefix;
}
let authToken = '';
let activeInstance = '';
// Pages can mount and fetch before the layout finishes booting the instance
// list, so seed the scope from the persisted selection — otherwise the very
// first requests carry no X-Instance header and the backend silently scopes
// them to default.
if (typeof localStorage !== 'undefined') {
  try {
    const raw = localStorage.getItem('omnipal.active-instance');
    const id = raw ? (JSON.parse(raw) as unknown) : null;
    if (typeof id === 'string' && id) activeInstance = id;
  } catch { /* keep unscoped */ }
}

export function setToken(token: string) {
  authToken = token;
  // Reject in-flight token responses from an earlier session too.
  tokenRevision++;
  pendingDownload = undefined;
  downloadToken = '';
  downloadTokenExpiresAt = 0;
}

export function getToken(): string {
  return authToken;
}

// ─── Short-lived download tokens ────────────────────────────────────────────
let downloadToken = '';
let downloadTokenExpiresAt = 0;
let tokenRevision = 0;
let pendingDownload: Promise<string> | undefined;

export async function getDownloadToken(force = false): Promise<string> {
  if (!force && downloadToken && Date.now() < downloadTokenExpiresAt) return downloadToken;
  if (pendingDownload) return pendingDownload;
  const pending = mintDownloadToken(tokenRevision);
  pendingDownload = pending;
  try { return await pending; }
  finally { if (pendingDownload === pending) pendingDownload = undefined; }
}

async function mintDownloadToken(revision: number) {
  const res = await fetch(`${API_BASE}/auth/download-token`, {
    method: 'POST',
    headers: rawHeaders({ 'Content-Type': 'application/json' }, '/auth/download-token'),
  });
  if (!res.ok) throw new Error(`API Error ${res.status}: ${await res.text()}`);
  const body = (await res.json()) as { token: string; expires_in: number };
  if (revision !== tokenRevision) throw new Error('Session changed');
  downloadToken = body.token;
  // Refresh a minute early so in-flight URL builds never use a stale token.
  downloadTokenExpiresAt = Date.now() + Math.max(30, (body.expires_in - 60) * 1000);
  return downloadToken;
}

/** Trigger a browser download of an already-fetched blob under its name. */
export function saveBlob(filename: string, blob: Blob) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

/** Session expired server-side: drop local credentials. */
function handleSessionExpired() {
  setToken('');
  if (typeof localStorage !== 'undefined') {
    localStorage.removeItem('op_token');
    localStorage.removeItem('op_user');
  }
  if (typeof window !== 'undefined' && !window.location.pathname.startsWith('/login')) {
    window.location.assign('/login');
  }
}

/** Panel-level endpoints that must never carry the X-Instance scope. */
function isUnscoped(path: string): boolean {
  return path.startsWith('/auth/') || path === '/settings/panel' || path.startsWith('/instances')
    || path.startsWith('/steam/') || path.startsWith('/updates/');
}

/** Scope every request (and instance-aware WS URLs) to one instance. */
export function setInstance(id: string) {
  activeInstance = id;
}

export function getInstance(): string {
  return activeInstance;
}

/** Headers for raw (non-JSON) fetches: auth + active-instance scoping. */
export function rawHeaders(extra: Record<string, string> = {}, apiPath = ''): Record<string, string> {
  const headers: Record<string, string> = { ...extra };
  if (authToken) headers['Authorization'] = `Bearer ${authToken}`;
  if (activeInstance && !isUnscoped(apiPath)) headers['X-Instance'] = activeInstance;
  return headers;
}

type Method = 'GET' | 'POST' | 'PUT' | 'DELETE';

/** Human message from an API error body. */
export function errorDetail(text: string): string {
  try {
    const body = JSON.parse(text);
    const msg = body?.detail ?? body?.error?.message ?? body?.message;
    if (typeof msg === 'string' && msg) return msg;
  } catch { /* not JSON */ }
  return text;
}

/** Request options that scope one call to `instance` (when given). */
function scoped(instance?: string): RequestInit {
  return instance ? { headers: { 'X-Instance': instance } } : {};
}

async function request<T>(path: string, options: RequestInit = {}): Promise<T> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...(options.headers as Record<string, string>),
  };
  if (authToken) headers['Authorization'] = `Bearer ${authToken}`;
  // A caller may scope one request to another instance (the updates page
  // works on every instance); otherwise the active one.
  if (activeInstance && !isUnscoped(path) && !headers['X-Instance']) headers['X-Instance'] = activeInstance;

  const res = await fetch(`${API_BASE}${path}`, { ...options, headers });

  if (!res.ok) {
    const text = await res.text();
    if (res.status === 401 && authToken && headers.Authorization === `Bearer ${authToken}` && !path.startsWith('/auth/')) {
      handleSessionExpired();
    }
    throw new Error(`API Error ${res.status}: ${errorDetail(text)}`);
  }
  return res.json();
}

export const api = {
  // Auth
  login: (username: string, password: string) =>
    request<{ token: string; user: Record<string, unknown> }>('/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    }),
  getMe: () => request<Record<string, unknown>>('/auth/me'),
  listUsers: () => request<Array<Record<string, unknown>>>('/auth/users'),
  createUser: (data: { username: string; password: string; roles?: string[]; display_name?: string }) =>
    request<Record<string, unknown>>('/auth/users', { method: 'POST', body: JSON.stringify(data) }),
  updateUser: (username: string, data: Record<string, unknown>) =>
    request<Record<string, unknown>>(`/auth/users/${username}`, { method: 'PUT', body: JSON.stringify(data) }),
  deleteUser: (username: string) =>
    request<{ success: boolean }>(`/auth/users/${username}`, { method: 'DELETE' }),
  listAudit: (params: { category?: string; username?: string; action?: string; limit?: number; offset?: number } = {}) => {
    const q = new URLSearchParams();
    if (params.category) q.set('category', params.category);
    if (params.username) q.set('username', params.username);
    if (params.action) q.set('action', params.action);
    q.set('limit', String(params.limit ?? 200));
    if (params.offset) q.set('offset', String(params.offset));
    return request<Array<{ timestamp: string; username: string; action: string; detail: string; category: string; instance: string; ip?: string }>>(`/audit?${q}`);
  },

  // Personal API keys
  listApiKeys: (all = false) => request<ApiKeyRecord[]>(`/auth/api-keys${all ? '?all=1' : ''}`),
  createApiKey: (data: { name: string; scope: 'full' | 'read_only'; expires_days?: number; user?: string }) =>
    request<{ key: string; record: ApiKeyRecord }>('/auth/api-keys', { method: 'POST', body: JSON.stringify(data) }),
  revokeApiKey: (id: string) =>
    request<{ success: boolean; message: string }>(`/auth/api-keys/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  // Instances & host
  listInstances: () => request<Instance[]>('/instances'),
  getInstanceDetail: (id: string) => request<Instance>(`/instances/${encodeURIComponent(id)}`),
  createInstance: (data: {
    name: string; port?: number; memory_mb?: number | null; cpus?: number | null;
    autostart?: boolean; docker?: { image?: string | null; extra_mounts?: string[] } | null;
    palworld?: Record<string, unknown>;
  }) =>
    request<Instance>('/instances', { method: 'POST', body: JSON.stringify(data) }),
  updateInstance: (id: string, data: Record<string, unknown>) =>
    request<Instance>(`/instances/${encodeURIComponent(id)}`, { method: 'PUT', body: JSON.stringify(data) }),
  deleteInstance: (id: string, keepData: boolean) =>
    request<{ success: boolean; message: string }>(
      `/instances/${encodeURIComponent(id)}?confirm=yes${keepData ? '&keep_data=1' : ''}`,
      { method: 'DELETE' },
    ),
  getHost: () => request<HostInfo>('/host'),
  /** Lifecycle action on one specific instance (id in the path, not the
   * active-instance scope). The ONLY form allowed wherever more than one
   * instance is on screen (the instances grid). */
  instanceAction: (id: string, action: 'start' | 'stop' | 'kill' | 'restart' | 'update') =>
    request<ServerActionResponse>(`/instances/${encodeURIComponent(id)}/action`, {
      method: 'POST',
      body: JSON.stringify({ action }),
    }),

  // Server runtime
  getServerStatus: () => request<ServerStatus>('/server/status'),
  /** Lifecycle action on the instance the panel is VIEWING. Reserved for
   * single-instance pages (dashboard, console); the name is deliberately
   * loud — an implicitly scoped start/stop once landed on the wrong
   * instance when the instances grid used it. */
  activeAction: (action: 'start' | 'stop' | 'kill' | 'restart' | 'update') =>
    request<ServerActionResponse>(`/instances/${encodeURIComponent(getInstance() || '')}/action`, {
      method: 'POST',
      body: JSON.stringify({ action }),
    }),
  /** `instance` scopes the call to that instance instead of the active one. */
  serverVersion: (instance?: string) =>
    request<ServerVersion>('/server/version', scoped(instance)),
  /** Stop, update the game build, start. Without options the panel picks
   * the login (saved account, then the Steam sign-in, then anonymous). */
  serverUpdate: (options: UpdateOptions = {}, instance?: string) =>
    request<ServerActionResponse>('/server/update', {
      method: 'POST',
      body: JSON.stringify(options),
      ...scoped(instance),
    }),
  /** The running (or last) update job: log tail, QR code / Steam Guard prompt. */
  updateStatus: (instance?: string) =>
    request<UpdateJobStatus>('/server/update', scoped(instance)),
  updateInput: (code: string, instance?: string) =>
    request<{ success: boolean; message: string }>('/server/update/input', {
      method: 'POST',
      body: JSON.stringify({ code }),
      ...scoped(instance),
    }),
  /** Give up on the running update; the installed build starts. */
  updateAbort: (instance?: string) =>
    request<{ success: boolean; message: string }>('/server/update/abort', {
      method: 'POST',
      ...scoped(instance),
    }),

  // Panel administrators (global SETTINGS_EDIT): every instance's builds,
  // and the panel-wide Steam sign-in (token only, never a password).
  updatesOverview: () => request<UpdatesOverview>('/updates/overview'),
  steamSession: () => request<SteamSessionStatus>('/steam/session'),
  steamSignIn: (body: { method: 'qr' } | { method: 'password'; username: string; password: string }) =>
    request<{ success: boolean; message: string }>('/steam/session', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  steamSignInInput: (code: string) =>
    request<{ success: boolean; message: string }>('/steam/session/input', {
      method: 'POST',
      body: JSON.stringify({ code }),
    }),
  steamSignInCancel: () =>
    request<{ success: boolean; message: string }>('/steam/session/cancel', { method: 'POST' }),
  steamSignOut: () =>
    request<{ success: boolean; message: string }>('/steam/session', { method: 'DELETE' }),

  /** Game REST API proxy: info | players | metrics | settings (GET) or
   * announce | save | shutdown | kick | ban | unban (POST with a body). */
  rest: (api: string, body?: Record<string, unknown>) =>
    body
      ? request<Record<string, unknown>>(`/server/rest/${api}`, { method: 'POST', body: JSON.stringify(body) })
      : request<Record<string, unknown>>(`/server/rest/${api}`),

  // Console (Palworld takes no stdin; the panel exposes announce)
  announce: (message: string) =>
    request<{ success: boolean; message: string }>('/console/announce', {
      method: 'POST',
      body: JSON.stringify({ message }),
    }),
  consoleTail: (lines = 300) => request<{ instance: string; latest: number; events: Array<{ line: string; level: string; timestamp: number; sequence: number }> }>(`/console/tail?lines=${lines}`),

  // Performance
  getMetrics: (history = false, minutes = 60) =>
    request<{ current: Record<string, unknown> | null; history?: Array<[number, number, number, number | null]> }>(
      `/performance/metrics${history ? `?history=1&minutes=${minutes}` : ''}`,
    ),

  // Players
  listPlayers: () =>
    request<{ count: number; players: Player[]; rest_ok: boolean; running?: boolean; error?: string }>('/players/'),
  knownPlayers: () =>
    request<{ players: PlayerRecord[]; whitelist: WhitelistDoc; bans: BanEntry[]; running: boolean }>('/players/known'),
  playerAction: (action: string, target: string, extra: { reason?: string; userid?: string } = {}) =>
    request<{ success: boolean; message: string }>('/players/action', {
      method: 'POST',
      body: JSON.stringify({ action, target, reason: extra.reason ?? '', userid: extra.userid }),
    }),
  listBans: () => request<BanEntry[]>('/players/bans'),
  ban: (userid: string, name?: string, reason?: string) =>
    request<{ success: boolean; message: string }>('/players/bans', {
      method: 'POST',
      body: JSON.stringify({ userid, name, reason: reason ?? '' }),
    }),
  unban: (userid: string) =>
    request<{ success: boolean; message: string }>(`/players/bans/${encodeURIComponent(userid)}`, { method: 'DELETE' }),

  // Whitelist
  getWhitelist: () => request<WhitelistDoc>('/whitelist'),
  updateWhitelist: (data: { enabled?: boolean; message?: string }) =>
    request<{ success: boolean; message: string }>('/whitelist', { method: 'PUT', body: JSON.stringify(data) }),
  addWhitelistEntry: (data: { userid?: string; name?: string }) =>
    request<{ success: boolean; message: string }>('/whitelist/entries', { method: 'POST', body: JSON.stringify(data) }),
  removeWhitelistEntry: (data: { userid?: string; name?: string }) =>
    request<{ success: boolean; message: string }>('/whitelist/entries/delete', { method: 'POST', body: JSON.stringify(data) }),

  // World settings (PalWorldSettings.ini)
  getWorldSettings: () =>
    request<{ exists: boolean; entries: WorldSettingEntry[]; managed_keys: string[]; warnings: string[]; running: boolean; active_world: string | null; active_world_name: string | null }>('/worldsettings'),
  saveWorldSetting: (key: string, value: unknown) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>(`/worldsettings/${encodeURIComponent(key)}`, {
      method: 'PUT',
      body: JSON.stringify({ value }),
    }),
  saveWorldSettings: (values: Record<string, unknown>) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>('/worldsettings', {
      method: 'PUT',
      body: JSON.stringify({ values }),
    }),
  getWorldSettingsRaw: () => fetch(`${API_BASE}/worldsettings/raw`, { headers: rawHeaders() }).then(r => r.text()),
  saveWorldSettingsRaw: (text: string) =>
    request<{ success: boolean; message: string; restart_required?: boolean; warnings?: string[] }>('/worldsettings/raw', {
      method: 'PUT',
      body: JSON.stringify({ text }),
    }),

  // Engine.ini
  getEngine: () =>
    request<{ exists: boolean; entries: EngineEntry[]; raw: string; running: boolean }>('/engine'),
  saveEngineKey: (section: string, key: string, index: number | null, value: unknown) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>('/engine', {
      method: 'PUT',
      body: JSON.stringify({ section, key, index, value }),
    }),
  saveEngineRaw: (text: string) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>('/engine', {
      method: 'PUT',
      body: JSON.stringify({ text }),
    }),

  // Mods
  getMods: () =>
    request<{ ue4ss: { enabled: boolean; version: string; runtime_version: string | null; installed: boolean; mods: Ue4ssMod[] }; logic: LogicMod[]; native: NativeMod[]; proxy_dlls: string[]; running: boolean }>('/mods'),
  enableMod: (name: string, enabled: boolean) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>('/mods/enable', {
      method: 'POST',
      body: JSON.stringify({ name, enabled }),
    }),
  deleteMod: (kind: 'script' | 'logic' | 'native', name: string) =>
    request<{ success: boolean; message: string; restart_required?: boolean }>('/mods/delete', {
      method: 'POST',
      body: JSON.stringify({ kind, name }),
    }),
  uploadMod: (file: File) => {
    // Multipart like every other upload route (the backend streams the
    // `file` field through its own byte cap); FormData sets the boundary.
    const form = new FormData();
    form.append('file', file);
    return fetch(`${API_BASE}/mods/upload`, {
      method: 'POST',
      headers: rawHeaders(undefined, '/mods/upload'),
      body: form,
    }).then(async r => {
      const body = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(body.detail ?? `Upload failed (${r.status})`);
      return body as { success: boolean; message: string; report: { kind: string; files: number; bytes: number }; restart_required?: boolean };
    });
  },

  // Saves
  getSaves: () =>
    request<{ worlds: SaveWorld[]; active: string | null }>('/saves'),
  /** Stop, archive the current world, load this one. Takes as long as the stop does. */
  switchWorld: (id: string, startAfter: boolean) =>
    request<{ success: boolean; message: string }>('/saves/switch', {
      method: 'POST',
      body: JSON.stringify({ id, start_after: startAfter }),
    }),
  createWorld: (name: string, startAfter: boolean) =>
    request<{ success: boolean; message: string }>('/saves/create', {
      method: 'POST',
      body: JSON.stringify({ name, start_after: startAfter }),
    }),
  renameWorld: (id: string, name: string) =>
    request<{ success: boolean; message: string }>(`/saves/${encodeURIComponent(id)}`, {
      method: 'PUT',
      body: JSON.stringify({ name }),
    }),
  /** Adds the world without switching to it. `exists` means the id is taken
   *  and nothing was written; send it again with `replace` to overwrite. */
  importWorld: (file: File, replace = false) => {
    const form = new FormData();
    form.append('file', file);
    return fetch(`${API_BASE}/saves/import${replace ? '?replace=1' : ''}`, {
      method: 'POST',
      headers: rawHeaders(undefined, '/saves/import'),
      body: form,
    }).then(async (r) => {
      const body = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(body?.error?.message ?? body?.detail ?? `HTTP ${r.status}`);
      return body as {
        success: boolean;
        message: string;
        guid: string;
        label: string | null;
        exists?: boolean;
        world_files?: number;
        level_sav_bytes?: number;
      };
    });
  },

  // Panel settings / supervisor settings
  getSettings: () => request<Record<string, unknown>>('/settings/'),
  getPanelSettings: () => request<{ login_enabled: boolean }>('/settings/panel'),
  updatePanelSettings: (data: { login_enabled: boolean; confirm?: true }) =>
    request<{ success: boolean; message: string }>('/settings/panel', {
      method: 'PUT',
      body: JSON.stringify(data),
    }),
  getServerSettings: () => request<Record<string, unknown>>('/settings/server'),
  updateServerSettings: (data: Record<string, unknown>) =>
    request<{ success: boolean; message: string }>('/settings/server', {
      method: 'PUT',
      body: JSON.stringify(data),
    }),

  // Backups
  listBackups: () => request<{ backups: Backup[]; total: number }>('/backups'),
  /** Palworld's own rolling backups, straight from the world's backup/ folder. */
  listNativeBackups: () => request<NativeBackups>('/backups/native'),
  /** Turn one of Palworld's backups into a portable archive. */
  exportNativeBackup: (id: string, opts: { tag?: string; compression?: 'deflate' | 'store'; verify?: boolean; export_folder?: string } & Partial<ExportInclude> = {}) =>
    request<{ success: boolean; filename?: string | null; message: string }>('/backups/native/export', {
      method: 'POST',
      body: JSON.stringify({ id, ...opts }),
    }),
  /** Copy one of Palworld's backups back over its world (stops the server). */
  restoreNativeBackup: (id: string, startAfter = false) =>
    request<{ success: boolean; message: string }>('/backups/native/restore', {
      method: 'POST',
      body: JSON.stringify({ id, start_after: startAfter }),
    }),
  createBackup: (data: { tag?: string; prefix?: string; compression?: 'deflate' | 'store'; dry_run?: boolean; verify?: boolean; save_first?: boolean; export_folder?: string } & Partial<ExportInclude> = {}) =>
    request<{ success: boolean; filename?: string | null; message: string }>('/backups/create', {
      method: 'POST',
      body: JSON.stringify(data),
    }),
  deleteBackup: (filename: string) =>
    request<{ success: boolean }>(`/backups/${encodeURIComponent(filename)}`, { method: 'DELETE' }),
  restoreFromTrash: (filename: string) =>
    request<{ success: boolean }>(`/backups/restore/${encodeURIComponent(filename)}`, { method: 'POST' }),
  listTrash: () => request<Backup[]>('/backups/trash'),
  /** Restore an archive. `extras` decides whether the whitelist/bans and
   *  mod trees it may carry come back too (both default to true). */
  restoreBackup: (filename: string, startAfter = false, extras: { restore_panel?: boolean; restore_mods?: boolean } = {}) =>
    request<{ success: boolean; message: string }>(`/backups/${encodeURIComponent(filename)}/restore`, {
      method: 'POST',
      body: JSON.stringify({ start_after: startAfter, ...extras }),
    }),
  downloadBackup: async (filename: string) => {
    const dt = await getDownloadToken();
    const url = `${API_BASE}/backups/${encodeURIComponent(filename)}/download?dt=${encodeURIComponent(dt)}&instance=${encodeURIComponent(activeInstance || '')}`;
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  },
  verifyBackup: (filename: string) =>
    request<{ ok: boolean; entries?: number; bytes?: number; elapsed_ms?: number; error?: string }>(
      `/backups/${encodeURIComponent(filename)}/verify`, { method: 'POST' }),
  emptyTrash: () =>
    request<{ success: boolean; files: number; bytes: number; message: string }>('/backups/trash', { method: 'DELETE' }),
  getBackupSettings: () => request<BackupSettings>('/backups/settings'),
  updateBackupSettings: (data: Partial<BackupSettings>) =>
    request<{ success: boolean }>('/backups/settings', { method: 'PUT', body: JSON.stringify(data) }),
  getSchedulerConfig: () => request<SchedulerConfig>('/backups/scheduler'),
  updateScheduler: (cfg: SchedulerConfig) =>
    request<{ success: boolean }>('/backups/scheduler', { method: 'PUT', body: JSON.stringify(cfg) }),
  testCommand: (entry: CommandEntry) =>
    request<{ kind: string; output: string; exit_code: number }>('/backups/test-command', {
      method: 'POST',
      body: JSON.stringify({ entry }),
    }),
  listFolders: (base?: string) =>
    request<{ base: string; dirs: Array<{ name: string; path: string }> }>(`/backups/folders${base ? `?base=${encodeURIComponent(base)}` : ''}`),

  // Instance file explorer (instance id in the path). `root` selects the
  // tree: '' = the panel's own files (backups, logs), 'game' = the server
  // files (instances/<id>/game, the whole of /palworld in the container).
  listExplorer: (instanceId: string, path = '', root = '') => {
    const usp = new URLSearchParams();
    if (path) usp.set('path', path);
    if (root) usp.set('root', root);
    const qs = usp.toString();
    return request<ExplorerListing>(
      `/instances/${encodeURIComponent(instanceId)}/files${qs ? `?${qs}` : ''}`,
    );
  },
  readExplorerFile: async (instanceId: string, path: string, root = '') => {
    const res = await fetch(
      `${API_BASE}/instances/${encodeURIComponent(instanceId)}/files/raw?path=${encodeURIComponent(path)}${root ? `&root=${encodeURIComponent(root)}` : ''}`,
      { headers: rawHeaders() },
    );
    if (!res.ok) throw new Error(`API Error ${res.status}: ${await res.text()}`);
    return res.text();
  },
  writeExplorerFile: (instanceId: string, path: string, content: string, root = '') =>
    request<{ success: boolean; message: string; restart_required?: boolean }>(
      `/instances/${encodeURIComponent(instanceId)}/files/raw?path=${encodeURIComponent(path)}${root ? `&root=${encodeURIComponent(root)}` : ''}`,
      { method: 'PUT', body: JSON.stringify({ content }) },
    ),
  uploadExplorerFile: (instanceId: string, dir: string, file: File, overwrite = false, root = '') => {
    const id = encodeURIComponent(instanceId);
    const usp = new URLSearchParams();
    if (dir) usp.set('path', dir);
    if (overwrite) usp.set('overwrite', 'true');
    if (root) usp.set('root', root);
    const form = new FormData();
    form.append('file', file);
    return fetch(`${API_BASE}/instances/${id}/files/upload?${usp.toString()}`, {
      method: 'POST',
      headers: rawHeaders(undefined, `/instances/${id}/files/upload`),
      body: form,
    }).then(async r => {
      const body = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(body.detail ?? `Upload failed (${r.status})`);
      return body as { success: boolean; message: string; filename: string; restart_required?: boolean };
    });
  },
  mkdirExplorer: (instanceId: string, path: string, root = '') =>
    request<{ success: boolean; message: string }>(
      `/instances/${encodeURIComponent(instanceId)}/files/mkdir?path=${encodeURIComponent(path)}${root ? `&root=${encodeURIComponent(root)}` : ''}`,
      { method: 'POST' },
    ),
  renameExplorer: (instanceId: string, from: string, to: string, root = '') =>
    request<{ success: boolean; message: string; restart_required?: boolean }>(
      `/instances/${encodeURIComponent(instanceId)}/files/rename${root ? `?root=${encodeURIComponent(root)}` : ''}`,
      { method: 'POST', body: JSON.stringify({ from, to }) },
    ),
  deleteExplorer: (instanceId: string, path: string, recursive = false, root = '') =>
    request<{ success: boolean; message: string; restart_required?: boolean }>(
      `/instances/${encodeURIComponent(instanceId)}/files?path=${encodeURIComponent(path)}${recursive ? '&recursive=true&confirm=true' : ''}${root ? `&root=${encodeURIComponent(root)}` : ''}`,
      { method: 'DELETE' },
    ),
  downloadExplorerFile: async (instanceId: string, path: string, root = '') => {
    const res = await fetch(
      `${API_BASE}/instances/${encodeURIComponent(instanceId)}/files/raw?path=${encodeURIComponent(path)}${root ? `&root=${encodeURIComponent(root)}` : ''}`,
      { headers: rawHeaders() },
    );
    if (!res.ok) throw new Error(`API Error ${res.status}`);
    saveBlob(path.split('/').pop() ?? 'download', await res.blob());
  },
  /** Tail the last `bytes` of one game-volume file (lossy text) — the
   * Console page's UE4SS / PalDefender log streams. */
  tailExplorer: async (instanceId: string, path: string, bytes = 32768) => {
    const res = await fetch(
      `${API_BASE}/instances/${encodeURIComponent(instanceId)}/files/tail?root=game&path=${encodeURIComponent(path)}&bytes=${bytes}`,
      { headers: rawHeaders() },
    );
    if (!res.ok) throw new Error(`API Error ${res.status}: ${await res.text()}`);
    return res.json() as Promise<{ path: string; size: number; bytes: number; truncated: boolean; content: string }>;
  },
  /** Tail the newest *.log directly inside a game-volume directory
   * (PalDefender's Logs/). 404s when nothing has logged yet. */
  tailExplorerLatest: async (instanceId: string, dir: string, bytes = 32768) => {
    const res = await fetch(
      `${API_BASE}/instances/${encodeURIComponent(instanceId)}/files/tail?root=game&latest_dir=${encodeURIComponent(dir)}&bytes=${bytes}`,
      { headers: rawHeaders() },
    );
    if (!res.ok) throw new Error(`API Error ${res.status}: ${await res.text()}`);
    return res.json() as Promise<{ path: string; size: number; bytes: number; truncated: boolean; content: string }>;
  },

  // Roles
  listRoles: () => request<Array<Record<string, unknown>>>('/roles/'),
  createRole: (data: {
    name: string; display_name?: string; permissions: string[]; is_default?: boolean;
    description?: string; color?: string; position?: number; duplicate_of?: string;
  }) =>
    request<Record<string, unknown>>('/roles/', { method: 'POST', body: JSON.stringify(data) }),
  updateRole: (name: string, data: Record<string, unknown>) =>
    request<Record<string, unknown>>(`/roles/${encodeURIComponent(name)}`, { method: 'PUT', body: JSON.stringify(data) }),
  deleteRole: (name: string) =>
    request<{ success: boolean }>(`/roles/${encodeURIComponent(name)}`, { method: 'DELETE' }),
};
