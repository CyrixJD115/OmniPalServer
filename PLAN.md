# OmniPalServer — Port Plan (resume point)

> **Purpose:** OmniBedrock (Minecraft Bedrock panel) is being converted into
> **OmniPalServer** — a Docker-only Palworld control panel built **exclusively**
> on https://github.com/oMaN-Rod/psp-palworld-server (commit `fa0167a`,
> "Windows Palworld server via GE-Proton with UE4SS mod support").
> This file is the hand-off: work in progress, read it before touching anything.

New repo: `origin = https://github.com/CyrixJD115/OmniPalServer.git`
(`main` = user's initial commit `b8a1c4f`, GPL-3.0 LICENSE + `# OmniPalServer` README).
Local branch is still `master` (131 commits, tracks origin/main now). **At the end:**
rebase `master` onto `origin/main` (resolve README/LICENSE add-add with `-X theirs`,
then restore the user's GPL-3.0 LICENSE), rename branch to `main`, fast-forward push
(NO force), update Cargo `license` field → `GPL-3.0-only` and README license section.

## Non-negotiables (from the user's objective)

1. **Docker only.** Panel runs as one container; game servers are containers.
   No native/systemd/desktop/tauri/portable modes.
2. **Built ONLY on psp-palworld-server.** The game image is built from a
   **vendored copy** of that repo (`deploy/palworld/`, pin `fa0167a`,
   `PSP_SOURCE.md` + `scripts/sync-psp.sh` to re-sync). Never hand-modify
   game behavior outside it.
3. Panel binary serves UI+API on 17754 (one process). Game containers expose
   only 8211/udp + query/udp. REST API port 8212 stays internal; panel talks
   to it via **`docker exec <ctr> rest-cli <api> [json]`** (psp's own CLI).
4. Style: **dark navy blue surfaces + yellow accent, dark mode**, Palworld
   feel (rounded, soft) — NOT the pixel/Minecraft look.
5. "Less testing, but enough to get by": `cargo build`, clippy, core unit
   tests, `npm run check && npm run build`, compose config parse. No big
   integration suite.

## Architecture decisions (locked in)

- **Data root** `DATA_DIR` (default `/data` in container; XDG fallback for dev).
  Layout: `instances/<id>/{server/, mods/, logicmods/, nativemods/, backups/,
  steamapps/, server_settings.yaml, backup_settings.yaml, whitelist.yaml,
  players.json, bans.yaml, logs/console}`; panel files (`instances.yaml`,
  `users.yaml`, `roles.yaml`, `panel_settings.yaml`, `jwt_secret`, `logs/`,
  `cache/`) at root. All instances incl. `default` use this layout (no legacy
  special-casing).
- **Game files** (SteamCMD download, Proton prefix, UE4SS runtime) live in a
  Docker **named volume** `omnipal-<id>-game` → `/palworld` (psp recommends
  volumes; bind mounts crash Docker Desktop).
- **Bind mounts** per instance (identical to psp's compose):
  `server/`→`/palworld/Pal/Saved`, `mods/`→`/palworld/Pal/Binaries/Win64/Mods`,
  `logicmods/`→`/palworld/Pal/Content/Paks/LogicMods`,
  `nativemods/`→`/palworld/nativemods`, plus `steamapps/`→`/palworld/steamapps`
  (so the panel can read `appmanifest_2394010.acf` for build id).
- **Panel owns the ini files.** Container env: `DISABLE_GENERATE_SETTINGS=true`,
  `DISABLE_GENERATE_ENGINE=true`, plus `PORT`, `QUERY_PORT`, `MULTITHREADING`,
  `COMMUNITY`, `PUID/PGID` (panel's own uid), `TZ`, `ENABLE_UE4SS*`,
  `REST_API_ENABLED=true`, `REST_API_PORT=<ini>`, `ADMIN_PASSWORD=<ini>`
  (needed by rest-cli), `ENABLE_PLAYER_LOGGING=false`, `BACKUP_ENABLED=false`,
  `AUTO_UPDATE_ENABLED=false`, `AUTO_REBOOT_ENABLED=false`,
  `UPDATE_ON_BOOT` per one-shot UpdateMode (Keep/Update/Beta/Manifest).
- **Panel pins in ini at every start:** `RESTAPIEnabled=True`, `bUseAuth=True`,
  `PublicPort=<game port>`. `AdminPassword` seeded randomly at instance create,
  panel reads it back from the ini to pass as env.
- **Supervisor:** container = daemon's restart policy (`unless-stopped`/`no`);
  panel attaches `docker logs -f` reader + inspect monitor (reuse old
  server/docker.rs pattern). Stop ladder: REST `save` → `shutdown 1 "…"` →
  wait stop_timeout → `docker stop` → `docker kill`. No stdin FIFO —
  **Palworld ignores stdin**; console is read-only + REST actions.
- **Palworld domain** module `omnipal-server/src/palworld/`: settings.rs,
  engine.rs, ueini.rs, flags.rs, rest.rs, ue4ss.rs, saves.rs, whitelist.rs,
  bans.rs, version.rs, container_env.rs — **all written & tests passing**.
- **Whitelist:** Palworld has none natively. Panel polls REST players every 3s
  and kicks non-whitelisted (by userid or name; loading players with
  `userId="None"`/zero playerId are skipped). Ledger persists in whitelist.yaml.
- **Bans:** game never lists its bans back → panel keeps `bans.yaml` ledger.
- **Backups:** tar.gz of the instance's `server/` (=`Pal/Saved`, exclude
  `backup/`), REST `save` first when running. Restore: stop, extract to
  staging, swap, pre-restore copy kept. Replaces the old zip world backups.
- **Metrics:** `docker stats --no-stream` per container + REST `metrics`
  (serverfps/currentplayernum/serverframetime/maxplayernum/uptime/basecampnum/days).
- **Instances:** all Docker; ports = game port per instance + derived query
  port (`query_port_for`: 8211→27015 else port+1); port checks via UDP bind
  probes.

## DONE so far (with evidence)

- Renamed everything omnibedrock→omnipal, obctl→opctl, OB_→OP_, `omb_`→`op_`,
  CSS `--bedrock-*`→`--pal-*`, tailwind `bedrock-*`→`pal-*`,
  `BEDROCK_SERVER_DIR`→`SERVER_DIR`(→being removed), crates
  omnipal-{core,server,api} + opctl. Workspace compiled post-rename.
- `git rm`'d: endstone/, bds.rs, broadcaster/, curseforge/, addons/,
  addon_cache, compat/, systemd.rs, unit_helper.rs, server/unit.rs,
  instances/{transport,migration}.rs, players/{files,tests}.rs,
  backups/{live,tests}.rs, api/{addons,broadcaster,compat,packs,plugins,store,
  upload}.rs, desktop.rs, tauri.conf.json, tests/, dev.py, launcher.py,
  start.py, assets icon, deploy/{docker,nginx.conf,omnipal.service,
  config.example.yaml}, frontend: lib/{addons,broadcaster,compat,store,
  worldSync}, components/{addons,broadcaster,compat,store,plugins,
  settings/Backend+CurseForge+VersionCompat,instances/MigrationPreflight},
  routes/{addons,broadcaster,store,worlds}, types/{compat,migration}.ts,
  stores/storeCache.ts, favicon.png, pixel fonts, frontend/Dockerfile.
  (157 deletions staged.)
- **Rewritten (new, compiling, tests green):**
  - omnipal-core: paths.rs (InstancePaths, container paths), config/{model,cli,
    file,load}.rs (Docker-only), files.rs (dropped .properties helpers; added
    atomic_write_shared + tree). `cargo test -p omnipal-core` → 16 passed.
  - omnipal-server/src/palworld/* (11 files; ~60 unit tests pass when built
    standalone): ueini (tuple/INI parser), settings (full PalWorldSettings
    schema in psp order + validate/seed/warnings), engine (Engine.ini defs),
    flags (launch args), rest (docker-exec REST client), ue4ss (mods.txt
    `Name : 1` grammar verified, zip classify/install), saves, whitelist
    (+enforcer), bans ledger, version (ACF + steamcmd.net), container_env.
  - omnipal-server: lib.rs, docker.rs (mounts/ensure_image/stats/exec-less),
    server/{types,console,pipes,commands}.rs, instances/{types,mod,consts,
    helpers,capabilities,ports,instance,builder}.rs (builder references
    Backups API that must be written next — see below).

## Remaining work, in order

1. **server/ crate rest** (files listed under "Rewrite next").
2. **players/** (REST-fed tracker), **metrics.rs** (docker-only), **backups/**
   (tar.gz service; keep hooks.rs/schedule.rs/settings.rs mostly, adapt
   worlds→instance save dir).
3. **omnipal-api**: state.rs, dispatch*.rs (route table), server.rs, players.rs
   (REST), properties.rs→worldsettings/engine, new mods.rs+saves.rs+
   whitelist.rs handlers, websocket.rs (console read-only; drop broadcaster ws),
   routes_list.rs, openapi.json, docs.rs, bundle/build ok; auth perms
   (consts.rs: drop ADDONS/PLUGIN/STORE/BROADCASTER, add MODS_VIEW/MODS_MANAGE);
   main.rs/server_proc.rs (drop desktop/unit-helper).
4. **opctl**: CLI client (login/instances/status/start/stop/players/announce/
   save/shutdown/kick/ban/unban/mods list-enable/whitelist/settings/backups/
   rest <api> passthrough). Reads OP_URL/OP_TOKEN; also usable via
   `docker exec omnipal opctl …`.
5. **Docker deploy**: vendor psp (copy from /tmp/opencode/psp-palworld-server
   or re-clone; keep commit fa0167a; add PSP_SOURCE.md + scripts/sync-psp.sh;
   MUST keep psp's Dockerfile/scripts byte-identical), root Dockerfile
   (ui→build→runtime; runtime installs docker CLI + supercronic NOT needed;
   COPY deploy/palworld → /opt/psp-palworld-server; docker.sock expected),
   docker-compose.yml (panel only; socket mount; volumes omnipal-data/
   omnipal-logs/omnipal-cache; ports 17754; PUID/PGID env), .env.example,
   .github workflow update, .gitignore (add instances? no—data dir external).
6. **Frontend**: restyle (palworld theme default in theme.ts+app.css: navy
   `--deep-*` ramp + yellow `--pal-*`; drop minecraft theme & pixel classes
   mc-*→pal-* rename, drop Press Start 2P/VT323 from fonts.css+tailwind),
   client.ts rewrite (drop store/broadcaster/compat/addons/plugins/backend;
   add worldsettings/engine/mods/saves/whitelist/rest-actions), sidebar nav,
   pages: world settings (typed, group cards), mods (UE4SS/logic/native 3-tab
   + upload), saves (list + WorldOption warning), players (online from REST +
   history + whitelist + bans), dashboard (drop broadcaster banners), settings
   (supervisor + appearance + api keys + panel + instance palworld config),
   instances modals (ports/palworld config), console (read-only + action bar).
7. **README.md** full rewrite; delete PLAN.md when done.
8. **Verification**: cargo fmt/clippy/test, npm check/build, `docker compose
   config`, panel smoke run (`cargo run` with DATA_DIR=/tmp; login, create
   instance, edit settings file), optional: start docker daemon
   (`sudo systemctl start docker`) and build panel image. Do NOT build the
   game image here (multi-GB download).
9. Git: commit → rebase onto origin/main → rename to main → push (ff only).

## Rewrite next (exact files, old bodies still present)

- `server/mod.rs`, `server/runtime.rs`, `server/spawn.rs`, `server/docker.rs`,
  `server/launch.rs`, `server/manager.rs`, `server/supervisor.rs`
  (helpers.rs is done/generic; keep it).
- `instances/manager.rs` (create/configure/remove; no deployment enum; docker
  only; seed PalWorldSettings.ini via `WorldSettings::seed` + random
  AdminPassword 16 chars; create dirs via InstancePaths::ensure_dirs).
- `players.rs` + `players/tracker.rs` (reconcile from REST player list;
  record name/userid/playerId/level/first-last seen/playtime; players.json).
- `metrics.rs` (docker stats_all + per-instance disk; drop tps).
- `backups.rs` module: mod.rs, service.rs (new: tar.gz via `tar`+`flate2`,
  jobs/lock/events/trash/restore similar to old), archive.rs (create+verify+
  restore of `server/`), types.rs (drop include_items/world-scoping → single
  save per instance; keep hooks+schedule+settings mostly as-is, remove
  save-hold validation), hooks.rs (keep), schedule.rs (keep, adapt call).
- Delete leftover unused deps after: `hex`, `sha2`(api uses), `futures-util`
  (server no), `tauri`, `walkdir`(still used). Prune workspace Cargo.toml.

## API shape (design, to implement in api crate)

- Keep: /auth/*, /roles*, /settings/panel, /settings/server (supervisor),
  /audit, /server/status, /server/action, /server/rest (proxy RestClient:
  info/players/metrics/settings/announce/save/shutdown/stop/kick/ban/unban),
  /console/ws (read-only + `{"announce":…}` messages), /console/tail,
  /performance/*, /backups/*, /files (explorer over the 4 instance mounts,
  root param: server|mods|logicmods|nativemods), /instances*, /host, api-keys,
  download-token, /build-id, /openapi.json, /api-docs, /health.
- New: /worldsettings (+/raw, /{key}, warnings), /engine (+/raw,/{key}),
  /mods (GET list all kinds, /enable /delete /upload multipart),
  /saves (GET list + active), /whitelist (GET/PUT/POST add/remove/enabled),
  /players/bans (GET/POST ban/unban).
- Drop: /addons*, /store*, /broadcaster*, /worlds* (→/saves), /properties*
  (→/worldsettings), /instances/{id}/plugins, command endpoint (→ /server/rest).
- Permissions: remove ADDONS_VIEW/MANAGE, PLUGIN_MANAGE, STORE_VIEW/INSTALL,
  BROADCASTER_VIEW/MANAGE, PLAYERS_OP (no op concept) → add MODS_VIEW,
  MODS_MANAGE. PLAYERS_KICK/BAN stay; whitelist gated by PLAYERS_BAN.
- Frontend types: ServerStatus{status,pid,uptime,build_id,crash_count,
  auto_restart,limits}; Instance{port,query_port,palworld,resources,access,
  autostart,status,…}; drop backend/tps/broadcaster/store/addon types.

## Research digest

→ `docs/PALWORLD_RESEARCH.md` (write next if not present — condensed from
two subagent reports; corrections included: mods.txt `Name : 1` grammar,
userId IS SteamID64, info/metrics/players field lists, `serverframetime`,
RCON deprecated, no stdin, bans not listable, WorldOption.sav overrides ini,
saves layout `SaveGames/0/<world-id>`, UE4SS 3.0.1 = psp pin, launch args).

## Local hygiene (untracked, ignorable)

`backend/data/`, `backend/logs/`, `bedrock_server/`, `.data/`, `__pycache__/`,
`.venv` are stale local Bedrock-run leftovers (gitignored) — safe to delete,
not required for the port. `frontend/vite.config.ts` is the copied example.
