//! Site blocking, the plain way: a block in `/etc/hosts` between
//! `# BEGIN openscreentime` and `# END openscreentime` that sends each
//! blocked domain (plus `www.` and `m.`; hosts has no wildcards) to this
//! computer itself (`127.0.0.1` and `::1`), where blockpage.rs says why.
//! Machine-wide: it applies to every login.
//! It never changes a line outside the markers, never writes a name that
//! isn't a plain domain, and leaves the file alone if the markers are broken.

use crate::system::System;
use std::collections::BTreeSet;

pub const PATH: &str = "/etc/hosts";
const BEGIN: &str = "# BEGIN openscreentime";
const END: &str = "# END openscreentime";

fn block(domains: &BTreeSet<String>) -> String {
    let names: Vec<String> = domains
        .iter()
        .map(|d| d.to_lowercase())
        // The rules crate filters already; this is the last line of defence
        // against a name that would inject a line into /etc/hosts.
        .filter(|d| ost_rules::is_domain(d))
        .collect();
    if names.is_empty() {
        return String::new();
    }
    let mut out = format!("{BEGIN}\n# Added by OpenScreenTime. `sudo ost recover` takes it out.\n");
    for d in names {
        for ip in ["127.0.0.1", "::1"] {
            out.push_str(&format!("{ip} {d} www.{d} m.{d}\n"));
        }
    }
    out + END + "\n"
}

/// `current` with our block replaced by one for `domains` — in the same
/// place, or appended — or taken out when there are none. `None` when the
/// markers are unbalanced: we won't guess which lines are ours.
pub fn render(current: &str, domains: &BTreeSet<String>) -> Option<String> {
    let new_block = block(domains);
    let (mut out, mut inside, mut placed) = (String::new(), false, false);
    for line in current.split_inclusive('\n') {
        match line.trim_end() {
            BEGIN if inside || placed => return None,
            BEGIN => {
                inside = true;
                placed = true;
                out.push_str(&new_block);
            }
            END if !inside => return None,
            END => inside = false,
            _ if inside => {}
            _ => out.push_str(line),
        }
    }
    if inside {
        return None;
    }
    if !placed && !new_block.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&new_block);
    }
    Some(out)
}

/// Bring `/etc/hosts` in line with `domains`; writes only on a change.
pub fn apply(sys: &dyn System, domains: &BTreeSet<String>) {
    // Unreadable but present (not UTF-8?): never replace what we can't read.
    let Some(current) = sys
        .read(PATH)
        .or_else(|| sys.resolve(PATH).is_none().then(String::new))
    else {
        return eprintln!("{PATH}: can't read it; not touching it");
    };
    match render(&current, domains) {
        Some(new) if new != current => {
            if let Err(e) = sys.write(PATH, &new, 0o644, 0) {
                eprintln!("{e}");
            }
        }
        Some(_) => {}
        None => eprintln!("{PATH}: openscreentime markers are broken; not touching it"),
    }
}
