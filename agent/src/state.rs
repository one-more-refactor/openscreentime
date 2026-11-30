//! What the agent remembers, in `/var/lib/openscreentime/` (root only).
//! `state.json` — written only by the loop (and by install/recover while the
//! loop is stopped): the last server answer, usage not yet uploaded, local
//! grants, and the record of every change we made (locks, ACLs, created
//! paths) so each can be undone exactly. `agent.json` + `token` are written
//! once, by `ost pair`. All writes are atomic; it never stores a password.

use crate::account::{LockRecord, Login};
use crate::sync::{Answer, CodeGrant, SyncRequest, UsageRow};
use crate::system::System;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DIR: &str = "/var/lib/openscreentime";
pub const STATE: &str = "/var/lib/openscreentime/state.json";
pub const CONFIG: &str = "/var/lib/openscreentime/agent.json";
pub const TOKEN: &str = "/var/lib/openscreentime/token";

/// How long usage waits for an upload before it is dropped.
const KEEP_DAYS: usize = 31;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub ms: u64,
    /// Catalog id, or the app's name from its launcher → ms it was open.
    pub apps: BTreeMap<String, u64>,
    /// Site → ms (from the browser's history, see sites.rs).
    pub sites: BTreeMap<String, u64>,
    /// ms in each hour of the day, 0–23 (empty until something counted).
    pub hours: Vec<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The last good sync answer. Offline, it simply stays in force.
    pub answer: Option<Answer>,
    /// The local day that answer was given; its "today" numbers (granted,
    /// used elsewhere) only count on that day.
    pub answer_day: String,
    /// day → uid → usage.
    pub usage: BTreeMap<String, BTreeMap<u32, Usage>>,
    pub grants: Vec<CodeGrant>,
    /// uid → how the account was before we locked it.
    pub locks: BTreeMap<u32, LockRecord>,
    /// (user, path) for every `setfacl -m u:user:---` we hold.
    pub acls: BTreeSet<(String, String)>,
    /// Files that had no ACL at all before our first entry on them.
    pub acl_bare: BTreeSet<String>,
    /// Files and directories that didn't exist before we made them.
    pub created: Vec<String>,
    /// Ask ids whose answer the kid has been told.
    pub seen_asks: BTreeSet<String>,
}

/// Where the server is. World-readable, so `ost app` can find it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: String,
    pub device_id: String,
}

impl State {
    /// A missing file is a fresh start; an unreadable one is an error — we
    /// won't run with a lost record of what we changed.
    pub fn load(sys: &dyn System) -> Result<State, String> {
        match sys.read(STATE) {
            None => Ok(State::default()),
            Some(s) => serde_json::from_str(&s).map_err(|e| format!("{STATE}: {e}")),
        }
    }

    pub fn save(&self, sys: &dyn System) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if sys.read(STATE).as_deref() == Some(json.as_str()) {
            return Ok(()); // nothing changed: don't touch the disk
        }
        sys.write(STATE, &json, 0o600, 0)
            .inspect_err(|e| eprintln!("{e}"))
    }

    pub fn usage(&self, day: &str, uid: u32) -> Usage {
        let day = self.usage.get(day).and_then(|d| d.get(&uid));
        day.cloned().unwrap_or_default()
    }

    /// The latest end of an unlock code / `ost grant` override on this
    /// computer: "unlocked for N minutes from then, whatever the reason".
    pub fn local_override(&self, uid: u32) -> Option<DateTime<FixedOffset>> {
        let mine = self.grants.iter().filter(|g| g.uid == uid);
        mine.filter_map(grant_end).max()
    }

    pub fn request(&self, logins: Vec<Login>, utc_offset_min: i32) -> SyncRequest {
        let mut usage = vec![];
        for (day, rows) in &self.usage {
            for (uid, u) in rows {
                let secs = |m: &BTreeMap<String, u64>| {
                    m.iter().map(|(k, ms)| (k.clone(), ms / 1000)).collect()
                };
                usage.push(UsageRow {
                    uid: *uid,
                    day: day.clone(),
                    seconds: u.ms / 1000,
                    apps: secs(&u.apps),
                    sites: secs(&u.sites),
                    hours: u.hours.iter().map(|ms| ms / 1000).collect(),
                });
            }
        }
        SyncRequest {
            agent_version: env!("CARGO_PKG_VERSION"),
            utc_offset_min,
            logins,
            usage,
            locked: self.locks.keys().copied().collect(),
            asks: vec![],
            code_grants: self.grants.clone(),
        }
    }

    /// Take a fresh answer; every day before today has been uploaded in full.
    /// A local override stays until it has passed or the server's covers it.
    pub fn absorb(&mut self, answer: Answer, now: &DateTime<FixedOffset>) {
        let today = now.format("%Y-%m-%d").to_string();
        let covered = |g: &CodeGrant| {
            let end = grant_end(g);
            let server = answer.people.iter().find(|p| p.uid == g.uid);
            let server = server.and_then(|p| parse(p.override_until.as_deref()?));
            end.is_none_or(|e| e <= *now || server.is_some_and(|s| s >= e))
        };
        self.grants.retain(|g| !covered(g));
        self.usage.retain(|day, _| *day >= today);
        self.answer = Some(answer);
        self.answer_day = today;
    }

    /// Offline for weeks: keep the newest days only.
    pub fn prune(&mut self) {
        while self.usage.len() > KEEP_DAYS {
            self.usage.pop_first();
        }
    }
}

pub fn parse(rfc3339: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(rfc3339).ok()
}

fn grant_end(g: &CodeGrant) -> Option<DateTime<FixedOffset>> {
    parse(g.until.as_deref()?)
}

pub fn config(sys: &dyn System) -> Option<Config> {
    serde_json::from_str(&sys.read(CONFIG)?).ok()
}

pub fn token(sys: &dyn System) -> Option<String> {
    Some(sys.read(TOKEN)?.trim().to_string())
}
