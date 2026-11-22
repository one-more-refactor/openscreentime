# OpenScreenTime documentation

Four docs. Where a doc and the code disagree, the code is right and the doc
is a bug.

| Doc | What it answers |
|---|---|
| [`TOUR.md`](TOUR.md) | One tick of the agent, start to finish, and why the lock is built the way it is. |
| [`CHANGES-ON-YOUR-COMPUTER.md`](CHANGES-ON-YOUR-COMPUTER.md) | Every file and setting the agent touches, and how to undo each one by hand. |
| [`API.md`](API.md) | The console API, the kid page and the agent protocol. |
| [`DEPLOY.md`](DEPLOY.md) | Running the server: setup, reverse proxy, backups, updates. |

The look lives in [`../brand/`](../brand/) (open `board.html` in a browser).
The guide for AI agents working in the repo is [`../AGENTS.md`](../AGENTS.md).

## Why it looks like this

0.6 was ~57k lines (client 31k, server 18k, web 5.5k, policy 2.4k). A
read-only review on 2026-11-22 found that its agent could lock a parent out
of their own computer (device-wide freezes hit every user; `sudo` re-routed
to an unlock code with no fallback), that uninstalling left DNS pinned to a
dead resolver, and that dnsmasq restarted on every rule change. None of that
was a language problem. It came from doing too many things as root, in too
many modes, in too much code for anyone to read.

So 0.7 keeps the product (the console's look, the brand, what a family uses)
and changes how it runs:

- **Plain Linux.** Every effect on a computer is a stock Debian mechanism you
  could type yourself: `usermod`, `chage`, `loginctl`, `/etc/hosts`, browser
  policy files, `setfacl`, `dconf`. No PAM edits, no firewall, no DNS server
  of our own, no screen of our own, no cgroup freezer, no `chattr`, no
  self-update, no tamper levels.
- **Small.** Agent ≤ 2,000 lines, server ≤ 3,500 (non-test, with comments),
  one file per mechanism, every file opening with what it does and what it
  never does.

## What it does (decided 2026-11-22)

**Kept:** daily limit, allowed hours, bedtime, warnings (15/5/1 min), pause,
ask for more time, site blocking, unlock codes, app blocking and per-app
time, usage history (apps only — site history needs a DNS log plain Debian
doesn't have).

**Sign-in:** passkeys only, plus one-time recovery codes. A phone works as
the passkey (QR) in Chrome or Brave on Linux.

**Cut:** sign-in codes, "confirm it's you", OIDC/SSO, vouchers, Telegram,
parent tokens, VPN profiles, tamper levels, the firewall, dnsmasq, PAM, our
own lock screen/tray/GUI, self-update, more than one household per server,
and kid logins (a kid's own page is opened from their computer with a key
the agent leaves there).

## What a parent sees

Per kid: minutes used per day and per computer, and which catalog apps were
open for how long. Not sites visited, window titles, messages, screenshots
or keystrokes — the agent doesn't collect them. Admin logins (anyone who can
use `sudo`) are never managed or counted.
