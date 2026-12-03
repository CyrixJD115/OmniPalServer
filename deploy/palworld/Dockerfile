FROM cm2network/steamcmd:root

LABEL maintainer="psp" \
      name="psp-palworld-docker" \
      org.opencontainers.image.source="https://github.com/psp/psp-palworld-docker"

# GE-Proton and Supercronic versions
ARG PROTON_VERSION="GE-Proton10-34"
ARG SUPERCRONIC_SHA1SUM="6eb0a8e1e6673675dc67668c1a9b6409f79c37bc"
ARG SUPERCRONIC_VERSION="0.2.44"
ARG DEPOT_DOWNLOADER_VERSION="3.4.0"

# Install dependencies
# hadolint ignore=DL3008
RUN apt-get update && apt-get install -y --no-install-recommends \
    procps \
    wget \
    gettext-base \
    xdg-user-dirs \
    jo \
    jq \
    netcat-traditional \
    unzip \
    libcap2-bin \
    ca-certificates \
    python3 \
    libfreetype6 \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

# Install supercronic (amd64 only)
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
RUN wget --progress=dot:giga "https://github.com/aptible/supercronic/releases/download/v${SUPERCRONIC_VERSION}/supercronic-linux-amd64" -O supercronic \
    && echo "${SUPERCRONIC_SHA1SUM}" supercronic | sha1sum -c - \
    && chmod +x supercronic \
    && mv supercronic /usr/local/bin/supercronic

# Install DepotDownloader
RUN wget --progress=dot:giga "https://github.com/SteamRE/DepotDownloader/releases/download/DepotDownloader_${DEPOT_DOWNLOADER_VERSION}/DepotDownloader-linux-x64.zip" -O DepotDownloader.zip \
    && unzip DepotDownloader.zip \
    && rm -rf DepotDownloader.xml \
    && chmod +x DepotDownloader \
    && mv DepotDownloader /usr/local/bin/DepotDownloader

# Install GE-Proton
ENV STEAM_HOME="/home/steam" \
    STEAM_PATH="/home/steam/.steam/steam"

RUN mkdir -p "${STEAM_PATH}/compatibilitytools.d/" && \
    wget --progress=dot:giga "https://github.com/GloriousEggroll/proton-ge-custom/releases/download/${PROTON_VERSION}/${PROTON_VERSION}.tar.gz" -O /tmp/proton.tar.gz && \
    tar -xzf /tmp/proton.tar.gz -C "${STEAM_PATH}/compatibilitytools.d/" && \
    rm /tmp/proton.tar.gz

# Set up Proton environment
ENV APPID=2394010 \
    PROTON_VERSION=${PROTON_VERSION}

ENV STEAM_COMPAT_CLIENT_INSTALL_PATH="${STEAM_PATH}" \
    STEAM_COMPAT_DATA_PATH="${STEAM_PATH}/steamapps/compatdata/2394010"

ENV PROTON="${STEAM_PATH}/compatibilitytools.d/${PROTON_VERSION}/proton"

# Initialize Proton prefix (let Proton create it properly with tracked_files)
RUN mkdir -p "${STEAM_COMPAT_DATA_PATH}" && \
    python3 "${PROTON}" run true 2>/dev/null; exit 0

# hadolint ignore=DL3044
ENV HOME=/home/steam \
    PORT= \
    PUID=1000 \
    PGID=1000 \
    PLAYERS= \
    MULTITHREADING=false \
    COMMUNITY=false \
    PUBLIC_IP= \
    PUBLIC_PORT= \
    SERVER_PASSWORD= \
    SERVER_NAME= \
    ADMIN_PASSWORD= \
    UPDATE_ON_BOOT=true \
    QUERY_PORT=27015 \
    REST_API_ENABLED=true \
    REST_API_PORT=8212 \
    TZ=UTC \
    SERVER_DESCRIPTION= \
    BACKUP_ENABLED=true \
    DELETE_OLD_BACKUPS=false \
    OLD_BACKUP_DAYS=30 \
    BACKUP_CRON_EXPRESSION="0 0 * * *" \
    AUTO_UPDATE_ENABLED=false \
    AUTO_UPDATE_CRON_EXPRESSION="0 * * * *" \
    AUTO_UPDATE_WARN_MINUTES=30 \
    AUTO_REBOOT_ENABLED=false \
    AUTO_REBOOT_WARN_MINUTES=5 \
    AUTO_REBOOT_EVEN_IF_PLAYERS_ONLINE=false \
    AUTO_REBOOT_CRON_EXPRESSION="0 0 * * *" \
    DISCORD_SUPPRESS_NOTIFICATIONS= \
    DISCORD_WEBHOOK_URL= \
    DISCORD_CONNECT_TIMEOUT=30 \
    DISCORD_MAX_TIMEOUT=30 \
    DISCORD_PRE_UPDATE_BOOT_MESSAGE="Server is updating..." \
    DISCORD_PRE_UPDATE_BOOT_MESSAGE_URL= \
    DISCORD_PRE_UPDATE_BOOT_MESSAGE_ENABLED=true \
    DISCORD_POST_UPDATE_BOOT_MESSAGE="Server update complete!" \
    DISCORD_POST_UPDATE_BOOT_MESSAGE_URL= \
    DISCORD_POST_UPDATE_BOOT_MESSAGE_ENABLED=true \
    DISCORD_PRE_START_MESSAGE="Server has been started!" \
    DISCORD_PRE_START_MESSAGE_URL= \
    DISCORD_PRE_START_MESSAGE_ENABLED=true \
    DISCORD_PRE_SHUTDOWN_MESSAGE="Server is shutting down..." \
    DISCORD_PRE_SHUTDOWN_MESSAGE_URL= \
    DISCORD_PRE_SHUTDOWN_MESSAGE_ENABLED=true \
    DISCORD_POST_SHUTDOWN_MESSAGE="Server has been stopped!" \
    DISCORD_POST_SHUTDOWN_MESSAGE_URL= \
    DISCORD_POST_SHUTDOWN_MESSAGE_ENABLED=true \
    DISCORD_PLAYER_JOIN_MESSAGE="player_name has joined Palworld!" \
    DISCORD_PLAYER_JOIN_MESSAGE_URL= \
    DISCORD_PLAYER_JOIN_MESSAGE_ENABLED=true \
    DISCORD_PLAYER_LEAVE_MESSAGE="player_name has left Palworld." \
    DISCORD_PLAYER_LEAVE_MESSAGE_URL= \
    DISCORD_PLAYER_LEAVE_MESSAGE_ENABLED=true \
    DISCORD_PRE_BACKUP_MESSAGE="Creating backup..." \
    DISCORD_PRE_BACKUP_MESSAGE_URL= \
    DISCORD_PRE_BACKUP_MESSAGE_ENABLED=true \
    DISCORD_POST_BACKUP_MESSAGE="Backup created at file_path" \
    DISCORD_POST_BACKUP_MESSAGE_URL= \
    DISCORD_POST_BACKUP_MESSAGE_ENABLED=true \
    DISCORD_PRE_BACKUP_DELETE_MESSAGE="Removing backups older than old_backup_days days" \
    DISCORD_PRE_BACKUP_DELETE_MESSAGE_URL= \
    DISCORD_PRE_BACKUP_DELETE_MESSAGE_ENABLED=true \
    DISCORD_POST_BACKUP_DELETE_MESSAGE="Removed backups older than old_backup_days days" \
    DISCORD_POST_BACKUP_DELETE_MESSAGE_URL= \
    DISCORD_POST_BACKUP_DELETE_MESSAGE_ENABLED=true \
    DISCORD_ERR_BACKUP_DELETE_MESSAGE="Unable to delete old backups, OLD_BACKUP_DAYS is not an integer. OLD_BACKUP_DAYS=old_backup_days" \
    DISCORD_ERR_BACKUP_DELETE_MESSAGE_URL= \
    DISCORD_ERR_BACKUP_DELETE_MESSAGE_ENABLED=true \
    ENABLE_PLAYER_LOGGING=true \
    PLAYER_LOGGING_POLL_PERIOD=5 \
    DISABLE_GENERATE_ENGINE=true \
    CROSSPLAY_PLATFORMS="(Steam,Xbox,PS5,Mac)" \
    USE_DEPOT_DOWNLOADER=false \
    INSTALL_BETA_INSIDER=false \
    LOG_FILTER_ENABLED=true \
    LOG_FORMAT_TYPE=default \
    ENABLE_UE4SS=true \
    UE4SS_VERSION=3.0.1 \
    UE4SS_FORCE_UPDATE=false

# Passed from build
ARG GIT_VERSION_TAG=unspecified

COPY ./scripts /home/steam/server/

RUN chmod +x /home/steam/server/*.sh && \
    mv /home/steam/server/backup.sh /usr/local/bin/backup && \
    mv /home/steam/server/update.sh /usr/local/bin/update && \
    mv /home/steam/server/restore.sh /usr/local/bin/restore && \
    ln -sf /home/steam/server/rest_api.sh /usr/local/bin/rest-cli

WORKDIR /home/steam/server

RUN echo $GIT_VERSION_TAG > GIT_VERSION_TAG

RUN touch crontab && \
    mkdir -p /home/steam/Steam/package && \
    chown steam:steam /home/steam/Steam/package && \
    rm -rf /tmp/dumps && \
    chmod o+w crontab /home/steam/Steam/package && \
    chown steam:steam -R /home/steam/server /home/steam/.steam

HEALTHCHECK --start-period=5m \
    CMD pgrep -f "PalServer-Win64" > /dev/null || exit 1

EXPOSE ${PORT}
ENTRYPOINT ["/home/steam/server/init.sh"]
