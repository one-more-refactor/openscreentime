# AGENTS.md — OpenScreenTime

A short guide for AI agents working in this repo. The code beats every doc;
[`docs/README.md`](docs/README.md) lists the four docs there are.

## What it is

A self-hosted screen-time clock for one household. Parents set each kid's
rules in a web console (passkeys); a small agent on each Linux computer
counts the kid's time and enforces the rules **with stock Linux tools only**.
Allow by default: nothing is blocked until a parent blocks it.

| Path | What | Stack |
|---|---|---|
| `rules/` | The `Rules` document, **the one rules function** (`time::evaluate`), the app catalog (`catalog.json`). Pure: no clock, no I/O. | Rust, serde, chrono |
| `server/` | One household: passkey sign-in, the console API, the agent protocol, serves the console and the agent binary. ≤ 3,500 lines. | Rust, axum, sqlx + SQLite, webauthn-rs |
| `agent/` | `ost`, runs as root on a computer: one 10 s loop, no async. ≤ 2,500 lines. | Rust, ureq |
| `web/` | The console, the pair / approve pages and the kid's page. | Bun, React, Vite, Tailwind |
| `brand/` | The brand board, the mark, the icon set (the only icon source). | SVG, Python |
| `deploy/` | The server appliance (setup, update, backup, restore), `install.sh`, the GNOME test VM. | bash, Podman/Docker, QEMU |

The agent only dials out (`POST /agent/sync` every 15 s); nothing on a
managed computer listens to the network (the "this site is blocked" page is
on loopback port 80 only). The protocol is in [`docs/API.md`](docs/API.md); one tick
of the agent is [`docs/TOUR.md`](docs/TOUR.md).

## Commands

```bash
cd server && OST_DB=/tmp/ost.db OST_PUBLIC_URL=http://localhost:8080 cargo run   # logs the #setup= link
cd web && bun install && bun run dev          # :5173, proxies /api and /agent to :8080
cd agent && cargo build --release             # target/release/ost
sudo ./target/release/ost pair --server http://localhost:8080
./target/release/ost --dry-run run            # says what it would change, changes nothing

# Checks, per crate (rules, server, agent — no workspace):
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
cd web && bun run check && bun run build
sh -n deploy/install.sh; for f in deploy/*.sh deploy/test/*.sh; do bash -n "$f"; done

podman build -f Containerfile -t openscreentime-server .   # the whole server image
deploy/test/gnome-vm.sh up                    # a Debian 12 GNOME "kid's laptop" VM
```

- Server tests run on in-memory SQLite (`tests/common`), one request at a
  time through the real router. `tests/passkeys.rs` runs the real WebAuthn
  ceremonies with a software key.
- Agent tests (`agent/src/tests.rs`) run the loop against a fake system
  that records every command and file write.
- CI: `.github/workflows/ci.yml` (the three crates, web, scripts);
  `build.yml` (the agent in `rust:bookworm`, the image to GHCR).

## Hard rules (each one is a test somewhere — keep it that way)

1. **Plain Linux only.** Every effect on a computer is a stock mechanism you
   could type: `usermod`, `chage`, `gpasswd`, `loginctl`, `/etc/hosts`,
   browser policy files, `setfacl`, `dconf`, `notify` over the session bus,
   `kill` of a blocked catalog app. Nothing else. (Reading is plain too:
   `/proc`, desktop entries, and the kid's browser history — read by
   `ost history` running **as the kid** via `setpriv`, never as root.)
2. **Never manage an admin.** uid 0, uid < 1000, and members of
   sudo/wheel/adm/admin are never managed — checked by the agent every tick,
   by the server at pairing, at assignment and on every sync, and by a CHECK
   in the schema.
3. **Every agent write is listed** in
   [`docs/CHANGES-ON-YOUR-COMPUTER.md`](docs/CHANGES-ON-YOUR-COMPUTER.md); a
   test compares the fake system's writes with that file. A new write means
   a new row (with its by-hand undo) in the same change.
4. **`ost recover` restores everything** to how it was, from the records in
   `state.json` (a test applies everything, recovers, compares). Never undo
   by guessing: restore what was recorded.
5. **Never:** edit PAM, sudoers or `resolv.conf`; touch nftables/iptables;
   run a DNS server; listen beyond loopback (`blockpage.rs`: 127.0.0.1:80
   and [::1]:80, one fixed page); open a kid's file as root; `chattr`;
   self-update; end a desktop session (only
   a kid's text logins end at a stop); draw a lock screen of our own.
6. **Offline changes nothing**: keep the last answer, keep counting.

## How it works (the parts that bite)

- **The lock is two commands**: `usermod -L` + `chage -E 0`, then
  `loginctl lock-session` (text logins: `terminate-session`). GNOME
  ignores either one alone (TOUR.md has the VM table). The unlock restores
  the recorded state — an admin's own password lock stays.
- **More time is an override, never budget.** A parent's "+N", an approved
  ask and an unlock code all move the next stop N minutes later
  (`server/src/day.rs::more_time_until`). Grants are history only;
  `granted_secs_today` in sync is always 0.
- **"Today" is the computer's local day** (`utc_offset_min` in each sync).
  Usage rows are totals for that day: the server replaces, never adds.
- **Kid tokens belong to one login on one computer** (`logins.kid_token`);
  unassigning the login kills the token.
- **Usage is minutes per app, per site and per hour** (`tick.rs` step 2).
  Apps: a catalog id, else the name of the launcher that starts the program
  (`apps.rs`). Sites: the newest visit in the browser's history holds the
  time until the next one, 30 min at most, only while the browser runs
  (`sites.rs`) — host names only, private windows are invisible.
- **Site blocks are machine-wide** (`/etc/hosts` → 127.0.0.1, no wildcards:
  `www.` and `m.` are added). The block page only answers `http://`. Firefox's DoH policy is only written if the admin has no
  `policies.json` of their own.

## Gotchas

1. ost.cr3do.net runs 0.7 with real data: schema changes go in a new
   numbered migration, never into an existing file (sqlx checksums them).
2. In-memory SQLite in tests has **one** connection: a handler that holds a
   connection or transaction and then uses `app.db` deadlocks the test.
3. The console routes are paths (`/pair/CODE`, `/approve/ID`, `/kid#t=…`);
   only the first-run link is a fragment (`#setup=`).
4. `rules/` is shared: change it and run all three crates' tests plus the
   web's (`web/src/lib/schedule.test.ts` reads `rules/tests/vectors.json`).
5. `brand/icons/*.svg` is the only icon source (`web/src/components/Icon.tsx`
   lists them; regenerate with `python3 brand/gen.py && python3 brand/build.py`).
6. Don't name a CSS class `ring` — Tailwind owns it.

## Don't

- Don't block by default or ship an allowlist.
- Don't add passwords, sign-in codes, SSO or a second household.
- Don't add a listener a network can reach, or a remote shell, to the agent.
- Don't widen what a parent sees (minutes, app names, site names) without saying
  so in `docs/README.md` in the same change.
- Don't trust `X-Forwarded-For` in the rate limiter.
- Don't silently use mock data in a production build.
- Don't push, merge to `main` or open a PR without asking.
