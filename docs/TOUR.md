# A tour: one tick of the agent

The agent is `ost run`, a plain loop in `agent/src/main.rs::run`: call
`tick::tick`, maybe sync, sleep 10 seconds, repeat. No threads, no async.
Everything it does to the computer goes through `system.rs` (one trait: run a
command, read/write/remove a file, list a folder), which is how the tests run
the same loop against a pretend computer. Here is one tick, in order.

**0. Before the first tick** — `tick::prepare` makes `/var/lib/openscreentime`,
`/run/openscreentime/{kid,codes}` and the dconf lock that stops a kid switching
the lock screen off (`dconf.rs`). `state.rs` loads `state.json`: the last
server answer, minutes not yet uploaded, and the record of every change made.

**1. Who's there** (`tick.rs` → `account.rs`, `sessions.rs`, `procs.rs`)
- `/etc/passwd` + `/etc/group` → the logins, each marked admin or not. A
  login outside the admin groups is asked about too: `sudo -l -U NAME`, and
  only sudo's own "is not allowed to run sudo" means not admin (an error
  counts as admin). The answer is kept in memory for 10 minutes; pairing
  always asks afresh.
- `loginctl list-sessions` + `show-session` → each session's uid, Active,
  LockedHint, IdleHint, Type, Class.
- `/proc/*/status` + `comm` → who runs what.
- `tick::managed` keeps only people the server lists **and** who exist here
  **and** are uid ≥ 1000 and not admins. Root, system accounts and admins drop
  out here, every tick, whatever the server said.

**2. Codes** (`codes.rs`) — any request files in `/run/openscreentime/codes/`
are read and deleted. The file's owner is who asked. Root's needs no code;
anyone else's is checked against the TOTP secret (±30 s, each step once, 5
wrong → 15 min of refusals). A good one (or `sudo ost grant`) moves the
next stop N minutes later (default 30; from now if already stopped),
whatever the stop is — limit, bedtime or allowed hours. It becomes a local
override until that time (`until`). It is kept in `state.json` until it
has passed or the server's own override covers it.

**3. Count** — for each managed person with a session in use (a graphical
one that is Active, not locked and not idle, or a text login — a TTY or SSH
— that is Active and not idle): add the time since the last tick (at most
60 s) to today's total, to the current hour of the day, to each app they
have running (a catalog app, or anything a launcher in the app grid starts,
by that launcher's name — `apps.rs`), and — while a browser of theirs runs —
to the site they are on. That comes from the browser's own history
(`sites.rs`): every 30 s the agent runs `ost history` *as the kid*
(`setpriv`, under `timeout`), which copies the history file, reads the last
half hour of visits and prints site names. The newest visit holds the time
until the next one, for 30 minutes at most.

**4. Decide** — `rules::time::evaluate` (the shared rules crate) with the
person's rules, `used = here + elsewhere`, the server's `granted`, the
later of the server's override and a local one, and the pause (a pause
still beats an override). If the cached answer is from an earlier day, its
"today" numbers count as zero. Apps over their daily minutes join the blocked
apps.

**5. Enforce** — each step only acts when something differs:
- *A blocked site* points at 127.0.0.1 in `/etc/hosts`; from the first one
  on, `ost run` answers plain HTTP on loopback port 80 with one page: "this
  site is blocked" (`blockpage.rs`). HTTPS gets the browser's own error.
- *Out of time:* if we hold no lock record, read `/etc/shadow`, **save the
  record**, then `usermod -L` + `chage -E 0` (and out of `nopasswdlogin`, if
  they were in it) (`account.rs`), and
  `loginctl lock-session` on every unlocked graphical session and
  `loginctl terminate-session` on every text login (each tick). A text
  login has no lock screen; the desktop is never ended, only locked.
- *Allowed again:* restore exactly the recorded state — a password an admin
  had locked stays locked — and drop the record. Anyone we locked who is no
  longer managed gets the same.
- *Warnings* at 15, 5 and 1 minutes (`notify.rs`: the desktop's
  notification service via `gdbus`, as the user; all three are urgent, so
  they stay on screen until clicked away).
- *A blocked app already running:* a notification, then `kill -TERM` 60 s
  later (`procs.rs`). Only that person's processes, only catalog matches.
- *Sites:* every managed person's blocked domains → the block between the
  markers in `/etc/hosts` (`hosts.rs`), plus the browsers' DoH-off policy
  files while any site is blocked (`browsers.rs`).
- *Apps:* `setfacl -m u:USER:---` on the blocked apps' program files, each
  recorded before it's set; stale ones removed with `setfacl -x` (`acl.rs`).
- *Kid keys:* `/run/openscreentime/kid/<uid>` for `ost app` (`kid.rs`).
- *Launcher* (at start, not per tick): the "Screen Time" icon in the app
  grid runs `ost app` (`launcher.rs`).
- *Asks:* a parent's yes/no from the last answer → one notification per ask.
- `state.json` is saved (atomically, only if it changed).

**6. Sync** (`main.rs::sync_once` → `sync.rs`) — every `poll_secs`, `POST
/agent/sync` with the logins, every unsent day's totals, who is locked and
the local overrides (as `code_grants`, each with its `until`). A good answer replaces the cached
one; days before today are dropped, and so is each local override that has
passed or that the answer's `override_until` now covers. A failed one changes nothing: the
loop keeps the last answer, keeps counting, and tries again in a minute.

**Undo** — `ost recover` (`recover.rs`) walks the same records backwards:
hosts block out, browser files out, ACLs off, accounts restored, kid keys
and dconf lock removed, created folders deleted. The complete list of what
can change, with the by-hand undo for each, is
[`CHANGES-ON-YOUR-COMPUTER.md`](CHANGES-ON-YOUR-COMPUTER.md).

## Why the lock is two commands

Proven in a VM (Debian 12, GNOME 43, 2026-11-22):

| Test | Result |
|---|---|
| `chage -E 0 kid` alone, then the kid's password at GNOME's lock screen | **Unlocks.** GNOME's unlock does not check account expiry. Not enough on its own. |
| `usermod -L kid` (password disabled), password at the lock screen | Refused, stays locked. |
| `usermod -U kid`, same password | Unlocks. |
| Kid sets `org.gnome.desktop.lockdown disable-lock-screen true` | `loginctl lock-session` then does nothing — **bypass**. |
| System dconf lock on that key (`/etc/dconf/db/local.d/locks/`) | Kid gets "The key is not writable". Applies to sessions started after `dconf update`. |
| `usermod -L` only, then reboot / GDM restart | GDM **auto-login lets the kid back in** — bypass. |
| `usermod -L` + `chage -E 0`, GDM restart | Auto-login refused: "account has expired". |
| Expired kid: `sudo`, SSH | Refused (account phase). |
| Locked kid: new login on a text console (Ctrl+Alt+F4) | "Login incorrect". (2026-11-23) |
| Kid logged in on a text console *before* the stop | The login survived the lock and its time wasn't counted — **bypass**. Now text logins count as screen time and are ended at the stop. (2026-11-23) |

So the lock is **both** `usermod -L` and `chage -E 0`, then `loginctl
lock-session`; the unlock reverses both, restoring whatever the account had
before (a password an admin locked stays locked). The dconf lock is installed
once, at install time. Still to re-check on Debian 13 / GNOME 48.
