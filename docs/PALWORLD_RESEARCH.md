# Palworld technical digest (researched 2026-12-02)

Condensed from two research passes (official docs v1.0.4 at
docs.palworldgame.com, UE4SS source, thijsvanloef/jammsen projects, live
ban-list checks). Facts only; cite the original pages if in doubt.

## Launch arguments (official + psp)
- Official: `-port=`, `-players=`, `-publiclobby`, `-publicip=`, `-publicport=`,
  `-logformat=text|json`, `-enable-gamedata-api`,
  `-useperfthreads -NoAsyncLoadingThread -UseMultithreadForDS`,
  `-NumberOfWorkerThreadsServer=N` (max = cores-1). v1.0 note: the perf flags
  "may improve or worsen" — psp Dockerfile defaults MULTITHREADING=false.
- Community (psp uses): `-queryport=` (27015). `EpicApp=PalServer` legacy form
  of `-publiclobby`. `-NoMods`, `-workshopdir=` are the official v1.0 mod
  loader flags (Windows server).
- Ports: 8211/udp game, 27015/udp query, 8212/tcp REST API (never publish),
  25575/tcp RCON (deprecated).

## Files
- Install (Steam app 2394010): root has `PalServer.exe`,
  `DefaultPalWorldSettings.ini` (**template only — server never reads it**),
  `Pal/Binaries/Win64/PalServer-Win64-Shipping-Cmd.exe` (real server, run via
  GE-Proton by psp), `Pal/Content/Paks/`.
- Runtime config: `Pal/Saved/Config/WindowsServer/PalWorldSettings.ini` +
  `Engine.ini` (+ `GameUserSettings.ini` with `DedicatedServerName=<world-id>`).
- Saves: `Pal/Saved/SaveGames/0/<world-id>/{Level.sav, LevelMeta.sav,
  WorldOption.sav, Players/<guid>.sav (+_dps.sav), backup/}`.
  **`WorldOption.sav` OVERRIDES PalWorldSettings.ini when present.**
  `.sav` = GVAS, zlib (`PlZ`) or Oodle (`PlM`) — do not hand-parse beyond
  sizes/best-effort names (palworld-save-tools exists for deep reads).
- The game's own backups (`bIsUseBackupSaveData`, server-management setting,
  "Enable world backups. Enabling this increases disk load"): it creates a
  `backup` folder in the save data directory and prunes it itself — 5 per
  30 sec, 6 per 10 min, 12 per hour, 7 per day (oldest ≈ 7 days). The docs do
  not publish the on-disk layout; dated folders holding a full world copy
  (`backup/world/Dated_YYYY.MM.DD-HH.MM.SS/`) are what the panel's tolerant
  scanner expects, plus the older loose `Level.sav` copies. The panel never
  writes there: it lists, restores in place, or exports.
- Bans: **no listable file/API** — keep our own ledger. `BanListURL` is the
  upstream download list (default now `https://b.palworldgame.com/api/banlist.txt`).

## PalWorldSettings.ini
- `[/Script/Pal.PalGameWorldSettings]` + one `OptionSettings=(K=V,…)` line.
  Whole-line-or-nothing parsing: one bad value reverts ALL to defaults.
  Strings double-quoted (no escaping), bools `True/False`, floats 6 decimals,
  lists bare `(Steam,Xbox,PS5,Mac)`. Spelling traps: `…DecreaceRate`,
  `PlayerAutoHPRegeneRate` vs `PlayerAutoHpRegeneRateInSleep`,
  `DropItemMaxNum_UNKO`. `RESTAPIEnabled` default False in the vanilla
  template — the panel pins True.

## REST API (via container-local `rest-cli`, Basic auth `admin:<AdminPassword>`)
- Empty AdminPassword ⇒ all 401. Paths `/v1/api/{info,players,metrics,settings,
  game-data,announce,kick,ban,unban,save,shutdown,stop}`. Bodies (lowercase!):
  `{"message":…}`, `{"userid":…,"message":…}`, `{"userid":…}`,
  `{"waittime":sec,"message":…}`. `save`/`stop` are bodyless POSTs.
- `info` = `{version, servername, description, worldguid}` ONLY (counts are in
  `metrics`).
- `metrics` = `{serverfps, currentplayernum, serverframetime, maxplayernum,
  uptime, basecampnum, days}` (it's `serverframetime`, not delta).
- `players` = `{players:[{name, accountName, playerId, userId, ip, ping,
  location_x/y, level, building_count}]}`. `playerId`=32-hex (zeros while
  loading), `userId`=`steam_<SteamID64>`/`gdk_<xuid>`/`ps5_<id>` (literal
  `"None"` while loading). **The digits after `steam_` ARE the SteamID64** —
  no offset math.
- `settings` = flat JSON of the ini keys (66 documented, ~117 on 1.0).
- No documented rate limiting. RCON deprecated (removal announced) — do not
  build on it. `shutdown`/`stop` do NOT auto-save: always `save` first.
- **No backup command.** The official command list has `/Save` only and the
  REST API has no `backup` endpoint (docs v1.0.4), so "Back up now" is the
  panel's own: `save`, then copy the tree.
- Console: **Palworld ignores stdin** (verified in multiple projects);
  Pterodactyl bridges stdin→RCON. So: no FIFO/attach commands.

## Community server listing
- Official mechanism (docs v1.0.4, "Configure the server"): the
  `-publiclobby` launch argument, with optional `-publicip=` / `-publicport=`.
  The ini's `PublicIP` / `PublicPort` ("(Community server) Explicitly
  specify…") are the ini-side equivalents. The panel pins `PublicPort` to the
  instance's game port (or its `public_port` launch flag) and `PublicIP` when
  the instance sets `public_ip`.
- There is **no ini switch for the listing itself**: `bIsUseCommunity` is in
  neither the official parameter list nor the game's settings template. The
  panel passes `COMMUNITY=true` (psp's `start.sh` then adds `-publiclobby`)
  when the instance's "Community server listing" box is ticked. Check the
  container console's `Launching:` line for the argument.
- Ports bound to a private address (RFC1918, loopback, CGNAT/Tailscale) list
  the server but make joins time out; the panel warns at boot and in the UI.
  A dynamic public IP breaks the listing whenever the ISP rotates it.
- Still unapplied by the vendored psp `start.sh`: `worker_threads` and
  `extra_args` (it builds its own argument list from `PORT`, `QUERY_PORT`,
  `COMMUNITY` and `MULTITHREADING` only).

## UE4SS
- psp pins **3.0.1** (`UE4SS_v3.0.1.zip` from UE4SS-RE releases). Its zip
  extracts `UE4SS.dll`, `dwmapi.dll` proxy, `UE4SS-settings.ini`, `Mods/`
  into `Pal/Binaries/Win64/`. v4.0+ moves dlls into `ue4ss/` subfolder —
  psp's `ue4ss.sh` checks `Win64/UE4SS.dll`, so DON'T bump the version
  without touching vendored scripts.
- Headless-safe settings psp applies: `GuiConsoleEnabled=0`,
  `ConsoleEnabled=1`, `bUseUObjectArrayCache=false` (Proton stability).
- `Mods/mods.txt` grammar (verified in UE4SSProgram.cpp): lines containing `;`
  are skipped, whitespace stripped, split at last `:`, enabled iff the tail
  starts with `1`. Bare name = disabled. `shared/` is a library dir, not a
  mod. `enabled.txt` inside a mod folder is the alternative switch.
- Logic mods (`.pak`) → `Pal/Content/Paks/LogicMods/`. Native/proxy DLL mods
  → synced into `Win64/`; psp builds `WINEDLLOVERRIDES` for
  d3d9,d3d11,dinput8,dxgi,winhttp,version,winmm,xinput1_3 (+dwmapi for UE4SS).
- Palworld-stable UE4SS fork exists (Okaetsu `UE4SS-Palworld-g2281fa31.zip`);
  psp does not use it — leave as vendored.

## Whitelist
- No native whitelist. Options: join password, kick-on-join bots (REST poll,
  small race window), PalDefender (standalone DLL loose in `Pal/Binaries/Win64`, config in `Win64/PalDefender/`
  with `Config.json` `useWhitelist` + `WhiteList.json`; also Discord logs,
  anti-cheat). Panel implements the REST poll approach.

## psp-palworld-server specifics (pin fa0167a)
- Image base `cm2network/steamcmd:root`; installs GE-Proton (GE-Proton10-34),
  supercronic, DepotDownloader; scripts in `/home/steam/server`; `init.sh`
  handles PUID/PGID via usermod then `su steam`; `start.sh`: installs via
  SteamCMD (`+@sSteamCmdForcePlatformType windows`), installs UE4SS if
  enabled, derives proxy-DLL overrides from Win64, builds `STARTARGS` from env, generates
  PalWorldSettings.ini/Engine.ini UNLESS `DISABLE_GENERATE_SETTINGS=true` /
  `DISABLE_GENERATE_ENGINE=true` (panel sets both), writes crontab from
  BACKUP_/AUTO_UPDATE_/AUTO_REBOOT_ env, runs supercronic, launches
  `"${PROTON}" run ./PalServer-Win64-Shipping-Cmd.exe` **from Win64 cwd**.
- `rest-cli` (=rest_api.sh) reads env `ADMIN_PASSWORD` + `REST_API_PORT` +
  `REST_API_ENABLED` — docker exec inherits them.
- Container commands: `backup`, `update`, `restore` (interactive),
  `rest-cli <api> [json]`. Healthcheck greps PalServer-Win64.
- psp template bug (preserved in our schema): duplicated `SupplyDropSpan` +
  `ChatPostLimitPerMinute`; `ServerReplicatePawnCullDistanceInBaseCamp` in
  .env.example but not template (we include it).
