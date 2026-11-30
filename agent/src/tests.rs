//! The hard rules, each one a test, all on the fake computer.

use crate::codes::{self, Gate};
use crate::state::{self, State};
use crate::sync::{Answer, AskStatus, CodeGrant, Person};
use crate::system::{fake::Fake, System};
use crate::tick::{self, Memory};
use crate::{apps, blockpage, hosts, recover, sites};
use chrono::{DateTime, Duration, FixedOffset};
use ost_rules::Rules;
use std::collections::{BTreeMap, BTreeSet};

const SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"; // "12345678901234567890"
const HOSTS: &str = "127.0.0.1\tlocalhost\n# mine\n::1 localhost\n";
const MIA_PW: &str = "$y$j9T$hash";

fn now() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-22T15:00:00+01:00").unwrap()
}

/// A Debian laptop: root, an admin (philip, in sudo), a service account
/// with a shell (uid 999), and a kid (mia). Steam is installed.
fn world() -> Fake {
    let f = Fake::default();
    f.file(
        "/etc/passwd",
        "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1::/:/usr/sbin/nologin\n\
         svc:x:999:999::/srv:/bin/bash\nphilip:x:1000:1000:Philip,,,:/home/philip:/bin/bash\n\
         mia:x:1001:1001:Mia,,,:/home/mia:/bin/bash\n",
    );
    f.file("/etc/group", "sudo:x:27:philip\nmia:x:1001:\n");
    f.file(
        "/etc/shadow",
        &format!(
            "root:!:19000:0:99999:7:::\nsvc:$y$s:19000:0:99999:7:::\n\
             philip:$y$p:19000:0:99999:7:::\nmia:{MIA_PW}:19000:0:99999:7:::\n"
        ),
    );
    f.file("/etc/hosts", HOSTS);
    f.file("/usr/bin/steam", "#!/bin/sh");
    f.file("/proc/1/status", "Name:\tsystemd\nUid:\t0\t0\t0\t0\n");
    f.file("/proc/1/comm", "systemd\n");
    f.dirs.borrow_mut().insert("/etc/dconf/db".into());
    let mut sessions = String::new();
    for (id, uid, name) in [
        ("2", 1001, "mia"),
        ("3", 1000, "philip"),
        ("4", 999, "svc"),
        ("5", 0, "root"),
    ] {
        sessions += &format!("{id:>6} {uid} {name} seat0 tty{id}\n");
        session(&f, id, "yes", "no", "no", "wayland");
    }
    f.reply("loginctl list-sessions --no-legend", &sessions);
    no_sudo(&f, "mia");
    f
}

/// What `sudo -l -U` says for a login without sudo rights of its own.
fn no_sudo(f: &Fake, name: &str) {
    let msg = format!("User {name} is not allowed to run sudo on carl.\n");
    f.reply(&format!("env LC_ALL=C sudo -l -U {name}"), &msg);
}

fn session(f: &Fake, id: &str, active: &str, locked: &str, idle: &str, kind: &str) {
    f.reply(
        &format!("loginctl show-session {id} -p Name -p Active -p LockedHint -p IdleHint -p Type -p Class"),
        &format!("Name=x\nActive={active}\nLockedHint={locked}\nIdleHint={idle}\nType={kind}\nClass=user\n"),
    );
}

fn running(f: &Fake, pid: u32, uid: u32, comm: &str) {
    f.file(
        &format!("/proc/{pid}/status"),
        &format!("Uid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
    );
    f.file(&format!("/proc/{pid}/comm"), &format!("{comm}\n"));
}

/// Everything at once: a 60-minute limit, a site, an app, a kid token.
fn strict() -> Rules {
    Rules {
        daily_limit_minutes: 60,
        blocked_sites: vec!["example.com".into()],
        blocked_apps: vec!["steam".into()],
        ..Default::default()
    }
}

fn person(uid: u32, rules: Rules) -> Person {
    Person {
        uid,
        name: format!("p{uid}"),
        rules,
        kid_token: Some(format!("tok{uid}")),
        ..Default::default()
    }
}

fn state(people: Vec<Person>) -> State {
    let answer = Answer {
        people,
        unlock_secret: Some(SECRET.into()),
        poll_secs: 15,
        ..Default::default()
    };
    State {
        answer: Some(answer),
        answer_day: "2026-11-22".into(),
        ..Default::default()
    }
}

fn use_up(st: &mut State, day: &str, uid: u32, minutes: u64) {
    st.usage
        .entry(day.into())
        .or_default()
        .entry(uid)
        .or_default()
        .ms = minutes * 60_000;
}

/// More time given at `at` while stopped: unlocked until `at` + 30 min.
fn half_hour(at: DateTime<FixedOffset>) -> CodeGrant {
    let until = Some((at + Duration::minutes(30)).to_rfc3339());
    CodeGrant {
        id: format!("g{at}"),
        uid: 1001,
        minutes: 30,
        at: at.to_rfc3339(),
        until,
    }
}

fn shadow(f: &Fake, user: &str) -> Vec<String> {
    let s = f.read("/etc/shadow").unwrap();
    let line = s
        .lines()
        .find(|l| l.starts_with(&format!("{user}:")))
        .unwrap();
    line.split(':').map(String::from).collect()
}

/// Everything outside our own folders: files, dirs, ACLs.
type Snapshot = (
    BTreeMap<String, String>,
    BTreeSet<String>,
    BTreeSet<(String, String)>,
);
fn snapshot(f: &Fake) -> Snapshot {
    let ours =
        |p: &str| p.starts_with("/var/lib/openscreentime") || p.starts_with("/run/openscreentime");
    let files = f
        .files
        .borrow()
        .iter()
        .filter(|(p, _)| !ours(p))
        .map(|(p, v)| (p.clone(), v.0.clone()))
        .collect();
    let dirs = f
        .dirs
        .borrow()
        .iter()
        .filter(|p| !ours(p))
        .cloned()
        .collect();
    (files, dirs, f.acls.borrow().clone())
}

#[test]
fn admins_system_accounts_and_root_are_never_managed() {
    let f = world();
    let mut st = state(vec![
        person(0, strict()),
        person(999, strict()),
        person(1000, strict()),
    ]);
    for uid in [0, 999, 1000] {
        use_up(&mut st, "2026-11-22", uid, 500);
    }
    running(&f, 50, 1000, "steam");
    let mut mem = Memory::default();
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert!(!f.ran("usermod") && !f.ran("chage") && !f.ran("setfacl") && !f.ran("kill"));
    assert!(!f.ran("loginctl lock-session"));
    assert!(st.locks.is_empty() && st.acls.is_empty());
    assert_eq!(
        st.usage["2026-11-22"][&1000].ms,
        500 * 60_000,
        "not counted"
    );
    assert!(f.read("/run/openscreentime/kid/1000").is_none());
    assert_eq!(f.read("/etc/hosts").unwrap(), HOSTS);
}

#[test]
fn recover_puts_every_file_account_and_acl_back() {
    let f = world();
    let start = snapshot(&f);
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 61);
    tick::prepare(&f, &mut st).unwrap();
    tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
    // Everything applied…
    let mia = shadow(&f, "mia");
    assert_eq!(
        (mia[1].as_str(), mia[7].as_str()),
        (&*format!("!{MIA_PW}"), "0")
    );
    assert!(f.ran("loginctl lock-session 2"));
    assert!(f
        .read("/etc/hosts")
        .unwrap()
        .contains("127.0.0.1 example.com www.example.com m.example.com"));
    assert!(f
        .acls
        .borrow()
        .contains(&("/usr/bin/steam".into(), "mia".into())));
    assert!(f
        .read("/etc/chromium/policies/managed/openscreentime.json")
        .is_some());
    assert!(f.read("/etc/firefox/policies/policies.json").is_some());
    assert!(f.read(crate::dconf::LOCK).is_some());
    assert_eq!(
        f.files.borrow()["/run/openscreentime/kid/1001"],
        ("tok1001".into(), 0o400, 1001)
    );
    assert_ne!(snapshot(&f), start);
    // …and all of it undone.
    assert!(recover::all(&f, &mut st).is_empty());
    assert_eq!(snapshot(&f), start);
    assert!(st.locks.is_empty() && st.acls.is_empty() && st.created.is_empty());
    assert!(f.read("/run/openscreentime/kid/1001").is_none());
}

#[test]
fn every_path_written_is_in_changes_on_your_computer() {
    let doc = include_str!("../../docs/CHANGES-ON-YOUR-COMPUTER.md");
    let mut listed = vec![];
    for row in doc.lines().filter(|l| l.starts_with("| ")) {
        let cell = row.split(" | ").next().unwrap();
        listed.extend(
            cell.split('`')
                .skip(1)
                .step_by(2)
                .filter(|t| t.starts_with('/'))
                .map(String::from),
        );
    }
    let matches = |written: &str| {
        listed.iter().any(|l| {
            l == written
                // the folders leading to a listed path, created if missing
                || l.starts_with(&format!("{written}/"))
                // `/run/openscreentime/kid/<uid>`: any name in that folder
                || l.split_once('<').is_some_and(|(head, _)| {
                    written.starts_with(head) && !written[head.len()..].contains('/')
                })
        })
    };
    for p in [
        crate::state::TOKEN,
        crate::state::CONFIG,
        crate::UNIT,
        "/usr/local/bin/ost",
    ] {
        assert!(matches(p), "{p} missing from the doc");
    }

    let f = world();
    crate::install(&f).unwrap();
    let mut st = State::load(&f).unwrap();
    st.answer = state(vec![person(1001, strict())]).answer;
    st.answer_day = "2026-11-22".into();
    running(&f, 70, 1001, "steam");
    f.files.borrow_mut().insert(
        format!("{}/req1", codes::DIR),
        (r#"{"code":"000000"}"#.into(), 0o600, 1001),
    );
    let mut mem = Memory::default();
    for minute in 0..70 {
        tick::tick(
            &f,
            &mut st,
            &mut mem,
            now() + Duration::minutes(minute),
            60_000,
        );
    }
    assert!(f.ran("kill -TERM 70") && f.ran("usermod -L mia"));
    st.answer = None; // the server stops managing mia: unlock, unblock
    tick::tick(&f, &mut st, &mut mem, now() + Duration::minutes(71), 10_000);
    recover::all(&f, &mut st);
    let written = f.written.borrow();
    assert!(written.len() > 10);
    for p in written.iter() {
        assert!(
            matches(p),
            "the agent wrote {p}, which CHANGES-ON-YOUR-COMPUTER.md doesn't list"
        );
    }
}

#[test]
fn hosts_block_is_idempotent_and_leaves_other_lines_alone() {
    let set = |d: &[&str]| {
        d.iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<String>>()
    };
    let around = "127.0.0.1 localhost\n# BEGIN openscreentime\nold junk\n# END openscreentime\n10.0.0.5 nas\n";
    let once = hosts::render(around, &set(&["b.com", "a.org"])).unwrap();
    assert_eq!(
        hosts::render(&once, &set(&["b.com", "a.org"])).unwrap(),
        once
    );
    assert!(once.starts_with("127.0.0.1 localhost\n# BEGIN openscreentime\n"));
    assert!(once.ends_with("# END openscreentime\n10.0.0.5 nas\n"));
    assert!(once.contains("::1 a.org www.a.org m.a.org\n") && !once.contains("old junk"));
    // Empty set: block gone, every other byte as before.
    assert_eq!(
        hosts::render(&once, &set(&[])).unwrap(),
        "127.0.0.1 localhost\n10.0.0.5 nas\n"
    );
    assert_eq!(hosts::render(HOSTS, &set(&[])).unwrap(), HOSTS);
    let appended = hosts::render(HOSTS, &set(&["a.org"])).unwrap();
    assert_eq!(hosts::render(&appended, &set(&[])).unwrap(), HOSTS);
    // Junk never reaches the file, whether it comes through Rules or not.
    let junk = [
        "evil.com\n1.2.3.4 bank.com",
        "a b.com",
        "x.com;rm",
        "#.com",
        ".com",
    ];
    let out = hosts::render(HOSTS, &set(&junk)).unwrap();
    assert_eq!(out, HOSTS);
    let rules = Rules {
        blocked_sites: junk.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    assert!(rules.blocked_domains().is_empty());
    // Broken markers: hands off.
    assert!(hosts::render("# BEGIN openscreentime\n1.1.1.1 x\n", &set(&["a.org"])).is_none());
    assert!(hosts::render("# END openscreentime\n", &set(&[])).is_none());
}

#[test]
fn an_admins_firefox_policies_are_never_overwritten() {
    let f = world();
    let theirs = "{\"policies\": {\"Homepage\": {\"URL\": \"https://school.example\"}}}\n";
    f.file("/etc/firefox/policies/policies.json", theirs);
    let mut st = state(vec![person(1001, strict())]);
    tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
    assert!(f
        .read("/etc/opt/chrome/policies/managed/openscreentime.json")
        .is_some());
    assert_eq!(
        f.read("/etc/firefox/policies/policies.json").unwrap(),
        theirs
    );
    recover::all(&f, &mut st);
    assert_eq!(
        f.read("/etc/firefox/policies/policies.json").unwrap(),
        theirs
    );
    assert!(f
        .read("/etc/opt/chrome/policies/managed/openscreentime.json")
        .is_none());
}

#[test]
fn a_password_an_admin_locked_stays_locked_after_our_unlock() {
    let f = world();
    let s = f
        .read("/etc/shadow")
        .unwrap()
        .replace(MIA_PW, &format!("!{MIA_PW}"));
    f.file("/etc/shadow", &s.replace(":7:::\n", ":7::20500:\n"));
    let before = f.read("/etc/shadow").unwrap();
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 61);
    let mut mem = Memory::default();
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert_eq!(shadow(&f, "mia")[7], "0");
    // A parent grants more time: our lock comes off, theirs stays.
    st.grants.push(half_hour(now()));
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert!(!f.ran("usermod -U"));
    assert_eq!(f.read("/etc/shadow").unwrap(), before);
    assert_eq!(shadow(&f, "mia")[1], format!("!{MIA_PW}"));
    // An account we never locked is never "unlocked".
    let other = Fake::default();
    other.file("/etc/passwd", &f.read("/etc/passwd").unwrap());
    other.file("/etc/shadow", &before);
    no_sudo(&other, "mia");
    let mut st = state(vec![person(1001, Rules::default())]);
    tick::tick(&other, &mut st, &mut Memory::default(), now(), 10_000);
    assert!(!other.ran("usermod") && !other.ran("chage"));
}

#[test]
fn totp_codes_grant_once_and_five_wrong_ones_shut_the_door() {
    let key = codes::base32(SECRET).unwrap();
    assert_eq!(codes::totp(&key, 59 / 30), "287082"); // RFC 6238 vector, 6 digits
    let t = now().timestamp() as u64;
    let mut gate = Gate::default();
    let good = codes::totp(&key, t / 30);
    assert!(gate.check(Some(SECRET), &good, t).is_ok());
    assert!(gate.check(Some(SECRET), &good, t + 5).is_err(), "replay");
    assert!(gate.check(None, &good, t).is_err(), "no secret, no unlock");
    let next = codes::totp(&key, t / 30 + 1);
    for _ in 0..2 {
        // with the replay and the missing secret, that makes 4 wrong
        assert!(gate.check(Some(SECRET), "000000", t).is_err());
    }
    assert!(
        gate.check(Some(SECRET), &next, t).is_ok(),
        "4 wrong is still fine"
    );
    for _ in 0..5 {
        assert!(gate.check(Some(SECRET), "000000", t).is_err());
    }
    let later = codes::totp(&key, (t + 60) / 30);
    assert!(
        gate.check(Some(SECRET), &later, t + 60).is_err(),
        "ignored after 5 wrong"
    );
    let much_later = codes::totp(&key, (t + 901) / 30);
    assert!(gate.check(Some(SECRET), &much_later, t + 901).is_ok());

    // End to end through the request folder: the owner decides who asked.
    let f = world();
    let mut st = state(vec![person(1001, strict())]);
    let mut mem = Memory::default();
    let drop_in = |name: &str, json: &str, owner: u32| {
        f.files.borrow_mut().insert(
            format!("{}/{name}", codes::DIR),
            (json.into(), 0o600, owner),
        );
    };
    let good = codes::totp(&key, t / 30);
    drop_in("a", &format!(r#"{{"code":"{good}","minutes":20}}"#), 1001);
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    drop_in("b", &format!(r#"{{"code":"{good}"}}"#), 1001);
    drop_in("c", r#"{"for":"mia"}"#, 1001); // a kid can't skip the code
    drop_in("d", r#"{"for":"mia","minutes":15}"#, 0); // root can
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    let minutes: Vec<u32> = st.grants.iter().map(|g| g.minutes).collect();
    assert_eq!(minutes, vec![20, 15]);
    assert!(f.list(codes::DIR).is_empty(), "requests are consumed");
}

#[test]
fn only_sessions_in_use_count_capped_at_a_minute() {
    let f = world();
    let mut st = state(vec![person(1001, Rules::default())]);
    let mut mem = Memory::default();
    let used = |st: &State| st.usage("2026-11-22", 1001).ms;
    tick::tick(&f, &mut st, &mut mem, now(), 300_000);
    assert_eq!(used(&st), 60_000, "capped");
    running(&f, 80, 1001, "steam");
    running(&f, 81, 1000, "steam");
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert_eq!(st.usage("2026-11-22", 1001).apps["steam"], 10_000);
    for (active, locked, idle, kind) in [
        ("no", "no", "no", "wayland"),
        ("yes", "yes", "no", "wayland"),
        ("yes", "no", "yes", "x11"),
        ("no", "no", "no", "tty"),
        ("yes", "no", "yes", "tty"),
    ] {
        session(&f, "2", active, locked, idle, kind);
        tick::tick(&f, &mut st, &mut mem, now(), 10_000);
        assert_eq!(
            used(&st),
            70_000,
            "{active} {locked} {idle} {kind} must not count"
        );
    }
    session(&f, "2", "yes", "no", "no", "x11");
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert_eq!(used(&st), 80_000);
    // A text console (Ctrl+Alt+F3) or SSH is screen time too, while in use.
    session(&f, "2", "yes", "no", "no", "tty");
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert_eq!(used(&st), 90_000, "an active tty counts");
}

#[test]
fn a_stop_ends_the_kids_text_logins_and_only_locks_the_desktop() {
    let f = world();
    // mia: the desktop (2) and a console login on tty3 (6); philip on tty7.
    let sessions = "     2 1001 mia seat0 tty2\n     6 1001 mia seat0 tty3\n     \
                    7 1000 philip seat0 tty7\n";
    f.reply("loginctl list-sessions --no-legend", sessions);
    session(&f, "2", "no", "no", "no", "wayland");
    session(&f, "6", "yes", "no", "no", "tty");
    session(&f, "7", "yes", "no", "no", "tty");
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 61);
    tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
    assert!(f.ran("usermod -L mia"), "the account first");
    assert!(f.ran("loginctl lock-session 2"));
    assert!(f.ran("loginctl terminate-session 6"));
    assert!(
        !f.ran("loginctl terminate-session 2"),
        "the desktop is never ended"
    );
    assert!(
        !f.ran("loginctl terminate-session 7"),
        "an admin's login is never touched"
    );
}

#[test]
fn days_without_a_sync_change_nothing() {
    let f = world();
    let mut p = person(1001, strict());
    // Yesterday's "today" numbers must not leak into a new day.
    p.granted_secs_today = 3 * 3600;
    p.used_secs_elsewhere_today = 3600;
    let mut st = state(vec![p]);
    st.answer_day = "2026-11-20".into();
    let mut mem = Memory::default();
    for day in 0..3 {
        let morning = now() + Duration::days(day) - Duration::hours(5);
        let date = morning.format("%Y-%m-%d").to_string();
        tick::tick(&f, &mut st, &mut mem, morning, 10_000);
        assert!(st.locks.is_empty(), "day {day}: a fresh budget");
        assert!(
            f.read("/etc/hosts").unwrap().contains("example.com"),
            "blocks stay"
        );
        assert!(f
            .acls
            .borrow()
            .contains(&("/usr/bin/steam".into(), "mia".into())));
        use_up(&mut st, &date, 1001, 60);
        tick::tick(
            &f,
            &mut st,
            &mut mem,
            morning + Duration::minutes(1),
            10_000,
        );
        assert!(
            st.locks.contains_key(&1001),
            "day {day}: the limit holds offline"
        );
    }
    assert_eq!(st.usage.len(), 3, "every day waits for upload");
    let req = st.request(vec![], 60);
    assert_eq!(req.usage.len(), 3);
    // The server finally answers: older days are done. A local override
    // stays until it has passed or the server's override covers it.
    let grant = |at: &str| half_hour(state::parse(at).unwrap());
    let (past, live) = (
        grant("2026-11-24T08:00:00+01:00"),
        grant("2026-11-24T09:50:00+01:00"),
    );
    st.grants = vec![past, live.clone()];
    let at_ten = state::parse("2026-11-24T10:00:00+01:00").unwrap();
    st.absorb(st.answer.clone().unwrap(), &at_ten);
    assert_eq!(st.usage.keys().collect::<Vec<_>>(), vec!["2026-11-24"]);
    assert_eq!(st.grants, vec![live]);
    let mut answer = st.answer.clone().unwrap();
    answer.people[0].override_until = Some("2026-11-24T10:20:00+01:00".into());
    st.absorb(answer, &at_ten);
    assert!(st.grants.is_empty(), "the server's override covers it now");
}

#[test]
fn the_protocol_json_matches_the_spec() {
    let st = state(vec![]);
    let v = serde_json::to_value(st.request(vec![], 60)).unwrap();
    let keys: BTreeSet<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    let want = [
        "agent_version",
        "utc_offset_min",
        "logins",
        "usage",
        "locked",
        "asks",
        "code_grants",
    ];
    assert_eq!(keys, want.into_iter().collect());
    let answer: Answer = serde_json::from_str(
        r#"{"people":[{"uid":1001,"person_id":"p","name":"Mia","rules":{"daily_limit_minutes":60},
            "paused":false,"override_until":null,"granted_secs_today":1800,
            "used_secs_elsewhere_today":600,"kid_token":"k"}],
            "asks":[{"id":"u","status":"approved","minutes":30}],"unlock_secret":"AB","poll_secs":15}"#,
    )
    .unwrap();
    assert_eq!(answer.people[0].rules.daily_limit_minutes, 60);
    assert_eq!(answer.people[0].granted_secs_today, 1800);
}

#[test]
fn nopasswdlogin_is_left_while_locked_and_rejoined_only_if_we_removed_it() {
    let f = world();
    let group = "sudo:x:27:philip\nnopasswdlogin:x:117:mia\nmia:x:1001:\n";
    f.file("/etc/group", group);
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 61);
    let mut mem = Memory::default();
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert!(st.locks[&1001].was_nopasswd);
    assert!(f
        .read("/etc/group")
        .unwrap()
        .contains("nopasswdlogin:x:117:\n"));
    st.grants.push(half_hour(now()));
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert!(st.locks.is_empty());
    assert_eq!(f.read("/etc/group").unwrap(), group);
    // Never in the group: never added, through a lock, an unlock and a recover.
    let f = world();
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 61);
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    assert!(!st.locks[&1001].was_nopasswd);
    recover::all(&f, &mut st);
    assert!(!f.ran("gpasswd"));
    assert_eq!(
        f.read("/etc/group").unwrap(),
        "sudo:x:27:philip\nmia:x:1001:\n"
    );
}

#[test]
fn a_parents_answer_reaches_the_kid_once() {
    let f = world();
    let mut st = state(vec![
        person(1001, Rules::default()),
        person(1000, Rules::default()),
    ]);
    let ask = |id: &str, uid, status: &str| AskStatus {
        id: id.into(),
        uid,
        status: status.into(),
        minutes: 30,
    };
    st.answer.as_mut().unwrap().asks = vec![
        ask("a", 1001, "approved"),
        ask("b", 1001, "denied"),
        ask("c", 1001, "pending"),
        ask("d", 1000, "approved"), // an admin: not managed, not told
    ];
    let mut mem = Memory::default();
    for _ in 0..3 {
        tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    }
    let told = |what: &str| f.log.borrow().iter().filter(|l| l.contains(what)).count();
    let yes = "-u mia -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1001/bus gdbus call \
               --session --dest org.freedesktop.Notifications --object-path \
               /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify \
               'OpenScreenTime' 0 '/usr/local/share/icons/hicolor/scalable/apps/openscreentime.svg' \
               'Your parent said yes: +30 min' '' [] {\"urgency\": <byte 1>, \"desktop-entry\": <'openscreentime'>} 10000";
    assert_eq!(told(yes), 1);
    // Text reaches gdbus as one GVariant string literal, quotes escaped.
    let mia = crate::account::Login {
        uid: 1001,
        name: "mia".into(),
        full_name: String::new(),
        admin: false,
    };
    crate::notify::send(&f, &mia, "it's \\ ok", "", true);
    assert_eq!(told(r#"'it\'s \\ ok' '' [] {"urgency": <byte 2>,"#), 1);
    assert_eq!(told("Your parent said no"), 1);
    assert_eq!(told("-u philip"), 0);
    assert_eq!(st.seen_asks.len(), 2);
}

#[test]
fn a_login_with_its_own_sudoers_line_or_an_unclear_answer_is_never_managed() {
    for answer in [
        "User mia may run the following commands on carl:\n    (ALL) ALL\n",
        "ERR sudo: unable to open /etc/sudoers: Permission denied",
        "", // nothing at all: also not a "no"
    ] {
        let f = world();
        f.reply("env LC_ALL=C sudo -l -U mia", answer);
        let mut st = state(vec![person(1001, strict())]);
        use_up(&mut st, "2026-11-22", 1001, 500);
        tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
        assert!(st.locks.is_empty() && st.acls.is_empty(), "{answer:?}");
        assert!(!f.ran("usermod") && !f.ran("chage") && !f.ran("loginctl lock-session"));
    }
    // A real "not allowed" (even with sudo's non-zero exit) is a plain kid.
    let f = world();
    let no = "ERR sudo -l -U mia:  User mia is not allowed to run sudo on carl.";
    f.reply("env LC_ALL=C sudo -l -U mia", no);
    let mut st = state(vec![person(1001, strict())]);
    use_up(&mut st, "2026-11-22", 1001, 500);
    tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
    assert!(st.locks.contains_key(&1001));
}

#[test]
fn a_code_unlocks_outside_allowed_hours_for_its_minutes_then_relocks() {
    let f = world();
    let window = ost_rules::Window {
        days: (0..7).collect(),
        start: "08:00".into(),
        end: "12:00".into(),
    };
    let rules = Rules {
        allowed_hours: vec![window],
        ..Default::default()
    };
    let mut st = state(vec![person(1001, rules)]);
    let mut mem = Memory::default();
    tick::tick(&f, &mut st, &mut mem, now(), 10_000); // 15:00: outside hours
    assert!(st.locks.contains_key(&1001));
    let key = codes::base32(SECRET).unwrap();
    let code = codes::totp(&key, now().timestamp() as u64 / 30);
    let req = format!(r#"{{"code":"{code}","minutes":30,"for":"mia"}}"#);
    f.files
        .borrow_mut()
        .insert(format!("{}/r", codes::DIR), (req, 0o600, 1000));
    for minute in [0, 1, 10, 29] {
        tick::tick(
            &f,
            &mut st,
            &mut mem,
            now() + Duration::minutes(minute),
            10_000,
        );
        assert!(st.locks.is_empty(), "minute {minute}: still unlocked");
    }
    tick::tick(&f, &mut st, &mut mem, now() + Duration::minutes(31), 10_000);
    assert!(st.locks.contains_key(&1001), "the override is over");
    assert_eq!(
        st.request(vec![], 60).code_grants.len(),
        1,
        "reported to the server"
    );
}

#[test]
fn recover_leaves_no_acl_on_a_bare_file_and_keeps_an_admins_own() {
    let steam = ("/usr/bin/steam".to_string(), "<mask>".to_string());
    for had_bob in [false, true] {
        let f = world();
        if had_bob {
            f.acls
                .borrow_mut()
                .insert(("/usr/bin/steam".into(), "bob".into()));
            f.acls.borrow_mut().insert(steam.clone());
        }
        let before = f.acls.borrow().clone();
        let mut st = state(vec![person(1001, strict())]);
        tick::tick(&f, &mut st, &mut Memory::default(), now(), 10_000);
        assert!(f
            .acls
            .borrow()
            .contains(&("/usr/bin/steam".into(), "mia".into())));
        assert!(f.acls.borrow().contains(&steam), "setfacl -m adds a mask");
        recover::all(&f, &mut st);
        assert_eq!(*f.acls.borrow(), before, "had bob: {had_bob}");
        assert_eq!(
            f.ran("setfacl -b"),
            !had_bob,
            "never -b a file with its own ACL"
        );
        assert!(st.acl_bare.is_empty());
    }
}

#[test]
fn more_time_moves_the_next_stop_later() {
    let f = world();
    let key = codes::base32(SECRET).unwrap();
    let grant_with_code = |st: &mut State, mem: &mut Memory| {
        let code = codes::totp(&key, now().timestamp() as u64 / 30);
        let req = format!(r#"{{"code":"{code}","minutes":30,"for":"mia"}}"#);
        f.files
            .borrow_mut()
            .insert(format!("{}/r", codes::DIR), (req, 0o600, 1000));
        tick::tick(&f, st, mem, now(), 10_000);
        st.grants.last().unwrap().until.clone()
    };
    let rules = Rules {
        daily_limit_minutes: 60,
        ..Default::default()
    };
    // Stopped (limit used up): unlocked from now for 30 minutes.
    let mut st = state(vec![person(1001, rules.clone())]);
    use_up(&mut st, "2026-11-22", 1001, 60);
    let until = grant_with_code(&mut st, &mut Memory::default());
    assert_eq!(until, Some((now() + Duration::minutes(30)).to_rfc3339()));
    // 20 minutes left: the stop moves from now+20 to now+50.
    let mut st = state(vec![person(1001, rules.clone())]);
    use_up(&mut st, "2026-11-22", 1001, 40);
    let until = grant_with_code(&mut st, &mut Memory::default());
    assert_eq!(until, Some((now() + Duration::minutes(50)).to_rfc3339()));
    // Nothing ahead to move: no override, but still reported.
    let mut st = state(vec![person(1001, Rules::default())]);
    assert_eq!(grant_with_code(&mut st, &mut Memory::default()), None);
    assert_eq!(st.request(vec![], 60).code_grants.len(), 1);
}

/// What `ost history` (run as mia) prints for her Firefox profile.
fn history(f: &Fake, lines: &str, changed: i64) {
    let file = "/home/mia/.mozilla/firefox/abc.default/places.sqlite";
    f.file(file, "");
    f.mtimes.borrow_mut().insert(file.into(), changed);
    let cmd = format!(
        "timeout -k 2 10 setpriv --reuid 1001 --regid 1001 --init-groups --reset-env \
         --no-new-privs {} history firefox {file}",
        crate::exe()
    );
    f.reply(&cmd, lines);
}

#[test]
fn time_goes_to_the_hour_the_open_apps_and_the_site_in_the_browser() {
    let f = world();
    f.file(
        "/usr/share/applications/firefox-esr.desktop",
        "[Desktop Entry]\nType=Application\nName=Firefox ESR\n\
         Exec=/usr/lib/firefox-esr/firefox-esr %u\n\n[Desktop Action new]\nName=New\nExec=x\n",
    );
    f.file(
        "/usr/share/applications/hidden.desktop",
        "[Desktop Entry]\nType=Application\nName=Hidden\nExec=hidden\nNoDisplay=true\n",
    );
    for (pid, comm) in [
        (80, "firefox-esr"),
        (81, "hidden"),
        (82, "bash"),
        (83, "steam"),
    ] {
        running(&f, pid, 1001, comm);
    }
    running(&f, 84, 1000, "firefox-esr"); // the admin's browser is nobody's business
    let t = now().timestamp();
    let visits = format!(
        "{} en.wikipedia.org\n{} www.YouTube.com\njunk\n{} later.example\n",
        t - 90,
        t - 20,
        t + 500
    );
    history(&f, &visits, t);
    let mut st = state(vec![person(1001, Rules::default())]);
    let mut mem = Memory::default();
    tick::tick(&f, &mut st, &mut mem, now(), 10_000);
    let u = st.usage("2026-11-22", 1001);
    let names: Vec<&str> = u.apps.keys().map(String::as_str).collect();
    assert_eq!(names, ["Firefox ESR", "steam"]);
    assert_eq!(
        u.sites,
        BTreeMap::from([("youtube.com".to_string(), 10_000)])
    );
    assert_eq!(u.hours[15], 10_000);
    assert_eq!(u.hours.iter().sum::<u64>(), u.ms);

    // No new page for half an hour: the site stops counting; the app doesn't.
    let later = now() + Duration::seconds(sites::HOLD_SECS + 60);
    tick::tick(&f, &mut st, &mut mem, later, 10_000);
    let u = st.usage("2026-11-22", 1001);
    assert_eq!(u.sites["youtube.com"], 10_000);
    assert_eq!(u.apps["Firefox ESR"], 20_000);
    // A new visit is picked up once the file has changed.
    history(
        &f,
        &format!("{} de.wikipedia.org\n", later.timestamp()),
        later.timestamp(),
    );
    tick::tick(&f, &mut st, &mut mem, later + Duration::seconds(40), 10_000);
    assert_eq!(
        st.usage("2026-11-22", 1001).sites["de.wikipedia.org"],
        10_000
    );

    // The browser closed: nothing more for the site.
    f.files.borrow_mut().remove("/proc/80/comm");
    tick::tick(&f, &mut st, &mut mem, later + Duration::seconds(50), 10_000);
    assert_eq!(
        st.usage("2026-11-22", 1001).sites["de.wikipedia.org"],
        10_000
    );

    // All of it reaches the server, in seconds.
    let v = serde_json::to_value(st.request(vec![], 60)).unwrap();
    assert_eq!(v["usage"][0]["sites"]["youtube.com"], 10);
    assert_eq!(v["usage"][0]["apps"]["Firefox ESR"], 30);
    assert_eq!(v["usage"][0]["hours"][15], 40);
}

#[test]
fn a_site_is_a_plain_host_name_and_nothing_else() {
    for (url, want) in [
        ("https://www.youtube.com/watch?v=abc", Some("youtube.com")),
        (
            "http://De.Wikipedia.org:8080/wiki/X#y",
            Some("de.wikipedia.org"),
        ),
        ("https://user:pw@example.com/", Some("example.com")),
        ("https://192.168.1.1/admin", None),
        ("https://localhost/", None),
        ("about:preferences", None),
        ("file:///home/mia/diary.txt", None),
        ("https://a.com\n9 b.com/", None),
    ] {
        assert_eq!(sites::site(url).as_deref(), want, "{url}");
    }
    let mut names = apps::Names::default();
    names.refresh(&world(), 0);
    assert_eq!(names.get("chrome"), Some("Google Chrome"));
    assert_eq!(names.get("java"), None);
}

#[test]
fn the_block_page_names_the_site_and_echoes_nothing_else() {
    let req = "GET /x HTTP/1.1\r\nHost: www.TikTok.com:80\r\n\r\n";
    assert_eq!(blockpage::host(req), "tiktok.com");
    assert!(blockpage::page("tiktok.com").contains("<h1>tiktok.com is blocked</h1>"));
    for bad in [
        "Host: <script>alert(1)</script>.com",
        "Host: a b.com",
        "GET /",
    ] {
        let page = blockpage::page(&blockpage::host(bad));
        assert!(page.contains("<h1>This site is blocked</h1>"), "{bad}");
        assert!(!page.contains("alert"));
    }
    // The real thing, on a free port: one request, one small page, closed.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || blockpage::serve(l));
    let mut conn = std::net::TcpStream::connect(addr).unwrap();
    std::io::Write::write_all(&mut conn, req.as_bytes()).unwrap();
    let mut got = String::new();
    std::io::Read::read_to_string(&mut conn, &mut got).unwrap();
    assert!(got.starts_with("HTTP/1.1 403 ") && got.contains("Cache-Control: no-store"));
    assert!(got.ends_with("</html>\n") && got.contains("tiktok.com is blocked"));
    // Only this computer can reach it.
    assert!(blockpage::ADDRS
        .iter()
        .all(|a| a.starts_with("127.0.0.1:") || a.starts_with("[::1]:")));
    // …and it only starts once a site is blocked.
    let f = world();
    let mut mem = Memory::default();
    tick::tick(
        &f,
        &mut state(vec![person(1001, Rules::default())]),
        &mut mem,
        now(),
        10_000,
    );
    assert!(!mem.sites_blocked);
    tick::tick(
        &f,
        &mut state(vec![person(1001, strict())]),
        &mut mem,
        now(),
        10_000,
    );
    assert!(mem.sites_blocked);
    assert!(f
        .read("/etc/hosts")
        .unwrap()
        .contains("127.0.0.1 example.com www.example.com"));
}
