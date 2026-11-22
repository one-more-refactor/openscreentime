//! Keeps a kid from switching the lock screen off. Any user may set
//! `org.gnome.desktop.lockdown disable-lock-screen true`, after which
//! `loginctl lock-session` does nothing. A system dconf lock pins the key at
//! its default (false) for sessions started after `dconf update`.
//! Wraps `/etc/dconf/db/local.d/locks/` and `dconf update`. It writes the
//! `user` profile only if there is none, and never edits one that exists.

use crate::system::{make_parents, System};

pub const LOCK: &str = "/etc/dconf/db/local.d/locks/openscreentime";
pub const PROFILE: &str = "/etc/dconf/profile/user";
pub const DB: &str = "/etc/dconf/db/local";
const LOCK_TEXT: &str = "# OpenScreenTime: the lock screen can't be switched off.\n\
                         /org/gnome/desktop/lockdown/disable-lock-screen\n";
const PROFILE_TEXT: &str = "user-db:user\nsystem-db:local\n";

pub fn install(sys: &dyn System, created: &mut Vec<String>) -> Result<(), String> {
    // A lock only counts if the user profile reads the "local" database.
    match sys.read(PROFILE) {
        None if sys.resolve(PROFILE).is_none() => {
            make_parents(sys, PROFILE, created);
            sys.write(PROFILE, PROFILE_TEXT, 0o644, 0)?;
            created.push(PROFILE.into());
        }
        Some(p) if !p.lines().any(|l| l.trim() == "system-db:local") => {
            eprintln!("warning: {PROFILE} has no system-db:local; the lock-screen lock won't apply")
        }
        _ => {}
    }
    if sys.read(LOCK).as_deref() == Some(LOCK_TEXT) {
        return Ok(());
    }
    let had_db = sys.resolve(DB).is_some();
    make_parents(sys, LOCK, created);
    sys.write(LOCK, LOCK_TEXT, 0o644, 0)?;
    created.push(LOCK.into());
    sys.run("dconf", &["update"])?;
    if !had_db {
        created.push(DB.into()); // compiled by `dconf update`, ours to remove
    }
    Ok(())
}

/// Take the lock out again. `ost recover` removes the files it created
/// afterwards and calls [`update`].
pub fn remove(sys: &dyn System) {
    if sys.read(LOCK).as_deref() == Some(LOCK_TEXT) {
        let _ = sys.remove(LOCK);
    }
}

pub fn update(sys: &dyn System) {
    if sys.resolve("/etc/dconf/db").is_some() {
        let _ = sys.run("dconf", &["update"]);
    }
}
