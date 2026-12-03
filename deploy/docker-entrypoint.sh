#!/bin/sh
# OmniPal panel entrypoint.
#
# Mirrors psp-palworld-server's own init.sh: when started as root, map the
# unprivileged `omni` user onto PUID/PGID (so the bind-mounted game
# directories — Pal/Saved, Mods, LogicMods, nativemods, steamapps — stay
# writable by both the panel and the game container, which receives the same
# PUID/PGID), give it access to the host Docker socket, then drop to it for
# the panel itself. Non-root starts run the command directly.
set -e

if [ "$(id -u)" != "0" ]; then
  exec "$@"
fi

PUID="${PUID:-1000}"
PGID="${PGID:-1000}"
DOCKER_GID="${DOCKER_GID:-}"

if [ -n "$DOCKER_GID" ]; then
  # The host's `docker` group owns /var/run/docker.sock; grant it to omni.
  grp="$(getent group "$DOCKER_GID" | cut -d: -f1 || true)"
  if [ -z "$grp" ]; then
    groupadd --gid "$DOCKER_GID" dockersock >/dev/null 2>&1 && grp=dockersock || grp=""
  fi
  if [ -n "$grp" ]; then
    usermod -aG "$grp" omni
  else
    echo "warning: could not map DOCKER_GID=$DOCKER_GID to a group; the panel will not reach Docker" >&2
  fi
fi

groupmod -o -g "$PGID" omni
usermod -o -u "$PUID" omni
chown -R omni:omni /data

# --init-groups picks up the supplementary groups set above. HOME follows
# the user so tools (docker CLI config) stop looking in /root.
export HOME=/home/omni
exec setpriv --reuid omni --regid omni --init-groups "$@"
