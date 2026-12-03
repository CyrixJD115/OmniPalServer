#!/bin/bash
# UE4SS installation and configuration for Windows Palworld server
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

UE4SS_DIR="/palworld/Pal/Binaries/Win64"

install_ue4ss() {
    local ue4ss_url="https://github.com/UE4SS-RE/RE-UE4SS/releases/download/v${UE4SS_VERSION}/UE4SS_v${UE4SS_VERSION}.zip"
    local tmp_zip="/tmp/ue4ss.zip"
    local mods_dir="${UE4SS_DIR}/Mods"
    local logicmods_dir="/palworld/Pal/Content/Paks/LogicMods"
    local needs_install=false

    # Check if UE4SS core files are missing
    if [ ! -f "${UE4SS_DIR}/UE4SS.dll" ] || [ ! -f "${UE4SS_DIR}/dwmapi.dll" ]; then
        needs_install=true
    fi

    # Check if Mods dir is empty (e.g. fresh bind mount)
    if [ ! -f "${mods_dir}/mods.txt" ]; then
        needs_install=true
    fi

    # Force update if requested
    if [ "${UE4SS_FORCE_UPDATE,,}" = "true" ]; then
        needs_install=true
    fi

    if [ "${needs_install}" = "false" ]; then
        LogInfo "UE4SS already installed (v${UE4SS_VERSION}). Set UE4SS_FORCE_UPDATE=true to re-download."
        return 0
    fi

    LogAction "Installing UE4SS v${UE4SS_VERSION}"

    LogInfo "Downloading UE4SS from ${ue4ss_url}"
    if ! wget -q "${ue4ss_url}" -O "${tmp_zip}"; then
        LogError "Failed to download UE4SS v${UE4SS_VERSION}"
        return 1
    fi

    LogInfo "Extracting UE4SS to ${UE4SS_DIR}/"
    if ! unzip -o "${tmp_zip}" -d "${UE4SS_DIR}/"; then
        LogError "Failed to extract UE4SS"
        rm -f "${tmp_zip}"
        return 1
    fi
    rm -f "${tmp_zip}"

    # Ensure LogicMods directory exists (may be a bind mount)
    mkdir -p "${logicmods_dir}"

    # Apply safe defaults for headless Docker environment
    configure_ue4ss_defaults

    LogSuccess "UE4SS v${UE4SS_VERSION} installed successfully"
    return 0
}

configure_ue4ss_defaults() {
    local settings_file="${UE4SS_DIR}/UE4SS-settings.ini"

    if [ ! -f "${settings_file}" ]; then
        LogWarn "UE4SS-settings.ini not found, skipping configuration"
        return 0
    fi

    LogInfo "Applying UE4SS safe defaults for Docker environment"

    # Disable GUI console (no display in Docker)
    sed -i 's/^GuiConsoleEnabled\s*=.*/GuiConsoleEnabled = 0/' "${settings_file}"

    # Enable text console for log output
    sed -i 's/^ConsoleEnabled\s*=.*/ConsoleEnabled = 1/' "${settings_file}"

    # Disable UObject array cache (critical for stability under Wine/Proton)
    sed -i 's/^bUseUObjectArrayCache\s*=.*/bUseUObjectArrayCache = false/' "${settings_file}"

    LogInfo "UE4SS configured: GuiConsoleEnabled=0, ConsoleEnabled=1, bUseUObjectArrayCache=false"
}
