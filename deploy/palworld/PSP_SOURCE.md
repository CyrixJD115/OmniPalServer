# PSP Source Pin

Everything in this directory is an **unmodified vendored copy** of
[psp-palworld-server](https://github.com/oMaN-Rod/psp-palworld-server) — the
Windows Palworld Dedicated Server image (GE-Proton + UE4SS mod support) that
OmniPal builds and runs. This is the project's declared sole game-server
foundation: OmniPal panels *around* it and never forks its behavior.

| | |
|---|---|
| Upstream | https://github.com/oMaN-Rod/psp-palworld-server |
| Pinned commit | `fa0167a3a0710e9724b64fa7d87034e2cc2d76d0` |
| Vendored files | `Dockerfile`, `docker-compose.yml`, `scripts/` |
| Modifications | **none** — byte-identical to upstream at the pin |

The panel builds this tree into the `omnipal-palworld:psp-<commit>` image
(see `Config::DEFAULT_DOCKER_IMAGE` in `omnipal-core`) whenever the image is
missing, then runs one container per instance:

- game files (SteamCMD download, Proton prefix, UE4SS runtime) in the
  `omnipal-<id>-game` Docker volume mounted at `/palworld`;
- the panel-owned directories bind-mounted exactly like psp's own
  `docker-compose.yml`: `Pal/Saved`, `Pal/Binaries/Win64/Mods`,
  `Pal/Content/Paks/LogicMods`, `nativemods` (plus `steamapps` so the panel
  can read the install manifest);
- `DISABLE_GENERATE_SETTINGS=true` + `DISABLE_GENERATE_ENGINE=true` — the
  panel writes `PalWorldSettings.ini` / `Engine.ini` itself;
- in-game control through the image's own `rest-cli` via `docker exec`.

## Re-syncing upstream

```bash
scripts/sync-psp.sh          # re-vendor at the pinned commit
scripts/sync-psp.sh <commit> # re-vendor at (and re-pin to) another commit
```

The script refuses to run with local modifications in this directory. After
re-syncing, update the pin in:

1. this file,
2. `backend/omnipal-core/src/config/model.rs` (`PSP_COMMIT` and
   `DEFAULT_DOCKER_IMAGE`),
3. `backend/omnipal-server/src/palworld/ue4ss.rs` if the upstream
   `UE4SS_VERSION` pin moved.
