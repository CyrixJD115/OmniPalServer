<h1 align="center">OmniPal</h1>
<p align="center"><em>Palworld dedicated server control panel</em></p>

OmniPal is a Docker-only web control panel for Palworld dedicated servers, built entirely on
[psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server) — the Windows server binary
run under GE-Proton with UE4SS mod support. One Rust binary serves the web UI and the API; every
game server runs as a psp-palworld-server container the panel supervises through the host's Docker
daemon.

## Features

- **Docker-only**: the panel is one container; each instance is a psp-palworld-server container
  (GE-Proton, Windows binary, UE4SS) created and supervised through `/var/run/docker.sock`.
- **Built on psp-palworld-server**: the game image is built from a vendored, pinned copy of that
  repository (`deploy/palworld/`, commit documented in its `PSP_SOURCE.md`). The panel never
  reimplements the server runtime — it configures, launches and observes it.
- Start/stop/restart/kill/update per instance; the container's restart policy keeps servers alive
  across panel restarts, and graceful stops go through the game REST API (`save` → `shutdown`).
- **World settings editor**: every `PalWorldSettings.ini` option typed, grouped and validated
  (the game reverts the whole file on one bad value, so every write is checked), plus an
  `Engine.ini` tab for tick rate/netcode tuning and a raw INI editor.
- **Players**: live online list over the game REST API, persistent join history,
  kick/ban/unban (Palworld never lists bans back, so the panel keeps a ledger), and a
  **whitelist enforcer** — Palworld has no native whitelist, so the panel polls the online list
  and kicks anyone not on yours.
- **Mods**: UE4SS script mods (`mods.txt` toggles), logic mods (`.pak`) and native/proxy DLL mods
  (synced by the game image with `WINEDLLOVERRIDES`); archive uploads are auto-classified.
- **Saves**: world browser with sizes, parsed character names/levels (via
  [uesave-rs](https://github.com/oMaN-Rod/uesave-rs)) and the `WorldOption.sav` override warning.
- **Backups**: Palworld's own rolling backups, listed and restorable in place; compressed
  exports of them or of the live world (settings, whitelist/bans and mods tickable) on
  demand or on a schedule, with trash and retention
  with pre-restore copies, verification, optional pre/post hooks and in-game announcements.
- Console with persistent history and reconnect cursors (Palworld ignores stdin, so the console is
  read-only; in-game announcements replace chat commands).
- CPU/RAM from `docker stats`, FPS/players/uptime from the game REST API.
- JWT accounts, custom roles/permissions, API keys, audit log; multi-instance with quotas.

## Quick start (Docker)

Requirements: Docker with a reachable daemon, ~12 GB disk for the game files, ports 8211/udp +
27015/udp free per server.

```bash
git clone https://github.com/CyrixJD115/OmniPalServer.git
cd OmniPalServer
cp .env.example .env          # set ADMIN_PASSWORD (or leave blank for the pinned default)
# Let the unprivileged panel user reach the Docker daemon:
echo "DOCKER_GID=$(getent group docker | cut -d: -f3)" >> .env
docker compose up --build -d   # needs the compose plugin (docker-compose-v2 / Docker Desktop)
docker compose logs -f panel
```

Open **http://localhost:17754**. First boot seeds an `Admin` account (password `123456` printed to
the panel log until changed) and, on first instance start, builds the game image from the vendored
psp-palworld-server tree — SteamCMD downloads the server and GE-Proton on that first run, which
takes several minutes. The healthcheck covers the panel only, so the panel stays green while the
game installs.

The panel needs `/var/run/docker.sock` mounted (as in `docker-compose.yml`) — that is how it
builds the game image and drives the per-instance containers. The socket is owned by the host's
`docker` group, so set `DOCKER_GID` to that group's id (above) — the entrypoint gives the
panel's `omni` user that group, the same way psp-palworld-server's `init.sh` maps `PUID`/`PGID`.
`PUID`/`PGID` (defaults 1000) run the panel — and every game container it creates — as that
uid/gid, so the bind-mounted save/mod directories stay writable on both sides.

## Ports

| Port | Protocol | Purpose |
|---|---|---|
| 17754 | TCP | Panel UI + API (this is the only port the panel publishes) |
| 8211 | UDP | Palworld game port (per instance, published by the game container) |
| 27015 | UDP | Query port |
| 8212 | TCP | Game REST API — **inside the container only; never port-forward** |

The panel talks to the game REST API through psp's own `rest-cli` via `docker exec`, so 8212 does
not need to be reachable from anything but the container itself.

## Layout on disk

```text
/data/                        # mount as a volume (or bind mount)
├── instances.yaml            # instance registry
├── users.yaml, roles.yaml    # accounts + roles
├── logs/                     # panel log, audit.jsonl, console journals
├── cache/                    # generated docker build contexts
└── instances/<id>/
    ├── game/                 # == /palworld — the whole server install, same layout as bare metal:
    │   ├── Pal/Saved/        #    Config/WindowsServer/*.ini, SaveGames/<world>/
    │   ├── Pal/Binaries/Win64/          # server exe, UE4SS, PalDefender, Mods/ (UE4SS mods)
    │   ├── Pal/Content/Paks/LogicMods/  # .pak mods
    │   ├── nativemods/       #    native/proxy DLL mods
    │   └── steamapps/        #    appmanifest (build id)
    ├── backups/              # compressed archives the panel makes
    ├── server_settings.yaml  # supervisor settings (auto-restart, grace periods)
    ├── backup_settings.yaml  # backup schedule + hooks
    ├── whitelist.yaml        # whitelist entries + kick message
    ├── players.json          # join/leave history
    └── bans.yaml             # ban ledger
```

Each instance's `game/` directory is bind-mounted as the whole of `/palworld` in its game
container: one tree, no overlay mounts, so the panel's Server files view is exactly what the game
sees (the Proton prefix stays in the container's own layer). Instances from older panels, which
kept the install in an `omnipal-<id>-game` volume with panel folders mounted over it, are moved
into `game/` automatically: the folders on panel start, the volume on the next server start.
The panel passes its own uid/gid to game containers as `PUID/PGID` so the bind-mounted tree
stays writable by both sides. A root-run panel maps those to 1000 (the game image refuses to run
as root), and bind-mount sources are translated to their host-side locations when the panel itself
runs in a container.

## Networking and worlds

- **Publish ports on one interface**: set an instance's `Bind IP` (Instances → Edit) to pin the
  game/query ports to that address — e.g. your tailscale IP or `127.0.0.1`. Left blank they are
  published on every interface, and Docker's port publishing bypasses host firewalls.
- **Import a world**: upload a zip containing `SaveGames/0/<GUID>/…` (Saves → *Import world zip*,
  or `opctl saves import world.zip`). The GUID is auto-detected from the archive's
  `GameUserSettings.ini` (`DedicatedServerName=`) or its folder name; same-GUID files are replaced.
- The panel warns loudly (console) if the configured world is missing or looks like a blank
  scaffold, so a silent "blank world minted" never goes unnoticed. An instance reports
  `starting` until the game REST API actually answers.

## CLI: opctl

`opctl` ships in the panel image and drives the same API as the UI — handy on top of Docker:

```bash
docker exec omnipal opctl status
docker exec omnipal opctl start
docker exec omnipal opctl players
docker exec omnipal opctl announce "Restart in 5 minutes"
docker exec omnipal opctl whitelist on
docker exec omnipal opctl settings set ServerName "My Server"
docker exec omnipal opctl backups create --tag nightly
docker exec omnipal opctl backups native            # Palworld's own rolling backups
docker exec omnipal opctl backups export "0/<world-id>/backup/world/Dated_2026.12.04-09.00.00"
docker exec omnipal opctl backups restore-native "0/<world-id>/backup/world/Dated_2026.12.04-09.00.00"
docker exec omnipal opctl rest info        # raw game REST API passthrough
```

Outside the container it reads `OP_URL` + `OP_TOKEN` (`opctl login -u admin -p …` mints a token).

## World settings & REST pins

The panel owns `PalWorldSettings.ini` and `Engine.ini` (the container runs with
`DISABLE_GENERATE_SETTINGS=true` / `DISABLE_GENERATE_ENGINE=true`), so edits in the UI are the
source of truth. At every container start the panel pins what its integrations require:

- `RESTAPIEnabled=True` and `bUseAuth=True` — players, saves, backups, graceful shutdown and the
  whitelist all flow through the game REST API (`rest-cli` authenticates as `admin` with the ini's
  `AdminPassword`, which the panel generates on instance create and you can change in the editor);
- `PublicPort=<instance game port>`.

One warning worth knowing: if the active world has a `WorldOption.sav`, the game uses it instead
of the INI for most settings — the World Settings page shows this condition.

## Whitelisting

Palworld ships no native whitelist. OmniPal implements the common kick-on-join pattern: when
enabled, it polls the game's online list every few seconds and kicks anyone not on the instance's
whitelist (matched by `userId` — `steam_…`/`gdk_…`/`ps5_…` — or by name). Add the userId once a
player has joined once; names are matched case-insensitively but can be spoofed. There is an
unavoidable window between join and kick. For hardened in-server alternatives see PalDefender's
own whitelist, which you can install as a native mod and configure through Files.

## Updates

`POST /api/v1/server/update` (or `opctl update`) restarts the container once with
`UPDATE_ON_BOOT=true`, so psp's install script runs SteamCMD validate before relaunching. The
Players/Dashboard tiles compare the installed build (from the Steam manifest) with the latest
public build via steamcmd.net.

## The game image

`deploy/palworld/` is a byte-identical vendored copy of
[psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server) at a pinned commit — see
`deploy/palworld/PSP_SOURCE.md`. Re-sync with:

```bash
scripts/sync-psp.sh          # re-vendor at the pinned commit
scripts/sync-psp.sh <sha>    # re-pin to a new upstream commit
```

UE4SS: new instances default to **v4.0.0** (`UE4SS v4+` zips ship their files under an
`ue4ss/` folder — the vendored installer normalises both layouts, drops in the Palworld
`MemberVariableLayout.ini` v4 needs for native mods, preserves your `mods.txt`, and backs up
replaced files to `Win64/ue4ss-<old>-backup/`). Pin a different version per instance
(instances → edit → UE4SS version; a version change force-reinstalls on the next start).
UE4SS writes its own log to `Pal/Binaries/Win64/UE4SS.log` — the Console page's UE4SS tab
tails it, and the PalDefender tab tails the newest `PalDefender/Logs/*.log`.

## API

Everything the UI does is plain HTTP under `/api/v1` (bearer JWT from `POST /auth/login`, or a
personal API key via `X-API-User` + `X-API-Key`). Discovery: `GET /api/v1` (route list),
`/openapi.json`, and the human overview at `/api-docs`. Instance-scoped calls take
`X-Instance: <id>`. Families: `auth`, `roles`, `server` (status/action/version/rest proxy/update),
`console` (WS + tail + announce), `performance`, `players`, `whitelist`, `worldsettings`,
`engine`, `mods`, `saves`, `backups`, `files`, `instances`, `host`, `audit`, `settings`.

## Development

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd frontend && npm ci && cp vite.config.example.ts vite.config.ts && npm run check && npm run build
```

- `backend/omnipal-core` — config, data paths, filesystem helpers
- `backend/omnipal-server` — docker supervision, palworld domain (settings/engine/rest/ue4ss/
  saves/gvas/whitelist), players, metrics, backups
- `backend/omnipal-api` — axum routes, WebSockets, auth; the release binary embeds the UI
- `frontend` — SvelteKit + Tailwind, dark navy/yellow Palworld theme

## Credits & licenses

- [psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server) — the game image; OmniPal
  is built on it (MIT upstream, vendored unmodified under `deploy/palworld/`).
- [UESave](https://github.com/trumank/uesave) / [oMaN-Rod/uesave-rs](https://github.com/oMaN-Rod/uesave-rs)
  — GVAS parsing for save facts (used under its upstream license).
- OmniPal itself is distributed under **GPL-3.0-only** (see `LICENSE`).

## License

GPL-3.0-only; see [LICENSE](LICENSE).
