#!/usr/bin/env bash
# OpenScreenTime — update the server, with a way back.
#
#   deploy/update.sh               pull the published image (or build here)
#   deploy/update.sh --image REF   use an image already on this machine
#
# Backs up the database, starts the new image and waits for /health. If it
# doesn't come up, the previous image and the pre-update backup go back.
# Only the server updates here; computers never update themselves.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=deploy/lib.sh
source deploy/lib.sh
[[ -f .env ]] || ost_die "no .env — run deploy/setup.sh first."
ost_detect_engine

git pull -q --ff-only 2>/dev/null || ost_log "checkout not fast-forwarded (local changes?) — updating the image anyway"
if [[ "${1:-}" == --image ]]; then image="${2:?--image needs a reference}"
else image="$(ost_fetch_image)" || ost_die "could not get an image."; fi

new="$("$ENGINE" image inspect --format '{{.Id}}' "$image")"
old="$("$ENGINE" image inspect --format '{{.Id}}' "$OST_IMAGE_CURRENT" 2>/dev/null || true)"
[[ "$new" != "$old" ]] || { ost_log "already up to date"; exit 0; }

deploy/backup.sh
backup="$(ls -1t backups/ost-*.db | head -n1)"
[[ -n "$old" ]] && "$ENGINE" tag "$OST_IMAGE_CURRENT" "$OST_IMAGE_PREVIOUS"
"$ENGINE" tag "$image" "$OST_IMAGE_CURRENT"
ost_recreate
if ost_wait_healthy 120; then
    ost_log "updated"
    exit 0
fi

ost_log "the new image isn't healthy — rolling back"
"$ENGINE" tag "$OST_IMAGE_PREVIOUS" "$OST_IMAGE_CURRENT"
ost_recreate
deploy/restore.sh "$backup"
ost_die "update failed and was rolled back; see: $ENGINE logs $OST_SERVER"
