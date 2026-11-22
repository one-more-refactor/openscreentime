#!/usr/bin/env bash
# OpenScreenTime — back up the database (the nightly timer runs this).
#
#   deploy/backup.sh            → backups/ost-YYYYmmdd-HHMMSS.db (+ env.backup)
#
# Uses SQLite's own online backup (`.backup`), so the server keeps running
# and the copy is consistent. Keeps the newest 7. Copy backups/ somewhere
# else too: a backup on the same disk is not a backup.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=deploy/lib.sh
source deploy/lib.sh
ost_detect_engine

mkdir -p backups
chmod 700 backups
name="ost-$(date +%Y%m%d-%H%M%S).db"
"$ENGINE" exec "$OST_SERVER" sqlite3 /var/lib/openscreentime/ost.db \
    ".backup /var/lib/openscreentime/backup.tmp"
"$ENGINE" cp "$OST_SERVER:/var/lib/openscreentime/backup.tmp" "backups/$name"
"$ENGINE" exec "$OST_SERVER" rm -f /var/lib/openscreentime/backup.tmp
cp .env backups/env.backup
chmod 600 "backups/$name" backups/env.backup
# Keep the newest 7.
ls -1t backups/ost-*.db | tail -n +8 | xargs -r rm -f
ost_log "backed up to backups/$name"
