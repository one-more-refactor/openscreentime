//! Which programs are running, and for whom.
//! Wraps `/proc/<pid>/status` (real uid) and `/proc/<pid>/comm` (the name the
//! kernel keeps, cut to 15 bytes), and `kill -TERM` for a blocked app.
//! It never sends anything but SIGTERM, and only for pids the caller has
//! matched to a blocked catalog app of a managed person.

use crate::system::System;

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    pub uid: u32,
    pub comm: String,
}

pub fn scan(sys: &dyn System) -> Vec<Proc> {
    sys.list("/proc")
        .into_iter()
        .filter_map(|name| {
            let pid = name.parse().ok()?;
            let status = sys.read(&format!("/proc/{pid}/status"))?;
            let uid = status
                .lines()
                .find_map(|l| l.strip_prefix("Uid:"))?
                .split_whitespace()
                .next()?
                .parse()
                .ok()?;
            let comm = sys
                .read(&format!("/proc/{pid}/comm"))?
                .trim_end()
                .to_string();
            Some(Proc { pid, uid, comm })
        })
        .collect()
}

/// Ask a program to quit (it can save and exit cleanly). Never SIGKILL.
pub fn terminate(sys: &dyn System, pid: u32) {
    if let Err(e) = sys.run("kill", &["-TERM", &pid.to_string()]) {
        eprintln!("kill {pid}: {e}");
    }
}
