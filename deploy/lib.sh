# shellcheck shell=bash
# OpenScreenTime — helpers the deploy scripts share (sourced, not run).
#
# Works the same with rootful Podman, rootless Podman and Docker. The one
# container has a fixed name (compose.yaml), so the scripts use it directly.
# The database is one SQLite file in the container's volume at
# /var/lib/openscreentime/ost.db.

OST_SERVER=openscreentime-server
OST_IMAGE_CURRENT=localhost/openscreentime-server:current
OST_IMAGE_PREVIOUS=localhost/openscreentime-server:previous
# The image CI publishes from main; OST_IMAGE in .env picks another, or
# `build` to always compile from this checkout.
OST_DEFAULT_IMAGE=ghcr.io/one-more-refactor/openscreentime:latest

ost_log() { printf '==> %s\n' "$*"; }
ost_die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# ost_env NAME [DEFAULT] — a value from .env.
ost_env() {
    local v=""
    [[ -f .env ]] && v="$(grep -E "^${1}=" .env | tail -n1 | cut -d= -f2- || true)"
    printf '%s' "${v:-${2:-}}"
}

# Sets ENGINE (podman|docker) and COMPOSE (the compose command, an array).
ost_detect_engine() {
    if command -v podman >/dev/null 2>&1; then ENGINE=podman
    elif command -v docker >/dev/null 2>&1; then ENGINE=docker
    else ost_die "install podman (and podman-compose) or docker first."; fi
    if [[ "$ENGINE" == podman ]] && command -v podman-compose >/dev/null 2>&1; then
        COMPOSE=(podman-compose)
    elif "$ENGINE" compose version >/dev/null 2>&1; then COMPOSE=("$ENGINE" compose)
    else ost_die "no compose tool — install podman-compose or the docker compose plugin."; fi
}

ost_compose() { "${COMPOSE[@]}" -f compose.yaml "$@"; }

# ost_fetch_image — pull the published image, else build this checkout.
# Prints the image reference.
ost_fetch_image() {
    local image; image="$(ost_env OST_IMAGE "$OST_DEFAULT_IMAGE")"
    if [[ "$image" != build ]] && "$ENGINE" pull -q "$image" >/dev/null 2>&1; then
        printf '%s' "$image"; return 0
    fi
    # The nightly timer sets OST_NO_BUILD=1: on a small host a Rust build takes
    # most of an hour and starves everything else, so it only ever pulls.
    if [[ -n "${OST_NO_BUILD:-}" ]]; then
        ost_log "couldn't pull $image; not building here (OST_NO_BUILD)" >&2
        return 1
    fi
    ost_log "building the image from this checkout (several minutes)" >&2
    "$ENGINE" build -q -t localhost/openscreentime-server:build -f Containerfile . >&2 || return 1
    printf '%s' localhost/openscreentime-server:build
}

# ost_wait_healthy SECONDS — until /health answers (server and database up).
ost_wait_healthy() {
    local url i
    url="http://$(ost_env OST_BIND_ADDR 127.0.0.1):$(ost_env OST_PORT 8080)/health"
    for ((i = 0; i < $1; i += 2)); do
        curl -fsS -m 3 "$url" >/dev/null 2>&1 || wget -q -T 3 -O /dev/null "$url" 2>/dev/null && return 0
        sleep 2
    done
    return 1
}

# Recreate the container from :current (stop + rm, then up).
ost_recreate() {
    "$ENGINE" stop -t 20 "$OST_SERVER" >/dev/null 2>&1 || true
    "$ENGINE" rm -f "$OST_SERVER" >/dev/null 2>&1 || true
    ost_compose up -d >/dev/null
}
