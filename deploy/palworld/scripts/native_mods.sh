#!/bin/bash
# Native / proxy-DLL mods (PalDefender and friends) live exactly where a
# bare-metal server keeps them: loose in Pal/Binaries/Win64, next to the
# server executable. Nothing is copied at boot. This script only turns the
# proxy DLLs present there into the WINEDLLOVERRIDES entries Proton needs to
# load them instead of its builtins.
#
# Keep the proxy list in step with PROXY_DLLS in
# backend/omnipal-server/src/palworld/ue4ss.rs.
#
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

WIN64_DIR="/palworld/Pal/Binaries/Win64"
NATIVE_MODS_OVERRIDES=""

sync_native_mods() {
    NATIVE_MODS_OVERRIDES=""
    [ -d "${WIN64_DIR}" ] || return 0
    local dll_name
    for dll_name in d3d9 d3d11 dinput8 dxgi winhttp version winmm xinput1_3; do
        # Case-insensitive: mods ship D3D9.dll as often as d3d9.dll.
        if find "${WIN64_DIR}" -maxdepth 1 -type f -iname "${dll_name}.dll" | grep -q .; then
            NATIVE_MODS_OVERRIDES="${NATIVE_MODS_OVERRIDES:+${NATIVE_MODS_OVERRIDES};}${dll_name}=n,b"
            LogInfo "Native mod proxy found: ${dll_name}.dll (override ${dll_name}=n,b)"
        fi
    done
    return 0
}

# Returns the WINEDLLOVERRIDES string for native mods (call after sync_native_mods)
get_native_mod_overrides() {
    echo "${NATIVE_MODS_OVERRIDES}"
}
