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
  A restart is reported honestly: the instance reads **restarting** until the new server's world
  is actually up, and every action carries an id and a state to follow (see *Restarts*).
- **Scheduled restarts**: every N hours from a wall-clock time in a named time zone ("every 6
  hours starting at 2 PM"), with in-game warnings beforehand. A stopped server is left alone.
  The schedule has its own page next to Backups, with the supervisor's crash recovery under
  Settings.
- **World settings editor**: every `PalWorldSettings.ini` option typed, grouped and validated
  (the game reverts the whole file on one bad value, so every write is checked), plus an
  `Engine.ini` tab for tick rate/netcode tuning and a raw INI editor.
- **Players**: live online list over the game REST API, persistent join history,
  kick/ban/unban (Palworld never lists bans back, so the panel keeps a ledger), and a
  **whitelist enforcer** — Palworld has no native whitelist, so the panel polls the online list
  and kicks anyone not on yours.
- **Mods**: UE4SS script mods (`mods.txt` toggles), logic mods (`.pak`) and native/proxy DLL mods
  (synced by the game image with `WINEDLLOVERRIDES`); archive uploads are auto-classified.
- **PalDefender** (anti-cheat mod, optional): when the mod is installed the panel grows a section
  for it, one page per area — overview, its REST API (enable, port, tokens, a connection test that
  names the real problem), every known player with guild and world position, moderation,
  messages and the MOTD, its 78 admin commands over RCON, a typed editor for its `Config.json`,
  Pal templates/summons, and its logs.
- **Saves**: world browser with sizes, parsed character names/levels (via
  [uesave-rs](https://github.com/oMaN-Rod/uesave-rs)) and the `WorldOption.sav` override warning.
  Name worlds, create new ones and switch between them; each keeps its own World Settings.
- **Backups**: Palworld's own rolling backups, listed and restorable in place; compressed
  exports of them or of the live world (settings, whitelist/bans and mods tickable) on
  demand or on a schedule, with trash and retention
  with pre-restore copies, verification, optional pre/post hooks and in-game announcements.
- Console with persistent history and reconnect cursors (Palworld ignores stdin, so the console is
  read-only; in-game announcements replace chat commands).
- CPU/RAM from `docker stats`, FPS/players/uptime from the game REST API.
- JWT accounts, custom roles/permissions, API keys, audit log; multi-instance with quotas.
  Owning or being shared on an instance grants that instance's permissions whatever the global
  role says — the UI gates on what the server says you may do *there*, not on the role alone.

## Quick start (Docker)

Requirements: Docker with a reachable daemon, ~12 GB disk for the game files, ports 8211/udp +
27015/udp free per server.

```bash
git clone https://github.com/CyrixJD115/OmniPalServer.git
cd OmniPalServer
cp .env.example .env          # set ADMIN_PASSWORD; PANEL_BIND/PANEL_PORT pick where the UI listens
# Let the unprivileged panel user reach the Docker daemon:
echo "DOCKER_GID=$(getent group docker | cut -d: -f3)" >> .env
docker compose up --build -d   # needs the compose plugin (docker-compose-v2 / Docker Desktop)
docker compose logs -f panel
```

Open **http://localhost:17754** (or your `PANEL_PORT`). First boot seeds an `Admin` account
(password `123456` printed to the panel log until changed — change it right away) and, on first instance start, builds the game image from the vendored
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

| Port | Protocol | Default exposure | Purpose |
|---|---|---|---|
| 17754 | TCP | every interface (`PANEL_BIND`) | Panel UI + API (the only port the panel container publishes) |
| 8211 | UDP | Public | Palworld game port (per instance, published by the game container) |
| 27015 | UDP | Public | Steam query port (per instance) |
| 8212 | TCP | **inside Docker only** | Game REST API (`RESTAPIPort` in the ini) |
| 25575 | TCP | **inside Docker only** | RCON (`RCONPort` in the ini, when `RCONEnabled`) |

The panel never needs the REST API or RCON published: it talks to both through `docker exec`
into the game container (psp's own `rest-cli` for REST, a small in-container client for RCON).
Every panel feature works with both kept inside Docker, which is the default.

### The panel's own port

`PANEL_BIND` and `PANEL_PORT` in `.env` decide where the panel is published on the host
(`0.0.0.0:17754` by default; `127.0.0.1` keeps it on this machine only, or use one interface such
as a Tailscale address). Change the default `Admin` password at once: anyone who can reach this
port reaches the login page.

### Network exposure per instance

**Instances → Edit → Network exposure** sets, for each of the game port, the query port, the REST
API and RCON:

| Exposure | Published on | Who can reach it |
|---|---|---|
| **Inside Docker only** | nothing | the container itself (and the panel, through `docker exec`) |
| **This machine only** | `127.0.0.1` | programs on the host |
| **Public** | the instance's bind IP, or every interface when none is set | your network; the internet only with a port forward |

The REST API and RCON also take a **host port** (defaults to the container's own port from the
ini). Changing exposure is a Docker option: it needs a panel owner (or `INSTANCES_LIMITS`) and a
stopped instance, and applies at the next start.

> **Security warning.** The REST API and RCON are full admin channels (kick, ban, broadcast, save,
> shut down; RCON runs any admin command) and neither is encrypted: the admin password crosses the
> network in the clear. The panel therefore refuses to expose either one until you acknowledge the
> warning (a checkbox in the UI; `"acknowledge_exposure_risk": true` in the API). Keep
> `AdminPassword` long and random, prefer *This machine only* or a VPN/Tailscale bind IP over
> Public, and switch back to *Inside Docker only* when you are done.

**Public is not the same as reachable from the internet.** Publishing opens the port on this
host; the router or firewall in front of the host decides the rest. If you own the network, add
the port forward in your router yourself. If you do not (a hosting provider, school, workplace
or shared network), ask its system administrator to forward the port for you.

```sh
curl -X PUT http://panel:17754/api/v1/instances/<id> -H "Authorization: Bearer $TOKEN" \
     -H 'Content-Type: application/json' \
     -d '{"docker": {"rest": {"expose": "local", "host_port": 18212},
                     "rcon": "internal", "query_expose": "public"},
          "acknowledge_exposure_risk": true}'
```

Stored in `instances.yaml`:

```yaml
docker:
  bind_ip: 100.64.0.5      # optional; Public ports use it
  game_expose: public      # internal | local | public
  query_expose: public
  rest: { expose: local, host_port: 18212 }
  rcon: { expose: internal, host_port: 0 }
```

### Port conflict checks

Every port an instance publishes is checked against what the **host** actually holds, at create,
on edit, and again right before each container start:

- ports published by any running container (`docker ps`): other instances, the panel itself, and
  unrelated containers;
- listening TCP and bound UDP sockets of any program on the host (`/proc/net`). When the panel
  runs in Docker it reads them through a short-lived `--network host` container of its own image,
  since its own network namespace would report every port as free;
- the instance's own ports: game and query must differ, and no host port may be published twice.

A conflict is refused with the name of whatever holds the port. Ports on different addresses do
not clash (`127.0.0.1:8212` next to `100.64.0.5:8212`), and neither do TCP and UDP ports with the
same number. Auto-allocated game ports (`port: 0`) skip everything the host holds.

### Extra published ports (PalDefender, aliases)

Anything else goes under the instance's `docker.extra_ports` (**Instances → Edit → Extra
published ports**, one `host[:container][/tcp|udp]` per line), published on the bind IP:

```yaml
docker:
  extra_ports:
    - { host: 17994, container: 17993, proto: tcp }   # PalDefender API alias
```

- `container` defaults to `host` and `proto` defaults to `tcp`. Each list fully replaces the
  previous one: send `[]` or `null` to clear it.
- PalDefender uses a separate REST port, normally `17993` inside the container.
  The panel reaches it internally. The example above publishes it on host port `17994`
  for external clients. Keep it private when only the panel needs it.
- An extra port that republishes the REST API's or RCON's container port needs the same
  acknowledgement as exposing them directly.
- Published ports bypass host firewalls on `0.0.0.0` binds. Use a bind IP or a firewall rule on
  `DOCKER-USER` to narrow them.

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
    │   ├── Pal/Binaries/Win64/          # server exe, UE4SS (flat), native mods (PalDefender)
    │   ├── Pal/Binaries/Win64/Mods/     # UE4SS Lua mods + mods.txt
    │   ├── Pal/Content/Paks/~mods/      # .pak asset mods
    │   ├── Pal/Content/Paks/LogicMods/  # UE4SS Blueprint .pak mods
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
sees (the Proton prefix stays in the container's own layer).
The panel passes its own uid/gid to game containers as `PUID/PGID` so the bind-mounted tree
stays writable by both sides. A root-run panel maps those to 1000 (the game image refuses to run
as root), and bind-mount sources are translated to their host-side locations when the panel itself
runs in a container.

## Networking and worlds

- **Publish ports on one interface**: set an instance's `Bind IP` (Instances → Edit) to pin its
  Public ports to that address — e.g. your tailscale IP. Left blank they are published on every
  interface, and Docker's port publishing bypasses host firewalls. See
  [Network exposure per instance](#network-exposure-per-instance).
- **Import a world**: upload a zip containing `SaveGames/0/<GUID>/…` (Saves → *Import world zip*,
  or `opctl saves import world.zip`). The GUID is auto-detected from the archive's
  `GameUserSettings.ini` (`DedicatedServerName=`) or its folder name. The world is only added to the
  list: the active world and its settings stay as they are. A GUID that already exists is replaced
  only after you confirm (`--replace` in `opctl`), and the old world is archived first.
- **Several worlds on one server**: Saves → *New world* or *Switch* (`opctl saves new "Event"`,
  `opctl saves switch "Event"`). The panel stops the server, archives the current world (Backups →
  Archives), points `DedicatedServerName=` at the other one and starts again. Each world has its own
  `PalWorldSettings.ini`, swapped on every switch; a world loaded for the first time gets a copy of
  the current one. Mods, whitelist, bans and `Engine.ini` are shared. Names and the stored settings
  live in the instance's `worlds.yaml` and `worlds/`.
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
docker exec omnipal opctl saves                     # worlds and which one is active
docker exec omnipal opctl saves switch "Event week 1"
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
whitelist. **Entries with a userId now match only that account.** The name alongside it is
a display label. Name-only entries still match case-insensitively and can be spoofed. Add a name
with the player's userId to convert a name-only entry to an account entry. There is an
unavoidable window between join and kick. For hardened in-server alternatives see PalDefender's
own whitelist, which you can install as a native mod and configure through Files.

## Updates

**Restart never updates the game.** It reuses the installed files. To get a new Palworld build:

- **Update** (the **Game Updates** page for the selected instance; the Update button on each
  instance card; the Dashboard/Console controls; `POST /api/v1/server/update`; or `opctl update`)
  saves and stops the server, downloads the build in a one-off container of the game image with the
  instance's `game/` mounted, then starts the server again. The update dialog shows Steam's QR code
  or Steam Guard prompt live and lets you abort. The console and the action report the old and new
  build ids. If the download fails or is aborted, the installed build is started so the world stays
  up, and the action is marked failed with Steam's own reason and what to do about it.
- **Update before each start** (on by default) checks steamcmd.net before every start and restart
  (manual or scheduled) and updates first only when a newer build is out.
- **Automatic updates** (off by default) checks every N minutes while the server runs and updates
  once nobody is online. After a patch, players on the new client can't join the old build, so the
  server usually empties by itself. Failed runs are retried with doubling pauses (up to 6 h).

### Steam login

Steam often refuses anonymous sessions the manifest of a brand-new build for hours after a patch
(`Access Denied` → `state is 0x6`). Any Steam account avoids that, including a free one. An update
can log in in several ways:

| Login | Tool | What is stored |
|---|---|---|
| **Steam sign-in** (*Settings › Game Updates*: QR code or password + Steam Guard) | DepotDownloader | only Steam's sign-in token, in the panel-private `steam-session/` |
| **QR code, this update** (scan with the Steam app) | DepotDownloader | nothing (administrators may make it the panel's sign-in) |
| **Account and password, this update** | DepotDownloader | nothing (administrators may make it the panel's sign-in) |
| **Saved account** (*Instances › Edit › Steam login*) | SteamCMD | the password in `instances.yaml`; SteamCMD's cache in `instances/<id>/steamcmd-login/` |
| **Anonymous** | SteamCMD | nothing |

*Automatic* (what unattended updates use) picks the saved account, then the Steam sign-in, then
anonymous. SteamCMD has no QR login, so the QR code and the remembered sign-in use the
DepotDownloader shipped in the game image. An unattended update that hits a Steam prompt stops
instead of waiting, and the installed build starts. Signing in runs while the servers keep running
and checks that the account can fetch the current build. Sign out under *Settings › Game Updates*
(`DELETE /api/v1/steam/session`).

**Who can do what.** The Game Updates page shows only the selected instance. Updating it, and
following a running update (its log and QR code), needs `SERVER_MANAGE` on that instance; viewers
with `SERVER_VIEW` see the builds and the last result. *Settings › Game Updates* (every instance at
once) and the panel's Steam sign-in need the global `SETTINGS_EDIT` grant, and so does making a
one-time login the panel's sign-in; an instance access entry never grants it. Others see only that
a sign-in exists, not its account. The sign-in token is mounted only into jobs that use it, and
those always run the panel's own image, never an instance's custom one. The audit trail records
the login method, never a password or Steam Guard code. Passwords and codes reach the job containers only through the
environment or stdin, never their command line.

psp's own `UPDATE_ON_BOOT` and `AUTO_UPDATE_*` stay off. Its boot-time update deletes the installed
manifest before downloading and can only log in anonymously. The Dashboard tile and the Game updates
card compare the installed build (from the Steam manifest) with the latest public build via
steamcmd.net.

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
UE4SS writes its own log to `Pal/Binaries/Win64/UE4SS.log` — the Console page's *UE4SS log* tab
tails it. PalDefender's own logs are on PalDefender › Logs: the newest `PalDefender/Logs/*.log`,
or the REST API log (`Logs/RESTAPI/`) on builds that write one. Scroll up to hold the displayed
lines while output continues. Use **Jump to latest** to resume. The console and file logs
keep the text you were reading even if it falls out of the live buffer. File logs require
`FILES_VIEW` on the selected server.

## Restarts

Palworld's REST API starts answering **before** its world has finished loading, so "REST
answered" was never proof that a server is up. The panel therefore:

- keeps an instance `starting` (or `restarting`) until the game REST API has answered steadily
  for a settle window (30 s by default; *Settings › Server › World-ready settle*), and only then
  marks it `running`;
- relays nothing through `/server/rest/*` until then: a call during a start, restart or stop is
  refused with `503` + `Retry-After`, and with `409` while the server is simply off — so a
  verify-loop after a restart can no longer be served the old world's numbers;
- reports lifecycle actions as accepted, not done. `POST /server/action` (and
  `/instances/{id}/action`) answer with `action_id`, `state` (`running` until the readiness probe
  closes it, then `done` or `failed` with a message) and `players_online`, and `/server/status`
  keeps reporting the action. `state: "running"` is a success for the caller — the request was
  accepted and is being carried out.

**Scheduled restart** (*Restart Schedule*, next to *Backups*): every N hours or minutes counted on the wall clock
of a time zone you pick (your browser's by default), from one time of day. "Every 6 hours
starting at 2 PM" restarts at 14:00, 20:00, 02:00 and 08:00 there; daylight-saving changes keep
2 PM meaning 2 PM. Palworld gets a `save` first, players get in-game warnings (10, 5 and 1
minutes before by default), and a slot that arrives while the server is stopped — or still
booting — is skipped. The schedule follows the clock: a manual restart does not push the next
slot out.

Ports: an instance publishes exactly its game port and its query port, so only those two have to
differ between instances — neighbouring ports are free for the next server.

## PalDefender

Everything below exists only when `Pal/Binaries/Win64/PalDefender.dll` is present; otherwise the
API answers 404 and the page is not offered. The mod loads through a proxy DLL beside it
(`d3d9.dll` or `version.dll`) — without that file it is installed but will not load, and the
section's overview says so. Each area is its own page under `/paldefender/` (a tab row links
them), so a page loads only its own data and can be linked to. Its own routes are `/v1/pdapi/*` (not the game's `/v1/api/*`), Bearer-token
authenticated, on port 17993 by default, and not published unless you list the port in
`docker.extra_ports` (see [Ports](#ports)): the panel itself reaches them from inside the container.

- **Overview**: what is installed, whether the game will load it, a REST connection test, and
  the way into every other page.
- **REST API page**: `RESTConfig.json` (`Enabled`, `Port`; every other key the mod wrote is kept),
  token files (create — the secret is shown once — list, delete), and a connection test that
  tells a disabled API, an unloaded token, a missing permission and a wrong port apart, where the
  mod itself answers 404 for all of them.
- **Proxy**: `GET|POST /api/v1/server/rest/pdapi/<route>` forwards to the mod with the panel's
  own token (or the first token that carries the permission a route needs). Each route maps to a
  panel permission — `players` → `PLAYERS_VIEW`, `kick/<id>` → `PLAYERS_KICK`,
  `ban`/`banip`/`unban*` → `PLAYERS_BAN`, `Broadcast`/`Alert`/`SendPlayerMessage` →
  `CONSOLE_SEND`, `give/*`, `summon/*`, `learntech`, `deletebase`, `ReloadConfig` →
  `MODS_MANAGE` — so a shared instance cannot do more through the panel than the panel allows.
- **Players**: every player the mod knows, online or saved, with guild, status and world/map
  coordinates — the game REST API only ever lists who is online right now.
- **Moderation**: kick, ban (optionally by IP too), unban and IP bans, plus the mod's
  `Banlist.json`.
- **Messages**: a broadcast to everyone, an alert shown prominently on screen, and direct
  messages to one or more players.
- **MOTD**: the lines a player is sent when they join, with the mod's `{Placeholder}` values
  picked from a list and a live preview.
- **Commands** includes the [PalDefender command reference](https://ultimeit.github.io/PalDefender/Commands/),
  a searchable builder, pasted lines, previews and session history. Chat-only commands are marked.
  Select a player from either roster or enter their platform ID. Try `/give steam_1 Gold Coin 10`,
  `/giveitems steam_1 "Gold Coin":50 Sword:1`, `/tp steam_1 gdk_2`, or `/tp steam_1 Hill of Beginnings`
  with your own IDs. In bundles, quote names with spaces to keep them together as one item.
  A travel point uses approximate map X and Y, leaving ground height to the mod.
  **Level** calculates the difference between current total XP and the target threshold, then previews a
  positive `/give_exp` grant. Enter total XP manually or use **Read player XP** when
  [player progression](https://ultimeit.github.io/PalDefender/RESTAPI/Endpoints/progression/)
  is available. The panel checks the returned ID, level and XP range. Custom XP rules and server
  caps can change the result. Enabling RCON requires a restart. Paste with or without the chat
  slash. Preview and History show the actual RCON text, such as `givepal steam_1 WeaselDragon 25`.
  Run `getrconcmds` to check which commands the installed build supports. If that returns
  `Unknown command`, check the startup log for PalDefender and verify its `RCONbase64` setting.
- **Settings**: its `Config.json` (anti-cheat enforcement, logging, announcements, admin
  whitelist, gameplay limits, anti-cheat switches, Discord webhooks) edited by key with every
  value kept in its type. The mod writes this file back itself; reload or restart after saving.
- **Logs**: its main log and, on builds that write one, the REST API log.
- **Pals**: templates, summons and import rules, plus "give a template to a player" and
  "summon at coordinates".

### Command data

The panel bundles an offline English index generated from [PalStudio](https://github.com/oMaN-Rod/PalStudio)
(GPL-3.0, see its license for project terms). The index includes game IDs and names, cumulative
player XP and map coordinates derived with PalStudio's coordinate conversion. Palworld assets and
game data belong to their respective owners. No save files or network lookups are required.
Refresh the snapshot from a local PalStudio checkout with
`python3 scripts/import_palstudio.py /path/to/PalStudio/data/json` and rebuild the panel.
Edit [commands.json](backend/omnipal-api/src/api/pd_commands/commands.json) to update forms and
choices. The API, command builder, CLI and MCP tools share this catalog.

### Agents, CLI and MCP

Start at **Settings → Security → API keys**. New keys in the panel default to read-only access
for 30 days. Use a separate account with the minimum needed instance permissions. Set `OP_URL`
to the panel origin and provide `OP_TOKEN` from a secret store. Use HTTPS outside localhost.
A read-only key works for GET requests. Previews use POST and need a full key or a login JWT.

The [agent skill](frontend/static/skills/omnipal/SKILL.md) is available through
`.agents/skills/omnipal` in this checkout and at `/skills/omnipal/SKILL.md` on the panel.
For another client, put the downloaded file in its `omnipal` skill folder. API discovery works
without a login at `/api-docs`, `/openapi.json` and `/api/v1?q=paldefender`. Use
`GET /auth/me` for the current key scope and `GET /instances` for IDs and permissions. Supply
`X-Instance` explicitly. For example, set an instance ID in `OP_INSTANCE` to try these previews on a default installation.

```sh
opctl -i "$OP_INSTANCE" pd lookup pal Chillet
opctl -i "$OP_INSTANCE" pd preview '/give steam_1 Gold Coin 10'
opctl -i "$OP_INSTANCE" pd preview '{"name":"level","args":{"player":"steam_1","level":3,"current_xp":65}}'

curl -fsS "$OP_URL/api/v1/paldefender/command/preview" \
  -H "Authorization: Bearer $OP_TOKEN" -H "X-Instance: $OP_INSTANCE" \
  -H "Content-Type: application/json" \
  --data '{"name":"tp","args":{"player":"steam_1","location":"FTPoint23"}}'
```

Preview requires `MODS_VIEW` and an installed mod. It works offline. Check the returned
`command`, `rcon_command`, `notes`, `known` and `destructive` fields. The panel removes the
chat slash before optional Base64 encoding. To execute, send the reviewed line in
`{"command":"<line>"}` to `POST /paldefender/command` or use `opctl -i "$OP_INSTANCE" pd send '<line>'`.
This requires `MODS_MANAGE` and working RCON. **Destructive commands now require `"confirm":true`
or the CLI flag `--confirm`.** Check `ok`, `result` and `output`. An empty reply or timeout leaves
the effect uncertain. Verify in game before repeating a grant.

For optional local MCP tools, configure the client to launch `uv` with arguments
`["run", "/absolute/path/to/omnipal_mcp.py"]` and pass the same environment. Download
[the script](frontend/static/skills/omnipal/scripts/omnipal_mcp.py) at
`/skills/omnipal/scripts/omnipal_mcp.py`. It uses stdio and exposes `instances`, `status`,
`players`, `console_tail`, `commands`, `lookup` and `preview`. All changes go through the
panel API. Set `OP_API_PREFIX` for the CLI and MCP if the deployment uses a custom prefix.

## API

Everything the UI does is plain HTTP under `/api/v1` (bearer JWT from `POST /auth/login`, or a
personal API key via `X-API-User` + `X-API-Key`). Sign in with
`{"username": "Admin", "password": "<ADMIN_PASSWORD>"}` and send the returned token as
`Authorization: Bearer <token>`. Usernames are case-sensitive: the seeded account is `Admin`,
not `admin`. The raw `ADMIN_PASSWORD` is not a bearer token and is refused as
"Invalid or expired token". Discovery: `GET /api/v1` (route list),
`/openapi.json`, and the human overview at `/api-docs`. Instance-scoped calls take
`X-Instance: <id>`. Families: `auth`, `roles`, `server` (status/action/version/rest proxy/update),
`console` (WS + tail + announce), `performance`, `players`, `whitelist`, `worldsettings`,
`engine`, `mods`, `saves`, `backups`, `files`, `instances`, `host`, `audit`, `settings`, and
`paldefender` (only when the mod is installed).

Permissions are resolved per instance: `GET /instances` returns, for each instance, the
`permissions` the signed-in account holds **there** (ownership and access entries included).
Scripts deciding what to show or allow should read that list, not the global role — an instance
owner holding the plain "user" role may restart the server and edit its backup schedule even
though `SETTINGS_EDIT` is not among their global permissions.

Settings follows the same rule: the palette and API keys are everyone's own, the supervisor and
the restart schedule belong to the active instance, and `GET /settings` answers every signed-in
account with the non-sensitive part of the panel configuration (the full file, with its paths
and bind address, needs `SETTINGS_VIEW`).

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
- `frontend` — SvelteKit + Tailwind v4 + Skeleton, in PalStudio's design system: the palettes
  (`frontend/src/themes/*.css`) and the shared design layer at the top of
  `frontend/src/app.css` are copied from PalStudio and can be re-synced by copying again; the
  panel's own additions live below the `END PalStudio design layer` marker

## Credits & licenses

- [psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server) — the game image; OmniPal
  is built on it (MIT upstream, vendored unmodified under `deploy/palworld/`).
- [UESave](https://github.com/trumank/uesave) / [oMaN-Rod/uesave-rs](https://github.com/oMaN-Rod/uesave-rs)
  — GVAS parsing for save facts (used under its upstream license).
- OmniPal itself is distributed under **GPL-3.0-only** (see `LICENSE`).

## License

GPL-3.0-only; see [LICENSE](LICENSE).
