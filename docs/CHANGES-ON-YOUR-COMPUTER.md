# What OpenScreenTime changes on your computer

This is the complete list. The agent (`ost`, running as root) changes
nothing that isn't in this table — a test runs the agent against a pretend
computer and fails if it writes anywhere else. Every change is something you
could type yourself, and the last column says how to take it back by hand.

Words used below: **USER** is the child's login name (for example `mia`).
"While blocked" means only while some rule is in force; the agent takes the
change back by itself when the rule ends.

| What changes | Why | When | Undo by hand |
|---|---|---|---|
| `/etc/systemd/system/openscreentime.service` | Starts the agent at boot and restarts it 10 s after a crash. Nothing in it stops you from running `systemctl stop`. | `sudo ost install` | `sudo systemctl disable --now openscreentime && sudo rm /etc/systemd/system/openscreentime.service && sudo systemctl daemon-reload` |
| `/usr/local/bin/ost` | The program itself (put there by the install script). | Install | `sudo rm /usr/local/bin/ost` |
| `/usr/local/share/applications/openscreentime.desktop` | The **Screen Time** icon in the app grid; it runs `ost app`. | Install, and whenever the service starts | `sudo rm /usr/local/share/applications/openscreentime.desktop` |
| `/usr/local/share/icons/hicolor/scalable/apps/openscreentime.svg` | That icon's picture (also shown on the notifications). Folders on the way are created only if missing, and recorded. | Same as above | `sudo rm /usr/local/share/icons/hicolor/scalable/apps/openscreentime.svg` |
| `/var/lib/openscreentime/state.json` | The agent's memory: the last rules from your server, today's minutes, and a record of every change below so each one can be undone exactly. Readable by root only. | Every 10 s while running | `sudo rm -r /var/lib/openscreentime` (after undoing the rows below — it's the record of them) |
| `/var/lib/openscreentime/agent.json` | Your server's address (readable by everyone, so a child's `ost app` can find it). | `sudo ost pair` | (as above) |
| `/var/lib/openscreentime/token` | This computer's key for talking to your server. Root only. | `sudo ost pair` | (as above) |
| `/etc/shadow` — the child's account, via `usermod -L USER` and `chage -E 0 USER` | **The lock.** `usermod -L` stops the lock screen accepting the password; `chage -E 0` stops automatic login, `sudo` and SSH. Both are needed (GNOME ignores one or the other). The agent first writes down how the account was, and the unlock puts exactly that back — a password an admin locked stays locked. Admin logins and system accounts are never touched. | While the child is out of time, at bedtime, outside allowed hours, or paused | `sudo usermod -U USER && sudo chage -E -1 USER` (if the account had an expiry date of its own, use `sudo chage -E YYYY-MM-DD USER` instead) |
| `/etc/group` — the child's membership in `nopasswdlogin`, via `gpasswd -d USER nopasswdlogin` | GNOME lets members of `nopasswdlogin` log in and unlock with no password at all, which would get around the lock. **Only if the child was in that group**: the agent writes that down, takes them out while locked, and puts them back at unlock. Nobody is ever added who wasn't in it before. | Same as the lock | `sudo gpasswd -a USER nopasswdlogin` (only if they were in it before) |
| The lock screen, via `loginctl lock-session` | Shows GNOME's normal lock screen on the child's session. The desktop session is never closed, so nothing is lost. | Same as the lock | Nothing to undo; the child unlocks with their password once time is allowed again |
| The child's text logins, via `loginctl terminate-session` | A login on a text console (Ctrl+Alt+F3) or over SSH has no lock screen, so at a stop it is ended (whatever runs in it closes). Only the child's own, never a desktop session, never anyone else's. While in use, these logins count as screen time. | Same as the lock | Nothing to undo; the child logs in again once time is allowed |
| `/etc/dconf/db/local.d/locks/openscreentime` | Stops a child switching the lock screen off (`disable-lock-screen`). Applies to sessions started after it is installed. | Install, and whenever the service starts | `sudo rm /etc/dconf/db/local.d/locks/openscreentime && sudo dconf update` |
| `/etc/dconf/profile/user` | Tells dconf to read the system settings above. **Only created if you don't have one**; an existing one is never edited. | Same as above, only if missing | `sudo rm /etc/dconf/profile/user` (only if `ost` created it — `ost recover` knows) |
| `/etc/dconf/db/local` | The compiled settings file `dconf update` makes from the folder above. | Same as above | `sudo dconf update` after removing the lock file; `sudo rm /etc/dconf/db/local` if it wasn't there before |
| `/etc/hosts` — only the lines between `# BEGIN openscreentime` and `# END openscreentime` | **Site blocking.** Each blocked site (plus `www.` and `m.`) points nowhere (`0.0.0.0` and `::`). Every other line is left exactly as it is. It is machine-wide: on a shared computer everyone's blocked sites apply to every login. `/etc/hosts` has no wildcards, so other subdomains of a site still work. | While a site is blocked | `sudoedit /etc/hosts` and delete the lines from `# BEGIN openscreentime` to `# END openscreentime` |
| `/etc/chromium/policies/managed/openscreentime.json` | Turns off "secure DNS" in Chromium, which would skip `/etc/hosts`. | While a site is blocked | `sudo rm /etc/chromium/policies/managed/openscreentime.json` |
| `/etc/opt/chrome/policies/managed/openscreentime.json` | The same for Google Chrome. | While a site is blocked | `sudo rm /etc/opt/chrome/policies/managed/openscreentime.json` |
| `/etc/brave/policies/managed/openscreentime.json` | The same for Brave. | While a site is blocked | `sudo rm /etc/brave/policies/managed/openscreentime.json` |
| `/etc/firefox/policies/policies.json` | The same for Firefox. **Only if you don't already have this file**; if you do, it is never touched (and Firefox's secure DNS can then skip the site blocks). | While a site is blocked, only if missing | `sudo rm /etc/firefox/policies/policies.json` (only if its whole content is the one `DNSOverHTTPS` line) |
| The folders above these policy files | Created only if missing, and recorded. | With the file | `sudo rmdir` each folder `ost` created (`ost recover` knows which) |
| Program files of a blocked app (e.g. `/usr/bin/steam`, `/var/lib/flatpak/app/ID`) — a file ACL | **App blocking.** `setfacl -m u:USER:--- FILE` stops that one child starting it; everyone else is unaffected. Each one is recorded and removed exactly; if the file had no ACL before, `setfacl -b` then clears the leftover mask so it is exactly as it was (a file with an ACL of its own is never `-b`'d). | While the app is blocked (or over its daily minutes) | `sudo setfacl -x u:USER FILE`, then `sudo setfacl -b FILE` if it had no ACL before (list files with extra ACLs: `getfacl -R -s -p /usr/bin /usr/games /opt`) |
| A running blocked app gets `SIGTERM` | Closes an app that was already open when it became blocked — after a notification and a minute's wait, only the child's own processes, only apps from the built-in list. | When an app becomes blocked while open | Nothing to undo (the child can't restart it while blocked) |
| Notifications, via `gdbus call … org.freedesktop.Notifications.Notify` as the child | "15 minutes left", "5", "1" (these stay on screen until clicked away), "Time's up", answers to unlock codes and to asking for more time. | Before a stop | Nothing to undo |
| `/run/openscreentime/kid/<uid>` | The child's key to their own page in `ost app`. Readable only by that child. Gone at reboot. | While running | `sudo rm -r /run/openscreentime` |
| `/run/openscreentime/codes/<request>` | A drop box (like `/tmp`) where `ost code` leaves an unlock-code request; the agent reads and deletes it. Gone at reboot. | When someone types a code or uses `ost grant` | (as above) |

Temporary files: every file above is written as `NAME.ost-tmp` next to it
and then renamed into place, so nothing is ever half-written.

What it **never** does: edit PAM, sudoers or `/etc/resolv.conf`; touch a
firewall (nftables/iptables); run its own DNS server; use `chattr`; update
itself; close a desktop session; manage root, a system account (uid below
1000), anyone in the `sudo`, `wheel`, `adm` or `admin` group, or anyone with
sudo rights of their own (a line in `/etc/sudoers` or `/etc/sudoers.d/`,
checked with `sudo -l -U NAME`; if that check fails or is unclear, the login
is treated as an admin) — even if the server asks.

## If everything goes wrong

From any admin login (or a recovery shell):

```sh
sudo ost recover
```

That stops and disables the service, unlocks every account it locked
(back to exactly how each was), removes every ACL, the hosts block, the
browser files, the dconf lock and the kid keys, and deletes the folders it
created. Run it again if it reports something it couldn't undo.
`sudo ost uninstall` does the same and then removes the program, the service
and `/var/lib/openscreentime`.

If `ost` itself is broken or gone, the same by hand:

```sh
sudo systemctl disable --now openscreentime
sudo usermod -U USER && sudo chage -E -1 USER      # for each child
sudo gpasswd -a USER nopasswdlogin                 # only if they were in it before
sudoedit /etc/hosts                                # delete the openscreentime block
sudo rm -f /etc/{chromium,brave}/policies/managed/openscreentime.json \
           /etc/opt/chrome/policies/managed/openscreentime.json
sudo rm -f /etc/dconf/db/local.d/locks/openscreentime && sudo dconf update
getfacl -R -s -p /usr/bin /usr/local/bin /usr/games /opt /var/lib/flatpak/app   # files with extra ACLs;
sudo setfacl -x u:USER FILE                       # for each one naming the child
sudo setfacl -b FILE                              # …if it had no ACL before ost
```

Leave `/etc/firefox/policies/policies.json` and `/etc/dconf/profile/user`
alone unless you know `ost` created them (`sudo cat
/var/lib/openscreentime/state.json` lists what it created under
`"created"`). The kid lock only needs the `usermod -U` + `chage -E -1` pair:
if an admin had locked that password before, use only `chage -E -1`.
