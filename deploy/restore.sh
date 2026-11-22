#!/usr/bin/env bash
# OpenScreenTime — put a backup back.
#
#   deploy/restore.sh backups/ost-YYYYmmdd-HHMMSS.db
#
# Stops the server, replaces the database file in its volume with the
# backup (dropping the old write-ahead log), and starts it again. Everything
# since that backup is lost; paired computers keep working.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=deploy/lib.sh
source deploy/lib.sh
file="${1:?usage: deploy/restore.sh BACKUP.db}"
[[ -f "$file" ]] || ost_die "no such file: $file"
ost_detect_engine

"$ENGINE" stop -t 20 "$OST_SERVER" >/dev/null
# A throwaway container with the server's volume does the copy, so this works
# the same rootless, rootful and with Docker.
"$ENGINE" run --rm --user 0 --entrypoint sh --volumes-from "$OST_SERVER" \
    -v "$(realpath "$file"):/restore.db:ro" "$OST_IMAGE_CURRENT" -c \
    'cp /restore.db /var/lib/openscreentime/ost.db &&
     rm -f /var/lib/openscreentime/ost.db-wal /var/lib/openscreentime/ost.db-shm &&
     chown openscreentime: /var/lib/openscreentime/ost.db'
"$ENGINE" start "$OST_SERVER" >/dev/null
ost_wait_healthy 60 || ost_die "the server didn't come back — see: $ENGINE logs $OST_SERVER"
ost_log "restored $file"
