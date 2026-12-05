#!/bin/bash
# UE4SS installation and configuration for Windows Palworld server
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

# Overridable for testing; the container layout is fixed otherwise.
UE4SS_DIR="${UE4SS_DIR:-/palworld/Pal/Binaries/Win64}"

install_ue4ss() {
    local ue4ss_url="https://github.com/UE4SS-RE/RE-UE4SS/releases/download/v${UE4SS_VERSION}/UE4SS_v${UE4SS_VERSION}.zip"
    local tmp_zip="/tmp/ue4ss.zip"
    local mods_dir="${UE4SS_DIR}/Mods"
    local logicmods_dir="/palworld/Pal/Content/Paks/LogicMods"
    local marker="${UE4SS_DIR}/.ue4ss-version"
    local needs_install=false
    local installed_version=""
    [ -f "${marker}" ] && installed_version="$(cat "${marker}" 2>/dev/null | tr -d '[:space:]')"

    # Core files present?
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

    # A version switch (including the first boot after upgrading from an
    # install that predates the marker) always reinstalls.
    if [ "${installed_version}" != "${UE4SS_VERSION}" ]; then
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

    # Back up the files this install will replace, named after the version
    # they came from, so an operator can always roll back (one dir, replaced
    # on the next install — never grows unbounded).
    if [ -f "${UE4SS_DIR}/UE4SS.dll" ]; then
        local backup_dir="${UE4SS_DIR}/ue4ss-${installed_version:-previous}-backup"
        rm -rf "${backup_dir}"
        mkdir -p "${backup_dir}"
        # shellcheck disable=SC2045
        for f in UE4SS.dll UE4SS-settings.ini dwmapi.dll version.dll MemberVariableLayout.ini; do
            [ -f "${UE4SS_DIR}/${f}" ] && cp -p "${UE4SS_DIR}/${f}" "${backup_dir}/"
        done
        LogInfo "Previous UE4SS files backed up to ${backup_dir}"
    fi

    LogInfo "Extracting UE4SS v${UE4SS_VERSION} to ${UE4SS_DIR}/"
    local tmp_extract="/tmp/ue4ss-pkg"
    rm -rf "${tmp_extract}"
    mkdir -p "${tmp_extract}"
    if ! unzip -q -o "${tmp_zip}" -d "${tmp_extract}/"; then
        LogError "Failed to extract UE4SS"
        rm -f "${tmp_zip}"
        rm -rf "${tmp_extract}"
        return 1
    fi
    rm -f "${tmp_zip}"

    # Layouts: v3.x ships FLAT (UE4SS.dll, dwmapi.dll, UE4SS-settings.ini and
    # Mods/ at the zip root); v4.x ships everything under an `ue4ss/` folder.
    # Normalise both onto Win64/ — the game loads the proxy + UE4SS.dll from
    # the Win64 root, wherever the zip nested them.
    local pkg_root="${tmp_extract}"
    if [ -f "${tmp_extract}/ue4ss/UE4SS.dll" ]; then
        pkg_root="${tmp_extract}/ue4ss"
    fi

    # Preserve the operator's mods.txt: the stock Mods/ tree ships its own
    # mods.txt and a naive copy would wipe every mod entry.
    local mods_keep="/tmp/mods.txt.keep"
    if [ -f "${mods_dir}/mods.txt" ]; then
        cp "${mods_dir}/mods.txt" "${mods_keep}"
    fi
    # Core files to the Win64 root (the trio UE4SS ships, plus any other
    # root-level proxy/helper dlls the package carries).
    # shellcheck disable=SC2045
    for f in $(cd "${pkg_root}" && ls -1 | grep -E '\.(dll|ini)$'); do
        if ! cp -p "${pkg_root}/${f}" "${UE4SS_DIR}/"; then
            LogError "Failed to install ${f}"
            rm -rf "${tmp_extract}"
            return 1
        fi
    done
    # Stock mod folders (mods.txt itself is restored right after).
    if [ -d "${pkg_root}/Mods" ]; then
        mkdir -p "${mods_dir}" || { rm -rf "${tmp_extract}"; return 1; }
        cp -R "${pkg_root}/Mods/." "${mods_dir}/"
    fi
    if [ -f "${mods_keep}" ]; then
        cp "${mods_keep}" "${mods_dir}/mods.txt"
        rm -f "${mods_keep}"
    fi

    # The install is only real when the game actually has the pair it loads.
    if [ ! -f "${UE4SS_DIR}/UE4SS.dll" ] || [ ! -f "${UE4SS_DIR}/dwmapi.dll" ]; then
        LogError "UE4SS install incomplete: UE4SS.dll/dwmapi.dll missing after extraction"
        rm -rf "${tmp_extract}"
        return 1
    fi

    # UE4SS v4+ for Palworld refuses to start native mods without the
    # Palworld-specific object layout map (it is NOT in the vanilla zip).
    local major="${UE4SS_VERSION%%.*}"
    if [ "${major}" -ge 4 ]; then
        local layout_url="https://raw.githubusercontent.com/PalworldModding/UsefulFiles/master/MemberVariableLayout.ini"
        LogInfo "Downloading Palworld MemberVariableLayout.ini"
        if ! wget -q "${layout_url}" -O "${UE4SS_DIR}/MemberVariableLayout.ini"; then
            LogError "Failed to download MemberVariableLayout.ini — native mods will refuse to start"
            rm -rf "${tmp_extract}"
            return 1
        fi
    fi
    rm -rf "${tmp_extract}"

    # Ensure LogicMods directory exists (may be a bind mount)
    mkdir -p "${logicmods_dir}"

    # Record what actually landed so version switches reinstall (see above).
    printf '%s' "${UE4SS_VERSION}" > "${marker}"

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
