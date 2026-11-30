//! One turn of the loop, every 10 s: who's there → count → decide →
//! enforce. The sync (in main.rs) only swaps in a new server answer; without
//! one the loop keeps going on the last, so offline changes nothing.
//! It wraps no mechanism itself — every effect goes through the module named
//! after it — and it never manages uid < 1000, root or an admin login,
//! whatever the server lists. Each step writes only when something changed.

use crate::account::{self, Login};
use crate::codes::{self, Gate, Incoming};
use crate::sessions::{self, Session};
use crate::state::{self, State};
use crate::sync::{CodeGrant, Person};
use crate::system::System;
use crate::{acl, apps, browsers, dconf, hosts, kid, launcher, notify, procs, sites};
use chrono::{DateTime, Duration, FixedOffset, Timelike};
use ost_rules::catalog::{self, App};
use ost_rules::time::{self, Day, StopReason, Verdict};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

/// Warnings go out when this many minutes are left.
const WARN_AT: [u32; 3] = [15, 5, 1];
/// A blocked app that is already running gets this long to close.
const CLOSE_AFTER_SECS: i64 = 60;
/// The most apps or sites kept per person per day.
const MAX_NAMES: usize = 200;

/// What the loop keeps between ticks but never writes down.
#[derive(Default)]
pub struct Memory {
    pub gate: Gate,
    pub sudo: account::SudoCache,
    /// uid → the warning threshold already shown.
    warned: BTreeMap<u32, u32>,
    /// pid → a blocked app we told to close.
    closing: BTreeMap<u32, Closing>,
    /// What running programs are called (apps.rs).
    names: apps::Names,
    /// The site each kid's browser history says they are on (sites.rs).
    sites: sites::Tracker,
    /// Some site is blocked: `ost run` starts the block page (blockpage.rs).
    pub sites_blocked: bool,
}

struct Closing {
    since: i64,
    uid: u32,
    app: String,
}

/// Runtime folders and the dconf lock. Run at `ost install` and whenever
/// `ost run` starts (so `systemctl start` after a recover restores it).
pub fn prepare(sys: &dyn System, st: &mut State) -> Result<(), String> {
    let dirs = [
        (state::DIR, 0o755),
        ("/run/openscreentime", 0o755),
        (kid::DIR, 0o755),
        (codes::DIR, 0o1777), // sticky + world-writable, like /tmp
    ];
    for (dir, mode) in dirs {
        if sys.resolve(dir).is_none() {
            sys.mkdir(dir, mode)?;
        }
    }
    if let Err(e) = dconf::install(sys, &mut st.created) {
        eprintln!("dconf lock not installed: {e}");
    }
    launcher::install(sys, &crate::exe(), &mut st.created);
    st.save(sys)
}

/// The people we manage: listed by the server, a login here, and allowed to
/// be managed at all (the second check of the first hard rule).
pub fn managed(st: &State, logins: &[Login]) -> Vec<(Login, Person)> {
    let Some(answer) = &st.answer else {
        return vec![];
    };
    let pick = |p: &Person| {
        let login = logins.iter().find(|l| l.uid == p.uid)?;
        account::manageable(login).then(|| (login.clone(), p.clone()))
    };
    answer.people.iter().filter_map(pick).collect()
}

pub fn tick(
    sys: &dyn System,
    st: &mut State,
    mem: &mut Memory,
    now: DateTime<FixedOffset>,
    elapsed_ms: u64,
) {
    let today = now.format("%Y-%m-%d").to_string();
    let logins = account::logins(sys, &mut mem.sudo);
    let sessions = sessions::list(sys);
    let procs = procs::scan(sys);
    let people = managed(st, &logins);

    // Codes first, so a good one unlocks in this very tick.
    for inc in codes::take(sys) {
        request(sys, st, mem, &logins, &people, inc, &now);
    }

    // 2. Count: only while a session of theirs is in use (sessions.rs), and
    // never more than a minute per tick (a stalled loop isn't screen time).
    // Where it goes: the hour of the day, every app that is open (a catalog
    // id, or the name its launcher has), and the site their browser is on.
    let step = elapsed_ms.min(60_000);
    mem.names.refresh(sys, now.timestamp());
    for (login, _) in &people {
        if !sessions.iter().any(|s| s.uid == login.uid && s.counts()) {
            continue;
        }
        let day = st.usage.entry(today.clone()).or_default();
        let usage = day.entry(login.uid).or_default();
        usage.ms += step;
        usage.hours.resize(24, 0);
        usage.hours[now.hour() as usize] += step;
        let mine = || procs.iter().filter(|p| p.uid == login.uid);
        let app = |p: &procs::Proc| match catalog::app_for_process(&p.comm) {
            Some(a) => Some(a.id.as_str()),
            None => mem.names.get(&p.comm),
        };
        let running: BTreeSet<&str> = mine().filter_map(app).collect();
        for app in running {
            add(&mut usage.apps, app, step);
        }
        if mine().any(|p| sites::BROWSERS.contains(&p.comm.as_str())) {
            let exe = crate::exe();
            let site = sites::current(sys, &mut mem.sites, login.uid, &exe, now.timestamp());
            if let Some(site) = site {
                add(&mut usage.sites, &site, step);
            }
        }
    }

    // 3 + 4. Decide and enforce, person by person.
    let (mut domains, mut acls, mut seen) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (login, person) in &people {
        let usage = st.usage(&today, login.uid);
        let verdict = evaluate(st, person, &now);

        // Apps over their daily minutes are blocked for the rest of the day.
        let mut rules = person.rules.clone();
        for (id, minutes) in &person.rules.app_limits {
            if usage.apps.get(id).copied().unwrap_or(0) >= u64::from(*minutes) * 60_000 {
                rules.blocked_apps.push(id.clone());
            }
        }
        domains.extend(rules.blocked_domains());
        let blocked = rules.blocked_app_defs();
        for app in &blocked {
            for path in acl::targets(sys, app) {
                acls.insert((login.name.clone(), path));
            }
        }

        let mine: Vec<&Session> = sessions.iter().filter(|s| s.uid == login.uid).collect();
        if verdict.allowed {
            unlock(sys, st, login.uid);
            warn(sys, mem, login, &verdict, &mine);
        } else {
            lock(sys, st, login, &mine);
        }
        close_blocked(
            sys,
            mem,
            login,
            &blocked,
            &procs,
            now.timestamp(),
            &mut seen,
        );
    }
    mem.closing.retain(|pid, _| seen.contains(pid));

    // Anyone we locked who is no longer managed gets their account back.
    let managed_uids: Vec<u32> = people.iter().map(|(l, _)| l.uid).collect();
    let orphans: Vec<u32> = st.locks.keys().copied().collect();
    for uid in orphans.into_iter().filter(|u| !managed_uids.contains(u)) {
        unlock(sys, st, uid);
    }

    hosts::apply(sys, &domains);
    mem.sites_blocked = !domains.is_empty();
    browsers::apply(sys, !domains.is_empty(), &mut st.created);
    acl::reconcile(sys, st, &acls);
    kid::reconcile(sys, &people);
    answered(sys, st, &people);
    st.prune();
    let _ = st.save(sys);
}

/// Count `step` for a name; a day's list stops growing at [`MAX_NAMES`].
fn add(totals: &mut BTreeMap<String, u64>, name: &str, step: u64) {
    if totals.len() < MAX_NAMES || totals.contains_key(name) {
        *totals.entry(name.to_string()).or_default() += step;
    }
}

/// The rules function for one person right now, on what we know.
fn evaluate(st: &State, person: &Person, now: &DateTime<FixedOffset>) -> Verdict<FixedOffset> {
    let today = now.format("%Y-%m-%d").to_string();
    // The answer's "today" numbers only count on the day it was given.
    let (granted, elsewhere) = match st.answer_day == today {
        true => (person.granted_secs_today, person.used_secs_elsewhere_today),
        false => (0, 0),
    };
    let used_secs = st.usage(&today, person.uid).ms / 1000 + elsewhere;
    let day = Day {
        used_secs,
        granted_secs: granted,
    };
    // The later of the server's override and one made here.
    let server = person.override_until.as_deref().and_then(state::parse);
    let until = server.max(st.local_override(person.uid));
    time::evaluate(&person.rules, now, day, until.as_ref(), person.paused)
}

/// The lock: the account, then every unlocked graphical session gets the
/// lock screen and every text login (TTY, SSH) is ended (again each tick,
/// in case one comes back).
fn lock(sys: &dyn System, st: &mut State, login: &Login, sessions: &[&Session]) {
    if !st.locks.contains_key(&login.uid) && !lock_account(sys, st, login) {
        return;
    }
    for s in sessions.iter().filter(|s| s.graphical && !s.locked) {
        sessions::lock(sys, &s.id);
    }
    for s in sessions.iter().filter(|s| s.text) {
        eprintln!("ending {}'s text login {}", login.name, s.id);
        sessions::end(sys, &s.id);
    }
}

/// Record the account as it is, save that, then lock it.
fn lock_account(sys: &dyn System, st: &mut State, login: &Login) -> bool {
    let Some(rec) = account::snapshot(sys, &login.name) else {
        eprintln!("{}: not in /etc/shadow; can't lock", login.name);
        return false;
    };
    st.locks.insert(login.uid, rec.clone());
    if st.save(sys).is_err() {
        st.locks.remove(&login.uid); // never change what we couldn't write down
        return false;
    }
    eprintln!("locking {}", login.name);
    let (title, body) = ("Time's up", "The screen locks now.");
    notify::send(sys, login, title, body, true);
    if let Err(e) = account::lock(sys, &rec) {
        eprintln!("{e}");
        let _ = account::restore(sys, &rec); // half a lock helps nobody; retry next tick
        st.locks.remove(&login.uid);
        return false;
    }
    true
}

/// The unlock: put back what the record says, for accounts we locked only.
fn unlock(sys: &dyn System, st: &mut State, uid: u32) {
    let Some(rec) = st.locks.get(&uid).cloned() else {
        return;
    };
    match account::restore(sys, &rec) {
        Ok(()) => {
            eprintln!("unlocked {}", rec.name);
            st.locks.remove(&uid);
        }
        Err(e) => eprintln!("{e}"),
    }
}

fn warn(
    sys: &dyn System,
    mem: &mut Memory,
    login: &Login,
    v: &Verdict<FixedOffset>,
    sessions: &[&Session],
) {
    let Some(left) = v.minutes_left.filter(|m| *m <= WARN_AT[0]) else {
        mem.warned.remove(&login.uid); // plenty of time (again): re-arm
        return;
    };
    let threshold = WARN_AT
        .into_iter()
        .filter(|t| left <= *t)
        .min()
        .unwrap_or(1);
    if mem.warned.get(&login.uid) == Some(&threshold) || !sessions.iter().any(|s| s.graphical) {
        return;
    }
    mem.warned.insert(login.uid, threshold);
    let why = match v.reason {
        Some(StopReason::Bedtime) => "it's bedtime",
        Some(StopReason::OutsideHours) => "the allowed hours end",
        _ => "today's screen time is used up",
    };
    let at = v
        .stop_at
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default();
    let title = format!("{left} minute{} left", if left == 1 { "" } else { "s" });
    let body = format!(
        "The screen locks at {at}: {why}. Save your work, \
         or open Screen Time to ask for more."
    );
    // Urgent, so it stays on screen until clicked away, not a 10 s toast.
    notify::send(sys, login, &title, &body, true);
}

/// A blocked app that is already running: tell them, then SIGTERM a minute
/// later. Only this person's processes, only catalog matches.
fn close_blocked(
    sys: &dyn System,
    mem: &mut Memory,
    login: &Login,
    blocked: &[&App],
    procs: &[procs::Proc],
    now: i64,
    seen: &mut BTreeSet<u32>,
) {
    for p in procs.iter().filter(|p| p.uid == login.uid) {
        let app = catalog::app_for_process(&p.comm);
        let Some(app) = app.filter(|a| blocked.iter().any(|b| b.id == a.id)) else {
            continue;
        };
        seen.insert(p.pid);
        match mem.closing.get(&p.pid) {
            Some(c) if c.uid == p.uid && c.app == app.id => {
                if now - c.since >= CLOSE_AFTER_SECS {
                    procs::terminate(sys, p.pid);
                }
            }
            _ => {
                let told = mem
                    .closing
                    .values()
                    .any(|c| c.uid == p.uid && c.app == app.id);
                if !told {
                    let title = format!("{} is blocked now", app.name);
                    let body = "It closes in a minute. Save your work.";
                    notify::send(sys, login, &title, body, false);
                }
                let app = app.id.clone();
                mem.closing.insert(
                    p.pid,
                    Closing {
                        since: now,
                        uid: p.uid,
                        app,
                    },
                );
            }
        }
    }
}

/// Tell a kid what a parent said to their ask — once per ask id.
fn answered(sys: &dyn System, st: &mut State, people: &[(Login, Person)]) {
    let Some(answer) = &st.answer else { return };
    let mut seen = std::collections::BTreeSet::new();
    for ask in &answer.asks {
        let Some((l, _)) = people.iter().find(|(l, _)| l.uid == ask.uid) else {
            continue;
        };
        let msg = match ask.status.as_str() {
            "approved" => format!("Your parent said yes: +{} min", ask.minutes),
            "denied" => "Your parent said no".to_string(),
            _ => continue, // still waiting
        };
        if !st.seen_asks.contains(&ask.id) {
            notify::send(sys, l, &msg, "", false);
        }
        seen.insert(ask.id.clone());
    }
    st.seen_asks = seen; // only ids the server still lists: stays small
}

/// An unlock-code (or `sudo ost grant`) request.
fn request(
    sys: &dyn System,
    st: &mut State,
    mem: &mut Memory,
    logins: &[Login],
    people: &[(Login, Person)],
    inc: Incoming,
    now: &DateTime<FixedOffset>,
) {
    let from = logins.iter().find(|l| l.uid == inc.from_uid);
    let who = inc
        .req
        .for_user
        .clone()
        .or_else(|| from.map(|l| l.name.clone()));
    let who = who.unwrap_or_default();
    let reply = |msg: &str| match from {
        Some(f) if f.uid != 0 => notify::send(sys, f, "Unlock code", msg, false),
        _ => eprintln!("grant for {who}: {msg}"),
    };
    let Some((target, person)) = people.iter().find(|(l, _)| l.name == who) else {
        return reply(&format!("{who} isn't managed on this computer."));
    };
    let secret = st.answer.as_ref().and_then(|a| a.unlock_secret.as_deref());
    let checked = match (&inc.req.code, inc.from_uid) {
        (None, 0) => Ok(()), // root's own file: no code needed
        (None, _) => Err("No code given.".to_string()),
        (Some(code), _) => mem.gate.check(secret, code, now.timestamp() as u64),
    };
    match checked {
        Ok(()) => {
            let minutes = inc.req.minutes.unwrap_or(30).clamp(1, 12 * 60);
            // More time = the next stop moves N minutes later (from now if
            // stopped). Nothing ahead to move: a no-op, still reported.
            let v = evaluate(st, person, now);
            let base = if v.allowed { v.stop_at } else { Some(*now) };
            let until = base.map(|b| (b + Duration::minutes(minutes.into())).to_rfc3339());
            let (id, uid, at) = (uuid(), target.uid, now.to_rfc3339());
            st.grants.push(CodeGrant {
                id,
                uid,
                minutes,
                at,
                until,
            });
            reply(&format!("{minutes} more minutes for {}.", target.name));
        }
        Err(e) => reply(&e),
    }
}

/// A random (v4) UUID for a grant's client id.
fn uuid() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut b);
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}
