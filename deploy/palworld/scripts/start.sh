#!/bin/bash
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

# shellcheck source=scripts/helper_install.sh
source "/home/steam/server/helper_install.sh"

dirExists "/palworld" || exit
isWritable "/palworld" || exit
isExecutable "/palworld" || exit

cd /palworld || exit

IsInstalled
ServerInstalled=$?
if [ "$ServerInstalled" == 1 ]; then
    LogInfo "Server installation not detected."
    LogAction "Starting Installation"
    InstallServer
fi

# Always update on boot if configured
if [ "$ServerInstalled" == 0 ] && [ "${UPDATE_ON_BOOT,,}" == true ]; then
    rm -f /palworld/steamapps/appmanifest_2394010.acf
    InstallServer
fi

# Validate Windows binary exists
WIN64_DIR="/palworld/Pal/Binaries/Win64"
SERVER_EXE="${WIN64_DIR}/PalServer-Win64-Shipping-Cmd.exe"

if ! fileExists "${SERVER_EXE}"; then
    LogError "Server Not Installed Properly — Windows binary not found at ${SERVER_EXE}"
    exit 1
fi

# Initialize Proton prefix if missing (let Proton create it properly)
if [ ! -f "${STEAM_COMPAT_DATA_PATH}/tracked_files" ]; then
    LogInfo "Initializing Proton prefix..."
    mkdir -p "${STEAM_COMPAT_DATA_PATH}"
    "${PROTON}" run true 2>/dev/null || true
fi

# Install UE4SS if enabled
if [ "${ENABLE_UE4SS,,}" = true ]; then
    source /home/steam/server/ue4ss.sh
    install_ue4ss
fi

# Sync native/proxy DLL mods (PalDefender, etc.)
source /home/steam/server/native_mods.sh
sync_native_mods

# Build launch arguments
STARTARGS=()

if [ -n "${PORT}" ]; then
    STARTARGS+=("-port=${PORT}")
fi

if [ -n "${QUERY_PORT}" ]; then
    STARTARGS+=("-queryport=${QUERY_PORT}")
fi

if [ "${COMMUNITY,,}" = true ]; then
    STARTARGS+=("-publiclobby")
fi

if [ "${MULTITHREADING,,}" = true ]; then
    STARTARGS+=("-useperfthreads" "-NoAsyncLoadingThread" "-UseMultithreadForDS" "-NumberOfWorkerThreadsServer=$(nproc --all)")
fi

LogAction "Checking for available container updates"
container_version_check

# Generate game config
if [ "${DISABLE_GENERATE_SETTINGS,,}" = true ]; then
  LogAction "GENERATING CONFIG"
  LogWarn "Env vars will not be applied due to DISABLE_GENERATE_SETTINGS being set to TRUE!"

  # shellcheck disable=SC2143
  if [ ! "$(grep -s '[^[:space:]]' /palworld/Pal/Saved/Config/WindowsServer/PalWorldSettings.ini)" ]; then
      LogAction "GENERATING CONFIG"
      LogInfo "Running server briefly to generate default config files..."
      cd "${WIN64_DIR}" || exit
      timeout --preserve-status 15s "${PROTON}" run ./PalServer-Win64-Shipping-Cmd.exe 1> /dev/null 2>&1
      sleep 5
      cd /palworld || exit
      cp /palworld/DefaultPalWorldSettings.ini /palworld/Pal/Saved/Config/WindowsServer/PalWorldSettings.ini
  fi
else
  LogAction "GENERATING CONFIG"
  LogInfo "Using Env vars to create PalWorldSettings.ini"
  /home/steam/server/compile-settings.sh || exit
fi

if [ "${DISABLE_GENERATE_ENGINE,,}" = false ]; then
    /home/steam/server/compile-engine.sh || exit
fi

LogAction "GENERATING CRONTAB"
truncate -s 0 "/home/steam/server/crontab"

if [ "${BACKUP_ENABLED,,}" = true ]; then
    LogInfo "BACKUP_ENABLED=${BACKUP_ENABLED,,}"
    LogInfo "Adding cronjob for auto backups"
    echo "$BACKUP_CRON_EXPRESSION bash /usr/local/bin/backup" >> "/home/steam/server/crontab"
    supercronic -quiet -test -no-reap "/home/steam/server/crontab" || exit
fi

if [ "${AUTO_UPDATE_ENABLED,,}" = true ] && [ "${UPDATE_ON_BOOT}" = true ]; then
    LogInfo "AUTO_UPDATE_ENABLED=${AUTO_UPDATE_ENABLED,,}"
    LogInfo "Adding cronjob for auto updating"
    echo "$AUTO_UPDATE_CRON_EXPRESSION bash /usr/local/bin/update" >> "/home/steam/server/crontab"
    supercronic -quiet -test -no-reap "/home/steam/server/crontab" || exit
fi

if [ "${AUTO_REBOOT_ENABLED,,}" = true ] && [ "${REST_API_ENABLED,,}" = true ]; then
    LogInfo "AUTO_REBOOT_ENABLED=${AUTO_REBOOT_ENABLED,,}"
    LogInfo "Adding cronjob for auto rebooting via REST API"
    echo "$AUTO_REBOOT_CRON_EXPRESSION bash /home/steam/server/auto_reboot.sh" >> "/home/steam/server/crontab"
    supercronic -quiet -test -no-reap "/home/steam/server/crontab" || exit
fi

if [ -s "/home/steam/server/crontab" ]; then
    supercronic -passthrough-logs -no-reap "/home/steam/server/crontab" &
    LogInfo "Cronjobs started"
else
    LogInfo "No Cronjobs found"
fi

CHILD_PIDS=()
if PlayerLogging_isEnabled; then
    if [[ "$(id -u)" -eq 0 ]]; then
        su steam -c /home/steam/server/player_logging.sh &
    else
        /home/steam/server/player_logging.sh &
    fi
    CHILD_PIDS+=($!)
fi

LogAction "Starting Server (Windows via Proton)"

# Set Wine DLL overrides for UE4SS dwmapi.dll proxy + any native mod proxy DLLs
WINE_OVERRIDES="dwmapi=n,b"
NATIVE_OVERRIDES=$(get_native_mod_overrides)
if [ -n "${NATIVE_OVERRIDES}" ]; then
    WINE_OVERRIDES="${WINE_OVERRIDES};${NATIVE_OVERRIDES}"
fi
export WINEDLLOVERRIDES="${WINE_OVERRIDES}"

DiscordMessage "Start" "${DISCORD_PRE_START_MESSAGE}" "success" "${DISCORD_PRE_START_MESSAGE_ENABLED}" "${DISCORD_PRE_START_MESSAGE_URL}"

# MUST cd into Win64 directory for Proton to work correctly with Palworld
cd "${WIN64_DIR}" || exit
LogInfo "Launching: ${PROTON} run ./PalServer-Win64-Shipping-Cmd.exe ${STARTARGS[*]}"
"${PROTON}" run ./PalServer-Win64-Shipping-Cmd.exe "${STARTARGS[@]}"

LogAction "Ending Server"
if [ ${#CHILD_PIDS[@]} -ne 0 ]; then
    wait "${CHILD_PIDS[@]}"
fi

DiscordMessage "Stop" "${DISCORD_POST_SHUTDOWN_MESSAGE}" "failure" "${DISCORD_POST_SHUTDOWN_MESSAGE_ENABLED}" "${DISCORD_POST_SHUTDOWN_MESSAGE_URL}"
exit 0
