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
  CSS `--bedrock-*`→`--pal-*`, tailwind `bedrock-*`→`pal-*`, crates
  omnipal-{core,server,api} + opctl.
- `git rm`'d all Bedrock-only modules and UI (endstone/bds/broadcaster/
  curseforge/addons/compat/systemd/desktop/tauri/tests/python launchers/
  pixel fonts/store & addons & broadcaster & worlds pages, etc.).
- **omnipal-core rewritten** (Docker-only config, InstancePaths, files) — 16 tests.
- **omnipal-server COMPLETE** (commits `8cbaa0d` + `c4fbd93`): palworld/
  domain (11 modules), crate docker.rs, server/ supervisor (runtime, spawn,
  server/docker run-spec, launch with ini seeding + managed pins, manager,
  supervisor event loop), instances (types/manager with seeding + autostart,
  ports, builder), players REST tracker, metrics (docker stats + REST fps),
  backups (tar.gz create/verify/restore/trash/scheduler/hooks). **70 tests.**
- **omnipal-api COMPLETE**: state, dispatch(+uploads), route table
  (dispatch_authenticated), rest.rs (game REST proxy + version/update),
  worldsettings.rs (typed ini editor), mods.rs, saves.rs, whitelist.rs,
  players.rs (REST + ledger bans), backups.rs, instances.rs (palworld body),
  explorer.rs (instance root + protected files), audit.rs, router.rs,
  websocket.rs (console read-only + {announce}), server_proc.rs, openapi.json
  (75 paths), docs.rs, auth (permissions MODS_*, curseforge removed), main.rs.
  **9 tests.** Workspace `cargo build` + `clippy -D warnings` CLEAN.

## Remaining work, in order

1. **opctl** (`backend/opctl/src/main.rs`): rewrite for the new API
   (login/instances/status/start/stop/kill/restart/update/players/announce/
   save/shutdown/kick/ban/unban/whitelist/worldsettings set/mods/saves/
   backups/rest passthrough; OP_URL/OP_TOKEN; keep JSON pretty + `--json`).
   Must compile (`cargo build -p opctl`).
2. **Docker deploy**: vendor psp-palworld-server into `deploy/palworld/`
   (copy from /tmp/opencode/psp-palworld-server — clone still exists, or
   `git clone https://github.com/oMaN-Rod/psp-palworld-server` @ fa0167a;
   keep Dockerfile+scripts BYTE-IDENTICAL; add `PSP_SOURCE.md` with the pin
   and `scripts/sync-psp.sh`), root `Dockerfile` (ui→build→runtime stages:
   rust+node build, runtime = debian slim + docker-cli + ca-certificates +
   curl, COPY deploy/palworld → /opt/psp-palworld-server, EXPOSE 17754,
   USER 1000, VOLUME /data, ENTRYPOINT ["omnipal"]), `docker-compose.yml`
   (panel only: socket mount, named volumes omnipal-data/logs/cache, ports
   17754:17754, PUID/PGID env), `.env.example`, `.dockerignore` update,
   `.github/workflows/rust.yml` update (build image, no push), root
   Cargo.toml `license` → `GPL-3.0-only`, README license → GPL-3.0.
3. **Frontend** (biggest remaining chunk):
   - restyle: theme.ts (default theme id 'palworld' navy/yellow; drop
     'minecraft'), app.css (navy `--deep-*` ramp; keep --pal-* accent tokens;
     replace pixel classes mc-* → pal-*, rounded corners, soft shadows),
     tailwind.config.js (bedrock→pal key already renamed by sed — verify),
     fonts.css (drop Press Start 2P + VT323), app.html pre-paint script
     (omb→op keys already done; update theme list), Sidebar.svelte nav
     (World Settings/Mods/Saves/Players/…), login page copy.
   - client.ts: drop addon/store/broadcaster/backend/plugin APIs; add
     getWorldSettings/saveWorldSetting/raw, getEngine/saveEngine, getMods/
     enableMod/deleteMod/uploadMod, getSaves, getWhitelist/updateWhitelist/
     addWhitelist/removeWhitelist, restAction(api, body), serverVersion,
     bans list/ban/unban, instances create/update with palworld config.
   - types/index.ts: Palworld types (ServerStatus{build_id,container,rest_ok},
     Instance{port,query_port,palworld}, WorldSetting, Ue4ssMod, SaveWorld,
     WhitelistDoc, BanEntry, PlayerRecord); drop addon/store/broadcaster/
     backend/migration/compat types.
   - pages: +page (dashboard: drop broadcaster banners), properties →
     worldsettings (typed, grouped cards + warnings + raw editor) + engine
     (route /properties keeps path or rename to /settings/world — simplest:
     rewrite in place, add Engine tab), mods (3 tabs + upload), saves
     (replaces /worlds), players (online + known + whitelist + bans modals),
     console (read-only + announce bar), backups (drop world selectors),
     instances (palworld config section in create/edit), settings (drop
     BackendCard/CurseForgeCard; keep Access/ApiKeys/Appearance/Supervisor/
     AppInfo), performance (fps chart instead of tps), login.
   - stores: instances.ts, index.ts — remove backend/tps/broadcaster fields.
   - components: delete leftovers referencing removed APIs
     (settings/SupervisorCard ok; dashboard/AtAGlance rewrite for REST
     players/fps; properties/PropertyRow → typed row).
   - `npm run check` + `npm run build` must pass (frontend/build is embedded).
4. **README.md** full rewrite (Docker-only quick start, ports table,
   whitelist explanation, UE4SS/psp credits + license note, opctl usage,
   GPL-3.0 section). Delete PLAN.md when done.
5. **Verification**: `cargo fmt --check`, clippy, tests, `npm run check &&
   npm run build`, `docker compose config` (needs compose plugin — or
   validate YAML by hand), panel smoke run with DATA_DIR=/tmp/opanel
   (login, instance create, worldsettings GET/PUT). Optional: start docker
   daemon (`sudo systemctl start docker` works, passwordless sudo) and build
   the panel image; DO NOT build the game image locally (multi-GB).
6. **Git**: `git rebase -X theirs --onto origin/main --root master`
   (resolve README add-add by taking replayed side, then `git checkout
   origin/main -- LICENSE` to keep the user's GPL-3.0 LICENSE; verify
   `git diff 47a80d2..HEAD` empty except LICENSE/README), rename master→
   main, `git push -u origin main` (fast-forward only, no force).

