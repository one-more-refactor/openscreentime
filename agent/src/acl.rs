//! App blocking: a file ACL that denies one person one program.
//! Wraps `setfacl -m u:USER:--- PATH` / `setfacl -x u:USER PATH` and
//! `getfacl` (read). The program file stays usable for everyone else.
//! Every ACL is recorded in the state file *before* it is set and removed
//! exactly — on a file that had no ACL before, `setfacl -b` then drops the
//! leftover mask too. It never touches an ACL entry it didn't add, never
//! `-b`s a file that had an ACL of its own, and never denies a shared
//! runtime (a catalog name that resolves to `electron`, `java`, …).

use crate::state::State;
use crate::system::System;
use ost_rules::catalog::App;
use std::collections::BTreeSet;

const BIN_DIRS: [&str; 5] = ["/usr/bin", "/usr/local/bin", "/usr/games", "/bin", "/opt"];
/// If a catalog program is only a symlink to one of these, denying it would
/// break unrelated apps. Skip it.
const SHARED: [&str; 8] = [
    "electron", "java", "python3", "python", "node", "bash", "sh", "flatpak",
];

/// The files that start `app`: its programs in the usual places (and
/// `/opt/*/` and `/opt/*/bin/`), symlinks resolved, plus its Flatpak dirs.
pub fn targets(sys: &dyn System, app: &App) -> Vec<String> {
    let mut dirs: Vec<String> = BIN_DIRS.iter().map(|d| d.to_string()).collect();
    for d in sys.list("/opt") {
        dirs.push(format!("/opt/{d}"));
        dirs.push(format!("/opt/{d}/bin"));
    }
    let mut out = vec![];
    for name in &app.processes {
        for dir in &dirs {
            if let Some(real) = sys.resolve(&format!("{dir}/{name}")) {
                let base = real.rsplit('/').next().unwrap_or("");
                if !SHARED.contains(&base) {
                    out.push(real);
                }
            }
        }
    }
    for id in &app.flatpaks {
        out.extend(sys.resolve(&format!("/var/lib/flatpak/app/{id}")));
    }
    out.sort();
    out.dedup();
    out
}

/// The ACL lines beyond plain owner/group/other; `None` if unreadable.
fn extended(sys: &dyn System, path: &str) -> Option<Vec<String>> {
    let out = sys.query("getfacl", &["-c", "-p", path]).ok()?;
    let base = |l: &&str| {
        ["user::", "group::", "other::"]
            .iter()
            .any(|b| l.starts_with(b))
    };
    let lines = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !base(l));
    Some(lines.map(String::from).collect())
}

/// Make the ACLs we hold equal `wanted` ((user, path) pairs).
pub fn reconcile(sys: &dyn System, st: &mut State, wanted: &BTreeSet<(String, String)>) {
    let stale: Vec<_> = st.acls.difference(wanted).cloned().collect();
    for (user, path) in stale {
        let removed = sys.run("setfacl", &["-x", &format!("u:{user}"), &path]);
        // A file that is gone (app uninstalled) took its ACL with it.
        if removed.is_ok() || sys.resolve(&path).is_none() {
            st.acls.remove(&(user, path.clone()));
            bare_again(sys, st, &path);
        } else if let Err(e) = removed {
            eprintln!("{e}");
        }
    }
    for (user, path) in wanted.difference(&st.acls.clone()) {
        let Some(ext) = extended(sys, path) else {
            continue;
        };
        if ext.iter().any(|l| l.starts_with(&format!("user:{user}:"))) {
            continue; // an admin's entry: not ours to change
        }
        let first = !st.acls.iter().any(|(_, p)| p == path);
        st.acls.insert((user.clone(), path.clone()));
        if first && ext.is_empty() {
            st.acl_bare.insert(path.clone());
        }
        let deny = format!("u:{user}:---");
        // Never set what we couldn't write down.
        if let Err(e) = st
            .save(sys)
            .and_then(|_| sys.run("setfacl", &["-m", &deny, path]))
        {
            eprintln!("{e}");
            st.acls.remove(&(user.clone(), path.clone()));
            bare_again(sys, st, path);
        }
    }
}

/// Once our last entry on a file that had no ACL before is gone, drop the
/// mask `setfacl -m` left behind — unless someone has added an entry since.
fn bare_again(sys: &dyn System, st: &mut State, path: &str) {
    if !st.acl_bare.contains(path) || st.acls.iter().any(|(_, p)| p == path) {
        return;
    }
    let named = extended(sys, path).is_some_and(|e| e.iter().any(|l| !l.starts_with("mask::")));
    if !named {
        let _ = sys.run("setfacl", &["-b", path]);
    }
    st.acl_bare.remove(path);
}
