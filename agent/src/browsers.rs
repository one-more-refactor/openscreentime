//! Keeps browsers reading `/etc/hosts`. Chrome, Chromium, Brave and Firefox
//! can resolve names over HTTPS (DoH) and skip `/etc/hosts`; their managed
//! policy files turn that off. Present only while some site is blocked.
//! Wraps the browsers' system policy files. It never overwrites a Firefox
//! `policies.json` it didn't write — that file may hold an admin's own
//! policies — and only removes files whose content is exactly ours.

use crate::system::{make_parents, System};

/// Chromium-family files are named after us, so they are ours by name.
pub const CHROMIUM_LIKE: [&str; 3] = [
    "/etc/chromium/policies/managed/openscreentime.json",
    "/etc/opt/chrome/policies/managed/openscreentime.json",
    "/etc/brave/policies/managed/openscreentime.json",
];
pub const FIREFOX: &str = "/etc/firefox/policies/policies.json";

const CHROMIUM_POLICY: &str = "{\"DnsOverHttpsMode\": \"off\"}\n";
const FIREFOX_POLICY: &str =
    "{\"policies\": {\"DNSOverHTTPS\": {\"Enabled\": false, \"Locked\": true}}}\n";

/// `on`: the policy files exist; off: ours are gone. Directories we had to
/// create are noted in `created` for `ost recover`.
pub fn apply(sys: &dyn System, on: bool, created: &mut Vec<String>) {
    for path in CHROMIUM_LIKE {
        ensure(sys, path, CHROMIUM_POLICY, on, created);
    }
    let ours_or_absent = match sys.read(FIREFOX) {
        Some(c) => c == FIREFOX_POLICY,
        None => sys.resolve(FIREFOX).is_none(), // present but unreadable: not ours
    };
    if ours_or_absent {
        ensure(sys, FIREFOX, FIREFOX_POLICY, on, created);
    }
}

fn ensure(sys: &dyn System, path: &str, content: &str, on: bool, created: &mut Vec<String>) {
    let current = sys.read(path);
    let result = if on && current.as_deref() != Some(content) {
        make_parents(sys, path, created);
        sys.write(path, content, 0o644, 0)
    } else if !on && current.as_deref() == Some(content) {
        sys.remove(path)
    } else {
        Ok(())
    };
    if let Err(e) = result {
        eprintln!("{e}");
    }
}
