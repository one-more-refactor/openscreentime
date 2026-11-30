<div align="center">

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/brand/mark-dark.svg">
  <img src=".github/brand/mark-light.svg" alt="" width="32" height="32">
</picture></p>

<p align="center"><img src=".github/brand/kind-app.svg" alt="kind: app" height="20">&nbsp;<img src=".github/brand/status-paused.svg" alt="status: paused" height="20"></p>

### Set it once. It keeps time.

A screen-time clock for one household, on **your** server. Parents set each
kid's rules in a web console; a small agent on each Linux computer counts
the kid's time and enforces the rules with tools that come with Linux.

</div>

![Status](https://img.shields.io/badge/status-alpha-8a6300?style=flat-square)
&nbsp;[![CI](https://img.shields.io/github/actions/workflow/status/one-more-refactor/openscreentime/ci.yml?style=flat-square&label=CI&color=2e7d46)](https://github.com/one-more-refactor/openscreentime/actions/workflows/ci.yml)

---

## What it does

- **Rules per kid:** a daily limit, allowed hours, bedtime, blocked sites,
  blocked apps and per-app minutes. Warnings at 15, 5 and 1 minutes stay on
  screen until clicked away.
- **In the moment:** pause, "free until 18:00", or "+30 minutes". A kid asks
  for more time from their own page (the **Screen Time** icon in the app
  grid); you answer on your phone.
- **Unlock codes:** each computer has a six-digit code (an authenticator-app
  entry on your phone) that frees it for a while, even offline.
- **Activity:** a bar per day for the last weeks, the hours of the day, and
  where the time went — which apps, which sites (by name, from the
  browser's history) and which computer.
- **A page that says why:** a blocked site shows "this site is blocked"
  instead of a browser error (plain `http://` only).

Allow by default: nothing is blocked until you block it. Admin logins (anyone
who can use `sudo`) are never managed.

## How it works

```
 web console (passkeys) ──https──▶ server (one container, SQLite)
                                      ▲
                     every 15 s, https│   the agent only dials out
                                      │
                         ost on each Linux computer (root, one loop)
```

| Part | |
|---|---|
| [`rules/`](rules/) | The rules document and the one function that decides "may they use the screen now, and until when" — shared by server and agent. |
| [`server/`](server/) | Rust, axum + SQLite, passkey sign-in, ≤ 3,500 lines. |
| [`agent/`](agent/) | `ost`, Rust, no async, ≤ 2,000 lines. |
| [`web/`](web/) | The console and the kid's page. |

**Everything the agent may change on a computer is in one table**, with the
command to undo it by hand: [`docs/CHANGES-ON-YOUR-COMPUTER.md`](docs/CHANGES-ON-YOUR-COMPUTER.md).
It is the account lock (`usermod -L` + `chage -E 0` and GNOME's own lock
screen), a block in `/etc/hosts`, browser policy files that turn off secure
DNS, and file ACLs on blocked programs. No PAM changes, no firewall, no DNS
server, no screen of its own, no self-update. `sudo ost uninstall` takes it
all back.

**Honest limits:** site blocking is `/etc/hosts` (no wildcards, and
machine-wide on a shared computer); a kid with an admin login, a live USB
or another computer is not stopped; tested on Debian 12 with GNOME.

## Try it

```bash
git clone https://github.com/one-more-refactor/openscreentime && cd openscreentime
deploy/setup.sh --domain ost.example.com      # behind your reverse proxy
```

Open the link it prints, make a passkey, keep the recovery codes. Then, on
each kid's computer:

```bash
(wget -qO- https://ost.example.com/install.sh || curl -fsSL https://ost.example.com/install.sh) | sudo sh
```

More in [`docs/DEPLOY.md`](docs/DEPLOY.md); a tour of the agent's loop in
[`docs/TOUR.md`](docs/TOUR.md).

## License

Not chosen yet.
