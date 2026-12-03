#!/bin/bash
# Sync native/proxy DLL mods into Win64 directory
# These are mods like PalDefender that place DLLs directly alongside the server binary.
# Users place mod files in /palworld/nativemods/ (bind-mounted from ./nativemods/).
# This script copies them into Win64 on each boot and builds the WINEDLLOVERRIDES string.
#
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

NATIVE_MODS_DIR="/palworld/nativemods"
WIN64_DIR="/palworld/Pal/Binaries/Win64"
NATIVE_MODS_OVERRIDES=""

sync_native_mods() {
    if [ ! -d "${NATIVE_MODS_DIR}" ]; then
        LogInfo "No nativemods directory found, skipping native mod sync"
        return 0
    fi

    local file_count
    file_count=$(find "${NATIVE_MODS_DIR}" -maxdepth 1 -type f \( -name "*.dll" -o -name "*.ini" -o -name "*.cfg" -o -name "*.txt" -o -name "*.json" \) 2>/dev/null | wc -l)

    # Also count subdirectories (mod config folders like PalDefender/)
    local dir_count
    dir_count=$(find "${NATIVE_MODS_DIR}" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | wc -l)

    if [ "${file_count}" -eq 0 ] && [ "${dir_count}" -eq 0 ]; then
        LogInfo "No native mods found in ${NATIVE_MODS_DIR}"
        return 0
    fi

    LogAction "Syncing native mods to Win64"

    # Copy all files from nativemods/ into Win64/
    local copied=0
    for file in "${NATIVE_MODS_DIR}"/*; do
        [ -e "${file}" ] || continue
        local basename
        basename=$(basename "${file}")

        if [ -d "${file}" ]; then
            # Copy directories (mod config folders) recursively
            cp -r "${file}" "${WIN64_DIR}/${basename}"
            LogInfo "  Synced directory: ${basename}/"
            copied=$((copied + 1))
        elif [ -f "${file}" ]; then
            cp -f "${file}" "${WIN64_DIR}/${basename}"
            LogInfo "  Synced file: ${basename}"
            copied=$((copied + 1))

            # Build WINEDLLOVERRIDES for proxy DLLs (strip .dll extension)
            if [[ "${basename}" == *.dll ]]; then
                local dll_name="${basename%.dll}"
                # Skip the main mod DLL (e.g., PalDefender.dll) — only add proxy DLLs
                # Common proxy DLLs: d3d9, d3d11, dinput8, dxgi, winhttp, version, winmm
                case "${dll_name}" in
                    d3d9|d3d11|dinput8|dxgi|winhttp|version|winmm|xinput1_3)
                        if [ -n "${NATIVE_MODS_OVERRIDES}" ]; then
                            NATIVE_MODS_OVERRIDES="${NATIVE_MODS_OVERRIDES};${dll_name}=n,b"
                        else
                            NATIVE_MODS_OVERRIDES="${dll_name}=n,b"
                        fi
                        LogInfo "  Added DLL override: ${dll_name}=n,b"
                        ;;
                esac
            fi
        fi
    done

    LogSuccess "Synced ${copied} native mod items to Win64"
    return 0
}

# Returns the WINEDLLOVERRIDES string for native mods (call after sync_native_mods)
get_native_mod_overrides() {
    echo "${NATIVE_MODS_OVERRIDES}"
}
