//! What a running program is called, for the usage a parent sees.
//! Catalog apps (Steam, Discord…) are matched by the rules crate; this file
//! names everything else the way the app grid does. Wraps the desktop
//! entries in `/usr/share/applications` and friends (read only): a program
//! counts as an app if an entry that is shown in the grid starts it.
//! It never reads a window title, a command line or a file name — only the
//! program's name (`comm`) — and it skips shells and interpreters.

use crate::system::System;
use std::collections::BTreeMap;

const DIRS: [&str; 4] = [
    "/usr/share/applications",
    "/usr/local/share/applications",
    "/var/lib/flatpak/exports/share/applications",
    "/var/lib/snapd/desktop/applications",
];

/// Programs whose running name isn't the one their launcher starts.
const ALIASES: [(&str, &str); 6] = [
    ("chrome", "Google Chrome"),
    ("brave", "Brave"),
    ("msedge", "Microsoft Edge"),
    ("vivaldi-bin", "Vivaldi"),
    ("soffice.bin", "LibreOffice"),
    ("java", ""), // too generic to name
];

/// Never an app: launchers of other things, and what sits in the background
/// of every GNOME session.
const SKIP: [&str; 14] = [
    "sh",
    "bash",
    "env",
    "python3",
    "python",
    "perl",
    "flatpak",
    "snap",
    "gapplication",
    "gnome-software",
    "update-manager",
    "update-notifier",
    "ost",
    "xdg-open",
];

/// `comm` (the first 15 bytes of the program's name) → the app's name.
#[derive(Default)]
pub struct Names {
    read_at: i64,
    map: BTreeMap<String, String>,
}

impl Names {
    /// Re-read the desktop entries every ten minutes (apps get installed).
    pub fn refresh(&mut self, sys: &dyn System, now: i64) {
        if now - self.read_at < 600 && !self.map.is_empty() {
            return;
        }
        self.read_at = now;
        self.map.clear();
        for dir in DIRS {
            for file in sys.list(dir).iter().filter(|f| f.ends_with(".desktop")) {
                let entry = sys.read(&format!("{dir}/{file}")).unwrap_or_default();
                if let Some((program, name)) = parse(&entry) {
                    self.map.entry(cut(&program)).or_insert(name);
                }
            }
        }
        for (comm, name) in ALIASES {
            self.map.insert(comm.into(), name.into());
        }
    }

    pub fn get(&self, comm: &str) -> Option<&str> {
        let name = self.map.get(comm)?;
        (!name.is_empty()).then_some(name.as_str())
    }
}

fn cut(program: &str) -> String {
    String::from_utf8_lossy(&program.as_bytes()[..program.len().min(15)]).into_owned()
}

/// (program, name) of a desktop entry that is shown in the app grid.
fn parse(entry: &str) -> Option<(String, String)> {
    // Only the main group; "[Desktop Action …]" groups follow it.
    let main = entry.split("\n[").next()?;
    let get = |key: &str| {
        main.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
    };
    if get("NoDisplay") == Some("true") || get("Type") != Some("Application") {
        return None;
    }
    let name = get("Name")?.trim();
    let mut words = get("Exec")?
        .split_whitespace()
        .filter(|w| !w.contains('=') || w.starts_with("--command="));
    let first = words.next()?;
    let program = match first.rsplit('/').next()? {
        // Flatpak: `flatpak run --command=steam com.valvesoftware.Steam`.
        "flatpak" => words.find_map(|w| w.strip_prefix("--command="))?,
        program => program,
    };
    let ok = !name.is_empty() && name.len() <= 48 && !SKIP.contains(&program);
    ok.then(|| (program.to_string(), name.to_string()))
}
