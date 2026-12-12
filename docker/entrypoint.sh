#!/bin/sh
# CosmicFace container entrypoint.
#
# Why it exists: NAS shares (CIFS) are usually owned by a specific user (uid=1000
# or similar) with 0755 permissions. The container's fixed uid (10001) cannot
# write to such a folder. This script switches to the desired user via PUID/PGID
# and fixes the necessary ownership.
#
# NO `chown -R` on /data/models: it takes hours on millions of files over SMB;
# only the top-level folder and the catalog files are handled.
set -eu

PUID="${PUID:-1000}"
PGID="${PGID:-1000}"

if [ "$(id -u)" = "0" ]; then
    # Adapt the runtime user to the requested uid/gid.
    if ! getent group "$PGID" >/dev/null 2>&1; then
        groupadd -g "$PGID" cosmicface
    fi
    RUN_USER="$(getent passwd "$PUID" | cut -d: -f1 || true)"
    if [ -z "$RUN_USER" ]; then
        useradd -u "$PUID" -g "$PGID" -M -s /usr/sbin/nologin cosmicface
        RUN_USER=cosmicface
    fi

    # It is enough for the catalog and settings to be writable.
    mkdir -p /data/models
    chown "$PUID:$PGID" /data /data/models 2>/dev/null || true
    for f in /data/cosmicface.db /data/cosmicface.db-wal /data/cosmicface.db-shm; do
        [ -e "$f" ] && chown "$PUID:$PGID" "$f" 2>/dev/null || true
    done
    [ -d /data/.config ] && chown -R "$PUID:$PGID" /data/.config 2>/dev/null || true

    exec gosu "$PUID:$PGID" cosmicface "$@"
fi

# If we are not root (the user set `user:` in compose), run directly.
exec cosmicface "$@"