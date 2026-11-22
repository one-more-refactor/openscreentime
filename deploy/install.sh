#!/bin/sh
# Install the OpenScreenTime agent on this computer and pair it.
#   (wget -qO- SERVER/install.sh || curl -fsSL SERVER/install.sh) | sudo sh
# The server fills in its own address below. Undo it all: sudo ost uninstall
set -eu

SERVER="@OST_SERVER@"

fail() { echo "openscreentime: $*" >&2; exit 1; }

main() {
    [ "$(id -u)" = 0 ] || fail "run this with sudo."
    case "$(uname -m)" in
        x86_64 | amd64) ;;
        *) fail "the agent is built for 64-bit Intel/AMD (amd64) computers only; this one is $(uname -m)." ;;
    esac

    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    echo "Downloading the agent from $SERVER ..."
    if command -v wget >/dev/null 2>&1; then
        wget -qO "$tmp" "$SERVER/download/ost" || fail "download failed."
    elif command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$tmp" "$SERVER/download/ost" || fail "download failed."
    else
        fail "wget or curl is needed to download the agent."
    fi

    install -m 755 "$tmp" /usr/local/bin/ost
    ost install
    # Prints a code and a QR; a parent finishes it in the browser.
    ost pair --server "$SERVER"
}

# Last line, so a cut-off download runs nothing.
main "$@"
