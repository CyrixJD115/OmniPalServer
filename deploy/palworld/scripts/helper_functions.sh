#!/bin/bash
# This file contains functions which can be used in multiple scripts

# Checks if a given path is a directory
dirExists() {
    local path="$1"
    local return_val=0
    if ! [ -d "${path}" ]; then
        echo "${path} does not exist."
        return_val=1
    fi
    return "$return_val"
}

# Checks if a given path is a regular file
fileExists() {
    local path="$1"
    local return_val=0
    if ! [ -f "${path}" ]; then
        echo "${path} does not exist."
        return_val=1
    fi
    return "$return_val"
}

# Checks if a given path exists and is readable
isReadable() {
    local path="$1"
    local return_val=0
    if ! [ -e "${path}" ]; then
        echo "${path} is not readable."
        return_val=1
    fi
    return "$return_val"
}

# Checks if a given path is writable
isWritable() {
    local path="$1"
    local return_val=0
    if [ -d "${path}" ]; then
        temp_file=$(mktemp -q -p "${path}")
        if [ -n "${temp_file}" ]; then
            rm -f "${temp_file}"
        else
            echo "${path} is not writable."
            return_val=1
        fi
    elif ! [ -w "${path}" ]; then
        echo "${path} is not writable."
        return_val=1
    fi
    return "$return_val"
}

# Checks if a given path is executable
isExecutable() {
    local path="$1"
    local return_val=0
    if ! [ -x "${path}" ]; then
        echo "${path} is not executable."
        return_val=1
    fi
    return "$return_val"
}

isTrue() {
    if [[ "${1,,}" =~ (true|on|1) ]]; then return 0; fi
    return 1
}

PlayerLogging_isEnabled() {
    isTrue "${ENABLE_PLAYER_LOGGING}" && [[ "${PLAYER_LOGGING_POLL_PERIOD}" =~ ^[0-9]+$ ]] && isTrue "${REST_API_ENABLED}"
}

# Convert player list from JSON format
convert_JSON_to_CSV_players() {
    echo 'name,playeruid,steamid'
    echo -n "${1}" | \
        jq -r '.players[] | [ .name, .playerId, .userId ] | @csv' | \
        sed -re 's/"None"/"00000000000000000000000000000000"/' \
        -re 's/"steam_/"/' \
        -re 's/"//g'
}

# Lists players
get_players_list() {
    if isTrue "${REST_API_ENABLED}"; then
        convert_JSON_to_CSV_players "$(REST_API players)"
        return 0
    fi
    return 1
}

# Checks how many players are currently connected
get_player_count() {
    local player_list
    local return_val=0
    if ! player_list=$(get_players_list); then
        return_val=1
    fi
    echo -n "${player_list}" | wc -l
    return "$return_val"
}

#
# Log Definitions
#
export LINE=$'\n'
export RESET=$'\033[0m'
export WhiteText=$'\033[0;37m'
export RedBoldText=$'\033[1;31m'
export GreenBoldText=$'\033[1;32m'
export YellowBoldText=$'\033[1;33m'
export CyanBoldText=$'\033[1;36m'

PalServerLog_fifo="/home/steam/server/.palserver_log_fifo"

LogInfo() {
    Log "$1" "$WhiteText" "INFO"
}
LogWarn() {
    Log "$1" "$YellowBoldText" "WARN"
    LogFlush
}
LogError() {
    Log "$1" "$RedBoldText" "ERROR"
    LogFlush
}
LogSuccess() {
    Log "$1" "$GreenBoldText" "SUCCESS"
    LogFlush
}
LogAction() {
    Log "****$1****" "$CyanBoldText" "ACTION"
    LogFlush
}
LogFlush() {
    if [ -p "${PalServerLog_fifo}" ]; then
        if ! timeout 1s echo "LOG_FLUSH" > "${PalServerLog_fifo}"; then
            echo "WARNING: Failed to flush log to FIFO" >&2
        fi
    fi
}
Log() {
    local message="$1"
    local color="$2"
    local level="$3"
    local now timestamp
    now="$(date +"%s")"
    printf -v timestamp '%(%Y-%m-%d %H:%M:%S)T' "$now"
    local type="${LOG_FORMAT_TYPE,,}"
    local formatted_message=""

    if isTrue "${LOG_FILTER_ENABLED}" && [[ "${type}" =~ ^(json|logfmt|colored|plain)$ ]]; then
        formatted_message=$(printf '%s' "[${timestamp}] [${level^^}] ${color}${message}${RESET}")
    else
        formatted_message=$(printf '%s' "${color}${message}${RESET}")
    fi

    if [ -p "${PalServerLog_fifo}" ]; then
        if ! timeout 1s echo "LOG:${formatted_message}" > "${PalServerLog_fifo}"; then
            echo "${formatted_message}"
        fi
    else
        echo "${formatted_message}"
    fi
}

# Send Discord Message
DiscordMessage() {
  local title="$1"
  local message="$2"
  local level="$3"
  local enabled="$4"
  local webhook_url="$5"
  if [ -z "$level" ]; then
    level="info"
  fi
  if [ -n "${DISCORD_WEBHOOK_URL}" ]; then
    /home/steam/server/discord.sh "$title" "$message" "$level" "$enabled" "$webhook_url" &
  fi
}

# REST API Call
REST_API() {
    local -r api="${1}"
    local -r data="${2}"
    local -r url="http://localhost:${REST_API_PORT}/v1/api/${api}"
    local -r accept="Accept: application/json"
    local -r userpass="admin:${ADMIN_PASSWORD}"
    local -r post_api="save|stop"
    local -r down_api="shutdown|stop"
    local -i result=0
    if [ "${data}" = "" ] && [[ ! ${api} =~ ${post_api} ]]; then
        curl -s -L -X GET  "${url}" -H "${accept}" -u "${userpass}"
        result=$?
    else
        curl -s -L -X POST "${url}" -H "${accept}" -u "${userpass}" --json "${data}"
        result=$?
    fi
    return ${result}
}

# Broadcast in game
broadcast_command() {
    local return_val=0
    if isTrue "${REST_API_ENABLED}"; then
        local json="{\"message\":\"${1}\"}" result
        result="$(REST_API announce "${json}")"
        if [ ! "${result}" = "OK" ]; then
            return_val=1
        fi
        return "$return_val"
    fi
    return 1
}

# Saves the server
save_server() {
    local return_val=0
    if ! REST_API save; then
        return_val=1
    fi
    return "$return_val"
}

# Saves then shutdowns the server
shutdown_server() {
    local return_val=0
    if save_server; then
        if ! rest-cli shutdown 1 "Shutting down"; then
            return_val=1
        fi
    else
        return_val=1
    fi
    return "$return_val"
}

# Countdown with broadcast warnings
countdown_message() {
    local mtime="$1"
    local message_prefix="$2"
    local return_val=0

    if [ "$(get_player_count)" -gt 0 ]; then
        if [[ "${mtime}" =~ ^[0-9]+$ ]]; then
            for ((i = "${mtime}" ; i > 0 ; i--)); do
                case "$i" in
                    1 )
                        broadcast_command "${message_prefix} in ${i} minute"
                        sleep 30s
                        broadcast_command "${message_prefix} in 30 seconds"
                        sleep 20s
                        broadcast_command "${message_prefix} in 10 seconds"
                        sleep 10s
                        ;;
                    2 )
                        ;&
                    3 )
                        ;&
                    10 )
                        ;&
                    15 )
                        ;&
                    "$mtime" )
                        broadcast_command "${message_prefix} in ${i} minutes"
                        ;&
                    * )
                        sleep 1m
                        if [ "$(get_player_count)" -eq 0 ]; then
                            break
                        fi
                        ;;
                esac
            done
        elif [ -z "${mtime}" ]; then
            return_val=1
        else
            return_val=2
        fi
    fi
    return "$return_val"
}

container_version_check() {
    local current_version
    current_version=$(cat /home/steam/server/GIT_VERSION_TAG)
    LogInfo "Container version: ${current_version}"
}
