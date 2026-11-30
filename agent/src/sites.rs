//! Which site a kid is on, from their browsers' own history.
//! Wraps the history files of Firefox (`places.sqlite`) and the Chromium
//! family (`History`) in the kid's home. Root never opens them: the agent
//! runs `ost history` **as the kid** (`setpriv`, under `timeout`), which reads a short-lived
//! copy (a running browser keeps the original locked) and prints the sites
//! of the last half hour. So a planted file can show the agent nothing the
//! kid couldn't read anyway.
//! It keeps site names only — never a full address, a page title or a
//! search — and it can't see private windows or history that was cleared
//! before the next look (it looks every 30 s while a browser is open).

use crate::system::System;
use std::collections::BTreeMap;

/// A site holds the time until the next page load, for this long at most
/// (a film is one page load; a forgotten tab is too).
pub const HOLD_SECS: i64 = 30 * 60;
/// How often the history is read while a browser is running.
const LOOK_EVERY_SECS: i64 = 30;
/// A history file bigger than this isn't copied.
const MAX_BYTES: u64 = 512 << 20;

/// Program names (`comm`) of the browsers whose history we can read.
pub const BROWSERS: [&str; 10] = [
    "firefox",
    "firefox-esr",
    "firefox-bin",
    "chromium",
    "chrome",
    "brave",
    "msedge",
    "vivaldi-bin",
    "librewolf",
    "epiphany",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Firefox,
    Chromium,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Firefox => "firefox",
            Kind::Chromium => "chromium",
        }
    }
    /// (address, unix seconds) of every visit after `?1`, oldest first.
    /// Firefox counts microseconds from 1970, Chromium from 1601.
    fn sql(self) -> &'static str {
        match self {
            Kind::Firefox => {
                "SELECT p.url, v.visit_date / 1000000 AS t FROM moz_historyvisits v \
                 JOIN moz_places p ON p.id = v.place_id WHERE t > ?1 ORDER BY t LIMIT 5000"
            }
            Kind::Chromium => {
                "SELECT u.url, v.visit_time / 1000000 - 11644473600 AS t FROM visits v \
                 JOIN urls u ON u.id = v.url WHERE t > ?1 ORDER BY t LIMIT 5000"
            }
        }
    }
}

/// Folders (under the home) that hold browser profiles: native, snap, Flatpak.
const FIREFOX_ROOTS: [&str; 4] = [
    ".mozilla/firefox",
    "snap/firefox/common/.mozilla/firefox",
    ".var/app/org.mozilla.firefox/.mozilla/firefox",
    ".librewolf",
];
const CHROMIUM_ROOTS: [&str; 9] = [
    ".config/chromium",
    ".config/google-chrome",
    ".config/BraveSoftware/Brave-Browser",
    ".config/microsoft-edge",
    ".config/vivaldi",
    "snap/chromium/common/chromium",
    ".var/app/org.chromium.Chromium/config/chromium",
    ".var/app/com.google.Chrome/config/google-chrome",
    ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
];

/// Every history file in a home: each profile of each browser.
fn files(sys: &dyn System, home: &str) -> Vec<(Kind, String)> {
    let mut out = vec![];
    let roots = FIREFOX_ROOTS.map(|r| (Kind::Firefox, r, "places.sqlite"));
    let roots = roots
        .into_iter()
        .chain(CHROMIUM_ROOTS.map(|r| (Kind::Chromium, r, "History")));
    for (kind, root, file) in roots {
        let root = format!("{home}/{root}");
        for profile in sys.list(&root) {
            let path = format!("{root}/{profile}/{file}");
            if sys.mtime(&path).is_some() {
                out.push((kind, path));
            }
        }
    }
    out
}

/// The site of an address: the host of an http(s) URL, lower case, without
/// `www.`. `None` for anything else (`about:`, `file:`, an IP address).
pub fn site(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let named = host.bytes().any(|b| b.is_ascii_alphabetic());
    (named && ost_rules::is_domain(host)).then(|| host.to_string())
}

/// What the loop remembers per kid (memory only).
#[derive(Default)]
pub struct Tracker(BTreeMap<u32, Seen>);

#[derive(Default)]
struct Seen {
    looked: i64,
    /// History file → its mtime when we last read it.
    read_at: BTreeMap<String, i64>,
    /// The newest visit: (site, when).
    last: Option<(String, i64)>,
}

/// A login's (gid, home) from `/etc/passwd`.
fn passwd(sys: &dyn System, uid: u32) -> Option<(String, String)> {
    let passwd = sys.read("/etc/passwd")?;
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 6 && f[2] == uid.to_string()).then(|| (f[3].to_string(), f[5].to_string()))
    })
}

/// The site this kid is on right now, if their history says so. Call it
/// only while a browser of theirs is running and their session counts.
pub fn current(sys: &dyn System, t: &mut Tracker, uid: u32, exe: &str, now: i64) -> Option<String> {
    let seen = t.0.entry(uid).or_default();
    if now - seen.looked >= LOOK_EVERY_SECS {
        seen.looked = now;
        let (gid, home) = passwd(sys, uid)?;
        for (kind, path) in files(sys, &home) {
            // The newest change is in the file or in its write-ahead log.
            let wal = sys.mtime(&format!("{path}-wal"));
            let changed = sys.mtime(&path).max(wal).unwrap_or(0);
            if seen.read_at.get(&path) == Some(&changed) {
                continue;
            }
            seen.read_at.insert(path.clone(), changed);
            let (uid, word) = (uid.to_string(), kind.word());
            // `timeout`: the helper runs as the kid, who could stall it.
            let args = [
                "-k",
                "2",
                "5",
                "setpriv",
                "--reuid",
                &uid,
                "--regid",
                &gid,
                "--init-groups",
                "--reset-env",
                "--no-new-privs",
                exe,
                "history",
                word,
                &path,
            ];
            let out = sys.query("timeout", &args).unwrap_or_default();
            for (when, site) in out.lines().filter_map(parse) {
                // The clock is ours, not the file's: nothing from the future.
                let newer = seen.last.as_ref().is_none_or(|l| when >= l.1);
                if newer && when <= now {
                    seen.last = Some((site, when));
                }
            }
        }
    }
    let (site, when) = seen.last.as_ref()?;
    (now - when <= HOLD_SECS).then(|| site.clone())
}

/// One line of `ost history`: "<unix seconds> <site>".
fn parse(line: &str) -> Option<(i64, String)> {
    let (when, name) = line.split_once(' ')?;
    Some((when.parse().ok()?, site(&format!("https://{name}"))?))
}

/// `ost history firefox|chromium FILE` — run as the person the file belongs
/// to. Prints "<unix seconds> <site>" for each visit of the last half hour.
pub fn print(kind: &str, path: &str, uid: u32) -> Result<(), String> {
    let kind = match kind {
        "firefox" => Kind::Firefox,
        "chromium" => Kind::Chromium,
        _ => return Err("usage: ost history firefox|chromium FILE".into()),
    };
    if uid == 0 {
        return Err("`ost history` reads your own browser history; root has no use for it".into());
    }
    // Before anything is created or opened: a pipe here would wait forever.
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(format!("{path}: not a history file"));
    }
    let run = format!("/run/user/{uid}");
    let base = if std::fs::metadata(&run).is_ok() {
        &run
    } else {
        "/tmp"
    };
    let dir = format!("{base}/ost-history-{}", std::process::id());
    let out = read_copy(kind, path, &dir).map_err(|e| format!("{path}: {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    for (url, when) in out? {
        if let Some(site) = site(&url) {
            println!("{when} {site}");
        }
    }
    Ok(())
}

type Rows = Vec<(String, i64)>;

fn read_copy(kind: Kind, path: &str, dir: &str) -> Result<Rows, Box<dyn std::error::Error>> {
    use std::os::unix::fs::DirBuilderExt;
    // Fails if the folder is already there: never write into a planted one.
    std::fs::DirBuilder::new().mode(0o700).create(dir)?;
    let copy = format!("{dir}/db");
    copy_file(path, &copy)?;
    let _ = copy_file(&format!("{path}-wal"), &format!("{copy}-wal"));
    let db = rusqlite::Connection::open(&copy)?;
    db.pragma_update(None, "trusted_schema", false)?;
    let after = chrono::Utc::now().timestamp() - HOLD_SECS;
    let mut q = db.prepare(kind.sql())?;
    let rows = q.query_map([after], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.filter_map(Result::ok).collect())
}

/// Copy a regular file, up to [`MAX_BYTES`].
fn copy_file(from: &str, to: &str) -> std::io::Result<()> {
    use std::io::Read;
    let src = std::fs::File::open(from)?;
    let meta = src.metadata()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(std::io::Error::other("not a history file"));
    }
    std::io::copy(&mut src.take(MAX_BYTES), &mut std::fs::File::create(to)?)?;
    Ok(())
}
