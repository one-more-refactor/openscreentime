# Running the server

One container, one SQLite file, behind the reverse proxy you already have.
The server holds one household. Computers dial in to it; it never reaches
out to them.

## Set up

On a Linux machine with Podman (and `podman-compose`) or Docker:

```bash
git clone https://github.com/one-more-refactor/openscreentime.git
cd openscreentime
deploy/setup.sh --domain ost.example.com      # add --auto-update for daily updates
```

`setup.sh` writes `.env` (your public address and a one-time setup code),
pulls the image (or builds it here when it can't), starts it on
`127.0.0.1:8080`, installs systemd units (start at boot, nightly backup) and
prints the link that creates your household:
`https://ost.example.com/#setup=CODE`. Open it, give your name, make a
passkey, and **write down the recovery codes** it shows once.

Rootless Podman: run it as the user who should own the server (not `sudo`)
and run `loginctl enable-linger $USER` once.

## Reverse proxy

Terminate TLS and forward everything to the published port. Passkeys need
https (except on `localhost`). Caddy:

```
ost.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

A proxy on another machine: `--bind <LAN address>` (never `0.0.0.0`).

## Settings (`.env`)

| Setting | Meaning |
|---|---|
| `OST_PUBLIC_URL` | The address parents open. Passkey origin, links, and `Secure` cookies (off only for `http://`). |
| `OST_BOOTSTRAP_TOKEN` | The first-run code. Unset: the server makes one and logs the link. |
| `OST_PORT`, `OST_BIND_ADDR` | Where the host publishes the server (default `127.0.0.1:8080`). |
| `OST_IMAGE` | The image `update.sh` pulls; `build` = always build this checkout. |

Inside the image `OST_DB`, `BIND_ADDR`, `OST_WEB_DIR` and `OST_AGENT_DIR`
are already set (see `Containerfile`).

## Add a computer

On the kid's computer (Debian 12+ / Ubuntu 22.04+, amd64, as an admin):

```bash
(wget -qO- https://ost.example.com/install.sh || curl -fsSL https://ost.example.com/install.sh) | sudo sh
```

It installs `/usr/local/bin/ost`, runs `ost install` and `ost pair`, which
opens a pairing page (or shows a QR for your phone). Everything it may change
on that computer is in [`CHANGES-ON-YOUR-COMPUTER.md`](CHANGES-ON-YOUR-COMPUTER.md);
`sudo ost uninstall` takes it all back.

## Backups, restore, updates

- `deploy/backup.sh` — SQLite's online `.backup` into `backups/` (the newest
  7 kept, plus a copy of `.env`). The timer runs it nightly. Copy `backups/`
  off the machine too.
- `deploy/restore.sh backups/ost-….db` — stops the server, puts that file
  back, starts it again.
- `deploy/update.sh [--image REF]` — backs up, starts the new image, waits
  for `/health`; if it isn't healthy, the previous image and the backup go
  back. `deploy/push-image.sh HOST` builds here and deploys there (for a
  slow server).

## Lost every passkey?

Sign in with a recovery code on the sign-in page, then add a new passkey.
Another parent can send you a new invite link. With neither,
the database is yours: `deploy/backup.sh` first, then ask for help.
