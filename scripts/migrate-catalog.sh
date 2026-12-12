#!/usr/bin/env bash
# CosmicFace catalog migration script — copies the SQLite database ONLINE;
# the source DB is never modified.
#
# The sqlite3 CLI may not be installed; therefore the backup API from python3's
# built-in sqlite3 module is used (a consistent snapshot even in WAL mode).
#
# Usage:
#   scripts/migrate-catalog.sh <source-db-path> [output.db] [cosmicface.toml]
#
# Defaults:
#   source DB : ~/.config/cosmicface/cosmicface.db
#   output    : ./cosmicface-catalog-backup.db   (a .toml copy next to it)
#   toml      : ~/.config/cosmicface/cosmicface.toml  (skipped if missing)
#
# Source and output cannot be the SAME file; the script rejects that.
set -euo pipefail

SCRIPT_NAME="$(basename "$0")"

die() { printf '%s: error: %s\n' "$SCRIPT_NAME" "$*" >&2; exit 1; }
info() { printf '%s: %s\n' "$SCRIPT_NAME" "$*"; }

CONFIG_HOME_DEFAULT="${HOME}/.config/cosmicface"
DEFAULT_DB="${CONFIG_HOME_DEFAULT}/cosmicface.db"
DEFAULT_TOML="${CONFIG_HOME_DEFAULT}/cosmicface.toml"

SRC_DB="${1:-$DEFAULT_DB}"
OUT_DB="${2:-./cosmicface-catalog-backup.db}"
TOML_SRC="${3:-$DEFAULT_TOML}"

command -v python3 >/dev/null 2>&1 || die "python3 is required (python3's sqlite3 module is used instead of the sqlite3 CLI)"

[ -f "$SRC_DB" ] || die "source database not found: $SRC_DB"

# source==output protection via absolute path comparison.
SRC_ABS="$(python3 - "$SRC_DB" <<'PY'
import os, sys
print(os.path.realpath(sys.argv[1]))
PY
)"
OUT_ABS="$(python3 - "$OUT_DB" <<'PY'
import os, sys
print(os.path.realpath(os.path.abspath(sys.argv[1])))
PY
)"
[ "$SRC_ABS" != "$OUT_ABS" ] || die "the output file cannot be the same as the source database: $OUT_DB"

OUT_DIR="$(dirname "$OUT_ABS")"
mkdir -p "$OUT_DIR"

if [ -e "$OUT_DB" ]; then
    die "output already exists, not overwriting: $OUT_DB  (move or delete it first)"
fi

info "backing up catalog: $SRC_DB → $OUT_DB"

# Online backup: a consistent copy even while the source is open. The WAL
# checkpoint is handled by the backup API itself; no locking, no writes to the
# source file.
python3 - "$SRC_DB" "$OUT_DB" <<'PY'
import sqlite3, sys

src_path, dst_path = sys.argv[1], sys.argv[2]
src = sqlite3.connect(f"file:{src_path}?mode=ro", uri=True)
dst = sqlite3.connect(dst_path)
try:
    with dst:  # copy in a single transaction
        src.backup(dst)
finally:
    dst.close()
    src.close()

# Verify the copy's integrity.
chk = sqlite3.connect(dst_path)
try:
    row = chk.execute("PRAGMA integrity_check").fetchone()
finally:
    chk.close()
if not row or row[0] != "ok":
    sys.exit(f"integrity_check failed: {row!r}")
print("backup done; integrity_check: ok")
PY

# Copy the config file (panel settings, password hash) next to the backup.
if [ -f "$TOML_SRC" ]; then
    TOML_OUT="${OUT_DIR}/cosmicface.toml"
    cp -n "$TOML_SRC" "$TOML_OUT" 2>/dev/null || true
    [ -f "$TOML_OUT" ] && info "config copied: $TOML_SRC → $TOML_OUT"
else
    info "no config file / skipped: $TOML_SRC"
fi

cat <<'STEPS'

------------------------------------------------------------------------
Next steps (on the Coolify server):

1) Move the copies to the Coolify machine (e.g. via scp), then put them
   into the container volume. The volume name is `cosmicface_data` from the
   compose file; find its full host path with
   `docker volume inspect <project>_cosmicface_data`:

     docker cp cosmicface-catalog-backup.db <container>:/data/cosmicface.db
     docker cp cosmicface.toml               <container>:/data/.config/cosmicface/cosmicface.toml

   (Or copy directly to the volume's host path.)

2) Give ownership to the runtime user (PUID:PGID — default 1000:1000):

     docker exec -u root <container> chown 1000:1000 \
         /data/cosmicface.db /data/.config/cosmicface/cosmicface.toml

3) Restart the container; the catalog is loaded from the volume:

     docker restart <container>        # or Coolify → Restart

Alternative (no migration): start with an empty volume and let the catalog
be rebuilt:

     docker exec <container> cosmicface reindex

This rebuilds the catalog from the manifest/meta JSON files under
/data/models; download history is reset, the files stay in place.
------------------------------------------------------------------------
STEPS