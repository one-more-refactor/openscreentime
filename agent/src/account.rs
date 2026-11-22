//! Who has a login here, who is an admin, and the lock itself.
//! Wraps `/etc/passwd` and `/etc/group` (read only), `/etc/shadow` (read only,
//! to learn an account's state before we lock it), `usermod -L/-U` and
//! `chage -E`. GNOME's unlock ignores expiry and auto-login ignores a locked
//! password, so the lock is both (proven in a VM, see docs/REWRITE.md).
//! It never edits those files itself, never touches uid < 1000 or an admin,
//! and never unlocks an account it holds no lock record for.

use crate::system::System;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// A login on this computer, as the server sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub uid: u32,
    pub name: String,
    pub full_name: String,
    pub admin: bool,
}

/// Members of these groups can become root, so they are admins.
const ADMIN_GROUPS: [&str; 4] = ["sudo", "wheel", "adm", "admin"];

/// `sudo -l -U` answers, per login name, for 10 minutes (memory only).
#[derive(Default)]
pub struct SudoCache(BTreeMap<String, (Instant, bool)>);

/// Root plus every human login; admin = uid 0, an admin group, or any
/// sudo rights of their own (a line in /etc/sudoers or sudoers.d).
pub fn logins(sys: &dyn System, cache: &mut SudoCache) -> Vec<Login> {
    let mut out = from_files(sys);
    for l in out.iter_mut().filter(|l| !l.admin) {
        let fresh = cache
            .0
            .get(&l.name)
            .filter(|c| c.0.elapsed() < Duration::from_secs(600));
        l.admin = match fresh {
            Some(c) => c.1,
            None => {
                let admin = has_sudo(sys, &l.name);
                cache.0.insert(l.name.clone(), (Instant::now(), admin));
                admin
            }
        };
    }
    out
}

/// Fail safe: only sudo's own "not allowed" means no; an error means yes.
fn has_sudo(sys: &dyn System, name: &str) -> bool {
    let out = sys.query("env", &["LC_ALL=C", "sudo", "-l", "-U", name]);
    !out.unwrap_or_else(|e| e)
        .contains("is not allowed to run sudo")
}

fn from_files(sys: &dyn System) -> Vec<Login> {
    let group = sys.read("/etc/group").unwrap_or_default();
    let (mut admin_gids, mut admin_members) = (vec![], vec![]);
    for line in group.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 && ADMIN_GROUPS.contains(&f[0]) {
            admin_gids.push(f[2].to_string());
            admin_members.extend(f[3].split(',').filter(|s| !s.is_empty()).map(String::from));
        }
    }
    let passwd = sys.read("/etc/passwd").unwrap_or_default();
    passwd
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            let uid: u32 = f.get(2)?.parse().ok()?;
            let shell = *f.get(6)?;
            let human = (1000..60000).contains(&uid)
                && !shell.ends_with("nologin")
                && !shell.ends_with("false");
            (uid == 0 || human).then(|| Login {
                uid,
                name: f[0].to_string(),
                full_name: f[4].split(',').next().unwrap_or("").to_string(),
                admin: uid == 0
                    || admin_gids.iter().any(|g| g == f[3])
                    || admin_members.iter().any(|m| m == f[0]),
            })
        })
        .collect()
}

/// The first hard rule: may this login ever be managed? Checked at pairing
/// and again on every tick, whatever the server says.
pub fn manageable(l: &Login) -> bool {
    l.uid >= 1000 && l.uid != 0 && !l.admin
}

/// How an account looked before we locked it — what the unlock puts back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockRecord {
    pub name: String,
    /// The password was already locked (`!…`) — by an admin, not us.
    pub was_locked: bool,
    /// The password was empty; `usermod -U` refuses to restore that.
    pub was_empty: bool,
    /// `/etc/shadow` field 8 (days since 1970; empty = never expires).
    pub expire: String,
    /// Was in `nopasswdlogin`, which we took them out of while locked.
    #[serde(default)]
    pub was_nopasswd: bool,
}

/// GDM lets members of this group in with no password at all — around
/// `usermod -L` — so a locked account leaves it until unlocked.
const NOPASSWD: &str = "nopasswdlogin";

fn in_nopasswd(sys: &dyn System, name: &str) -> bool {
    let group = sys.read("/etc/group").unwrap_or_default();
    group.lines().any(|l| {
        let f: Vec<&str> = l.split(':').collect();
        f.len() >= 4 && f[0] == NOPASSWD && f[3].split(',').any(|m| m == name)
    })
}

/// Read the account's current state, to record before locking.
pub fn snapshot(sys: &dyn System, name: &str) -> Option<LockRecord> {
    let shadow = sys.read("/etc/shadow")?;
    shadow.lines().find_map(|line| {
        let f: Vec<&str> = line.split(':').collect();
        (f.len() >= 8 && f[0] == name).then(|| LockRecord {
            name: name.to_string(),
            was_locked: f[1].starts_with('!'),
            was_empty: f[1].is_empty(),
            expire: f[7].to_string(),
            was_nopasswd: in_nopasswd(sys, name),
        })
    })
}

/// Lock: password disabled (stops GNOME's unlock) and account expired (stops
/// auto-login, sudo, SSH). The caller has saved the record first.
pub fn lock(sys: &dyn System, rec: &LockRecord) -> Result<(), String> {
    let name = rec.name.as_str();
    if rec.was_nopasswd && in_nopasswd(sys, name) {
        sys.run("gpasswd", &["-d", name, NOPASSWD])?;
    }
    sys.run("usermod", &["-L", name])?;
    sys.run("chage", &["-E", "0", name]).map(drop)
}

/// Unlock: put back exactly what [`snapshot`] saw. A password that was
/// locked before stays locked.
pub fn restore(sys: &dyn System, rec: &LockRecord) -> Result<(), String> {
    // Back into the group only if we took them out (and only once).
    if rec.was_nopasswd && !in_nopasswd(sys, &rec.name) {
        sys.run("gpasswd", &["-a", &rec.name, NOPASSWD])?;
    }
    if rec.was_empty {
        sys.run("usermod", &["-p", "", &rec.name])?;
    } else if !rec.was_locked {
        sys.run("usermod", &["-U", &rec.name])?;
    }
    let expire = if rec.expire.is_empty() {
        "-1"
    } else {
        &rec.expire
    };
    sys.run("chage", &["-E", expire, &rec.name]).map(drop)
}
