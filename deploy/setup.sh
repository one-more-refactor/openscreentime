#!/usr/bin/env bash
# OpenScreenTime — first-time setup of the server on this machine.
#
#   deploy/setup.sh --domain ost.example.com [--port 8080] [--bind 127.0.0.1] [--auto-update] [--image REF]
#
# Writes .env (the public address and a one-time setup code), gets the image
# (pulled, or built here), starts it, and installs systemd units: start at
# boot and a nightly backup (plus a daily deploy/update.sh with --auto-update,
# which only ever pulls the published image — it never builds on this host).
# --image uses an image already on this machine (e.g. loaded by push-image.sh).
# Your reverse proxy terminates TLS and forwards to the port. Safe to re-run:
# an existing .env is kept. Rootless Podman: run as the user who owns it.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=deploy/lib.sh
source deploy/lib.sh

domain="" port=8080 bind="" auto_update=0 given_image=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --domain) domain="${2:?}"; shift 2 ;;
        --port) port="${2:?}"; shift 2 ;;
        --bind) bind="${2:?}"; shift 2 ;;
        --auto-update) auto_update=1; shift ;;
        --image) given_image="${2:?}"; shift 2 ;;
        *) sed -n '2,10p' "$0"; exit 2 ;;
    esac
done

if [[ ! -f .env ]]; then
    domain="${domain#https://}"; domain="${domain%%/*}"
    [[ -n "$domain" ]] || ost_die "--domain is required (the name your reverse proxy serves)."
    [[ "$bind" != 0.0.0.0 ]] || ost_die "--bind 0.0.0.0 would skip your reverse proxy; use its address."
    umask 077
    cat >.env <<ENV
# Written by deploy/setup.sh. Keep it private.
OST_PUBLIC_URL=https://${domain}
OST_BOOTSTRAP_TOKEN=$(head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \n')
OST_PORT=${port}
${bind:+OST_BIND_ADDR=${bind}}
ENV
    umask 022
    ost_log "wrote .env"
fi

ost_detect_engine
if [[ -n "$given_image" ]]; then image="$given_image"
else image="$(ost_fetch_image)" || ost_die "could not get an image."; fi
"$ENGINE" tag "$image" "$OST_IMAGE_CURRENT"
ost_recreate
ost_wait_healthy 120 || ost_die "the server didn't come up — see: $ENGINE logs $OST_SERVER"

# systemd units, as root or as this user.
if [[ "$(id -u)" == 0 ]]; then dir=/etc/systemd/system; ctl=(systemctl)
else dir="$HOME/.config/systemd/user"; ctl=(systemctl --user); fi
mkdir -p "$dir"
unit() { # name description command [timer schedule]
    printf '[Unit]\nDescription=%s\n\n[Service]\nType=oneshot\nWorkingDirectory=%s\nExecStart=%s\n' \
        "$2" "$(pwd)" "$3" >"$dir/$1.service"
    if [[ -n "${4:-}" ]]; then
        printf '[Timer]\nOnCalendar=%s\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n' "$4" >"$dir/$1.timer"
    else
        printf '\n[Install]\nWantedBy=default.target\n' >>"$dir/$1.service"
    fi
}
unit openscreentime "OpenScreenTime server" "$(pwd)/deploy/start.sh"
unit openscreentime-backup "OpenScreenTime nightly backup" "$(pwd)/deploy/backup.sh" "*-*-* 03:15"
timers=(openscreentime-backup.timer)
if [[ $auto_update == 1 ]]; then
    unit openscreentime-update "OpenScreenTime update" "/usr/bin/env OST_NO_BUILD=1 $(pwd)/deploy/update.sh" "*-*-* 04:30"
    timers+=(openscreentime-update.timer)
fi
"${ctl[@]}" daemon-reload
"${ctl[@]}" enable openscreentime.service >/dev/null
"${ctl[@]}" enable --now "${timers[@]}" >/dev/null
[[ "$(id -u)" == 0 ]] || ost_log "rootless: run 'loginctl enable-linger $USER' once so it starts at boot."

ost_log "running. Create your household (passkey) at:"
echo "    $(ost_env OST_PUBLIC_URL)/#setup=$(ost_env OST_BOOTSTRAP_TOKEN)"
