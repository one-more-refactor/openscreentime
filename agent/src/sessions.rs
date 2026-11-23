//! Who is at the screen right now.
//! Wraps `loginctl list-sessions` / `show-session` (read),
//! `loginctl lock-session` (the GNOME lock screen) and
//! `loginctl terminate-session` (a text login, at a stop).
//! User sessions count: graphical ones while in front and unlocked, text
//! ones (a TTY, SSH) while active and not idle. A graphical session is never
//! ended, only locked, so no work is lost; a text login has no lock screen,
//! so at a stop it is ended.

use crate::system::System;

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub uid: u32,
    pub active: bool,
    pub locked: bool,
    pub idle: bool,
    pub graphical: bool,
    /// Any other user login: a text console (Ctrl+Alt+F3) or SSH.
    pub text: bool,
}

impl Session {
    /// Does this session use screen time right now?
    pub fn counts(&self) -> bool {
        self.active && !self.idle && (self.text || (self.graphical && !self.locked))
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
            let user = get("Class") == "user";
            let graphical = user && matches!(get("Type").as_str(), "x11" | "wayland" | "mir");
            Some(Session {
                id,
                uid,
                active: get("Active") == "yes",
                locked: get("LockedHint") == "yes",
                idle: get("IdleHint") == "yes",
                graphical,
                text: user && !graphical,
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

/// End a text login (its shell and everything started from it). Only used
/// at a stop, only on text sessions: the account is locked first, so the
/// person can't log straight back in.
pub fn end(sys: &dyn System, id: &str) {
    if let Err(e) = sys.run("loginctl", &["terminate-session", id]) {
        eprintln!("terminate-session {id}: {e}");
    }
}
