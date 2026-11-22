//! Who is at the screen right now.
//! Wraps `loginctl list-sessions` / `show-session` (read) and
//! `loginctl lock-session` (the GNOME lock screen).
//! Only graphical user sessions count. It never kills or terminates a
//! session — locking is the strongest thing it does.

use crate::system::System;

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub uid: u32,
    pub active: bool,
    pub locked: bool,
    pub idle: bool,
    pub graphical: bool,
}

impl Session {
    /// Does this session use screen time right now?
    pub fn counts(&self) -> bool {
        self.graphical && self.active && !self.locked && !self.idle
    }
}

const PROPS: &str = "-p Name -p Active -p LockedHint -p IdleHint -p Type -p Class";

pub fn list(sys: &dyn System) -> Vec<Session> {
    let out = sys
        .query("loginctl", &["list-sessions", "--no-legend"])
        .unwrap_or_default();
    out.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let id = words.next()?.to_string();
            let uid = words.next()?.parse().ok()?;
            let mut args = vec!["show-session", &id];
            args.extend(PROPS.split(' '));
            let props = sys.query("loginctl", &args).unwrap_or_default();
            let get = |key: &str| {
                props
                    .lines()
                    .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                    .unwrap_or("")
                    .to_string()
            };
            Some(Session {
                id,
                uid,
                active: get("Active") == "yes",
                locked: get("LockedHint") == "yes",
                idle: get("IdleHint") == "yes",
                graphical: matches!(get("Type").as_str(), "x11" | "wayland" | "mir")
                    && get("Class") == "user",
            })
        })
        .collect()
}

/// Bring up the lock screen. GNOME honours this unless the user switched
/// the lock screen off — which the dconf lock (`dconf.rs`) prevents.
pub fn lock(sys: &dyn System, id: &str) {
    if let Err(e) = sys.run("loginctl", &["lock-session", id]) {
        eprintln!("lock-session {id}: {e}");
    }
}
