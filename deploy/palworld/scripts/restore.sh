#!/bin/bash
# shellcheck source=scripts/helper_functions.sh
source "/home/steam/server/helper_functions.sh"

BACKUP_DIRECTORY_PATH="/palworld/backups"
RESTORE_PATH="/palworld/Pal"
TMP_SAVE_PATH="/palworld/backups/restore-"$(date +"%Y-%m-%d_%H-%M-%S")

# shellcheck disable=SC2317,SC2329
term_error_handler() {
    LogError "An error occurred during server shutdown."
    exit 1
}

# shellcheck disable=SC2317,SC2329
restore_error_handler() {
    LogError "Error occurred during restore."
    if [ -d "$TMP_SAVE_PATH/Saved" ]; then
        read -rp "I have a backup before recovery can proceed. Do you want to recovery it? (y/n): " RUN_ANSWER
        if [[ ${RUN_ANSWER,,} == "y" ]]; then
            rm -rf "$RESTORE_PATH/Saved"
            mv "$TMP_SAVE_PATH/Saved" "$RESTORE_PATH"
            LogSuccess "Recovery Complete"
        fi
    fi

    LogInfo "Clean up the temporary directory."
    rm -rf "$TMP_PATH" "$TMP_SAVE_PATH"
    exit 1
}

if [ "${REST_API_ENABLED}" != true ]; then
    LogWarn "REST API is not enabled. Please enable REST API to use this feature."
    exit 1
fi

LogInfo "Backup List:"
mapfile -t BACKUP_FILES < <(find "$BACKUP_DIRECTORY_PATH" -type f -name "*.tar.gz" | sort -r)
select BACKUP_FILE in "${BACKUP_FILES[@]}"; do
    if [ -n "$BACKUP_FILE" ]; then
        LogInfo "Selected backup: $BACKUP_FILE"
        break
    else
        LogWarn "Invalid selection. Please try again."
    fi
done

if [ -f "$BACKUP_FILE" ]; then
    LogInfo "This script has been designed to help you restore; however, I am not responsible for any data loss."
    LogInfo "Do you understand the above and would you like to proceed with this command?"
    read -rp "When you run it, the server will be stopped and the recovery will proceed. (y/n): " RUN_ANSWER
    if [[ ${RUN_ANSWER,,} == "y" ]]; then
        LogAction "Starting Recovery Process"
        trap 'term_error_handler' ERR

        if [ "${REST_API_ENABLED}" = true ]; then
            LogAction "Shutting Down Server"
            shutdown_server
        else
            LogWarn "REST API is not enabled. Unable to restore backup."
            exit 1
        fi

        server_pid=$(pgrep -f "PalServer-Win64")
        if [ -n "${server_pid}" ]; then
            LogInfo "Waiting for Palworld to exit.."
            tail --pid="${server_pid}" -f /dev/null
        fi
        LogSuccess "Shutdown Complete"

        trap - ERR
        trap 'restore_error_handler' ERR

        LogAction "Starting Restore"

        if [ -f "$BACKUP_FILE" ]; then
            if [ -d "$RESTORE_PATH/Saved" ]; then
                LogInfo "Saves the current state before the restore proceeds."
                LogInfo "$TMP_SAVE_PATH"
                mkdir -p "$TMP_SAVE_PATH"
                if [ "$(id -u)" -eq 0 ]; then
                    chown steam:steam "$TMP_SAVE_PATH"
                fi
                \cp -rf "$RESTORE_PATH/Saved" "$TMP_SAVE_PATH/Saved"

                while [ ! -d "$TMP_SAVE_PATH/Saved" ]; do
                    sleep 1
                done
                LogSuccess "Save Complete"
            fi

            TMP_PATH=$(mktemp -d -p "/palworld/backups")
            if [ "$(id -u)" -eq 0 ]; then
                chown steam:steam "$TMP_PATH"
            fi

            tar -zxvf "$BACKUP_FILE" -C "$TMP_PATH"

            mapfile -t backup_folders < <(find "$RESTORE_PATH" -name "backup" -type d | sed "s|^$RESTORE_PATH||")
            for backup_folder in "${backup_folders[@]}"
            do
                backup_folder_dirname=$( dirname "$backup_folder" )
                if [ -d "$TMP_PATH/$backup_folder_dirname" ]; then
                    mv "$RESTORE_PATH/$backup_folder_dirname/backup" "$TMP_PATH/$backup_folder_dirname"
                fi
            done

            rm -rf "$RESTORE_PATH/Saved/"
            \cp -rf -f "$TMP_PATH/Saved/" "$RESTORE_PATH"
            LogInfo "Clean up the temporary directory."
            rm -rf "$TMP_PATH" "$TMP_SAVE_PATH"
            LogSuccess "Restore Complete"
            LogInfo "Please restart the container"
            exit 0
        else
            LogError "The selected backup file does not exist."
            exit 1
        fi
    else
        LogWarn "Abort the recovery."
        exit 1
    fi
else
    LogError "The selected backup file does not exist."
    exit 1
fi
