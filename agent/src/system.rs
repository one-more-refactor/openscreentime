//! The one door to the computer. Every effect the agent has — running a
//! command, reading, writing or removing a file, listing a directory — goes
//! through [`System`], so the tests can swap in a fake that records
//! everything and `--dry-run` can swap in one that only logs.
//! Wraps `std::fs` and `std::process::Command`. It never runs a shell
//! (`sh -c`), so no argument is ever parsed twice, and it never writes a file
//! in place: always a temp file next to it, then `rename`.

use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::process::Command;

pub trait System {
    /// Run a command that changes something. `Ok(stdout)` on exit 0.
    fn run(&self, cmd: &str, args: &[&str]) -> Result<String, String>;
    /// Run a command that only looks (`loginctl list-sessions`, `getfacl`).
    /// `--dry-run` really runs these.
    fn query(&self, cmd: &str, args: &[&str]) -> Result<String, String>;
    fn read(&self, path: &str) -> Option<String>;
    /// Write `data` as `path` with this mode and owner: temp file + rename,
    /// so nobody ever sees half a file and a crash never leaves one.
    fn write(&self, path: &str, data: &str, mode: u32, owner: u32) -> Result<(), String>;
    /// Remove a file or an empty directory.
    fn remove(&self, path: &str) -> Result<(), String>;
    fn mkdir(&self, path: &str, mode: u32) -> Result<(), String>;
    /// Entry names in a directory, sorted; empty if it can't be read.
    fn list(&self, dir: &str) -> Vec<String>;
    /// Owner uid of a regular file. `None` for symlinks, directories and
    /// missing files — so a planted symlink is never mistaken for a request.
    fn owner(&self, path: &str) -> Option<u32>;
    /// The path with symlinks resolved, or `None` if it doesn't exist.
    fn resolve(&self, path: &str) -> Option<String>;
    /// When a file last changed (unix seconds), or `None` if it isn't there.
    fn mtime(&self, path: &str) -> Option<i64>;
}

/// Create the missing directories above `path` (mode 0755) and note each one
/// in `created`, so `ost recover` can take them away again.
pub fn make_parents(sys: &dyn System, path: &str, created: &mut Vec<String>) {
    let mut dir = String::new();
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        dir.push('/');
        dir.push_str(part);
        if sys.resolve(&dir).is_none() && sys.mkdir(&dir, 0o755).is_ok() {
            created.push(dir.clone());
        }
    }
}

fn exec(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        // stdout too: some tools (`sudo -l`) give their answer with a failure.
        let (err, out) = (
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout),
        );
        Err(format!(
            "{cmd} {}: {} {}",
            args.join(" "),
            err.trim(),
            out.trim()
        ))
    }
}

/// The real computer.
pub struct Real;

impl System for Real {
    fn run(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
        exec(cmd, args)
    }
    fn query(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
        exec(cmd, args)
    }
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }
    fn write(&self, path: &str, data: &str, mode: u32, owner: u32) -> Result<(), String> {
        let tmp = format!("{path}.ost-tmp");
        let go = || -> std::io::Result<()> {
            let _ = std::fs::remove_file(&tmp);
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&tmp)?;
            f.write_all(data.as_bytes())?;
            // The umask may have taken bits away; set exactly what we mean.
            f.set_permissions(std::fs::Permissions::from_mode(mode))?;
            std::os::unix::fs::chown(&tmp, Some(owner), None)?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        };
        go().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("write {path}: {e}")
        })
    }
    fn remove(&self, path: &str) -> Result<(), String> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let r = if meta.is_dir() {
            std::fs::remove_dir(path)
        } else {
            std::fs::remove_file(path)
        };
        r.map_err(|e| format!("remove {path}: {e}"))
    }
    fn mkdir(&self, path: &str, mode: u32) -> Result<(), String> {
        std::fs::create_dir(path)
            .and_then(|_| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)))
            .map_err(|e| format!("mkdir {path}: {e}"))
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }
    fn owner(&self, path: &str) -> Option<u32> {
        let m = std::fs::symlink_metadata(path).ok()?;
        m.is_file().then(|| m.uid())
    }
    fn resolve(&self, path: &str) -> Option<String> {
        Some(
            std::fs::canonicalize(path)
                .ok()?
                .to_string_lossy()
                .into_owned(),
        )
    }
    fn mtime(&self, path: &str) -> Option<i64> {
        Some(std::fs::metadata(path).ok()?.mtime())
    }
}

/// `--dry-run`: looks at the real computer, changes nothing, says what it
/// would have done.
pub struct DryRun;

impl System for DryRun {
    fn run(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
        eprintln!("dry-run: would run {cmd} {}", args.join(" "));
        Ok(String::new())
    }
    fn query(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
        exec(cmd, args)
    }
    fn read(&self, path: &str) -> Option<String> {
        Real.read(path)
    }
    fn write(&self, path: &str, data: &str, mode: u32, owner: u32) -> Result<(), String> {
        eprintln!(
            "dry-run: would write {path} ({} bytes, mode {mode:o}, owner {owner})",
            data.len()
        );
        Ok(())
    }
    fn remove(&self, path: &str) -> Result<(), String> {
        eprintln!("dry-run: would remove {path}");
        Ok(())
    }
    fn mkdir(&self, path: &str, mode: u32) -> Result<(), String> {
        eprintln!("dry-run: would mkdir {path} (mode {mode:o})");
        Ok(())
    }
    fn list(&self, dir: &str) -> Vec<String> {
        Real.list(dir)
    }
    fn owner(&self, path: &str) -> Option<u32> {
        Real.owner(path)
    }
    fn resolve(&self, path: &str) -> Option<String> {
        Real.resolve(path)
    }
    fn mtime(&self, path: &str) -> Option<i64> {
        Real.mtime(path)
    }
}

#[cfg(test)]
pub mod fake {
    //! An in-memory computer for the tests. It plays `usermod`, `chage` and
    //! `setfacl` against its own `/etc/shadow` and ACL list, answers
    //! `loginctl` from canned replies, and records every path it is asked to
    //! change in `written`.
    use super::System;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    pub struct Fake {
        pub files: RefCell<BTreeMap<String, (String, u32, u32)>>,
        pub dirs: RefCell<BTreeSet<String>>,
        pub links: BTreeMap<String, String>,
        /// (path, user) pairs with a `u:user:---` entry.
        pub acls: RefCell<BTreeSet<(String, String)>>,
        pub log: RefCell<Vec<String>>,
        pub written: RefCell<BTreeSet<String>>,
        /// Full command line → stdout.
        pub replies: RefCell<BTreeMap<String, String>>,
        /// Path → when it last changed.
        pub mtimes: RefCell<BTreeMap<String, i64>>,
    }

    impl Fake {
        pub fn file(&self, path: &str, data: &str) {
            self.files
                .borrow_mut()
                .insert(path.into(), (data.into(), 0o644, 0));
        }
        pub fn reply(&self, cmd: &str, out: &str) {
            self.replies.borrow_mut().insert(cmd.into(), out.into());
        }
        pub fn ran(&self, prefix: &str) -> bool {
            self.log.borrow().iter().any(|l| l.starts_with(prefix))
        }
        fn edit(&self, path: &str, key: &str, edit: impl Fn(&mut Vec<String>)) {
            let mut files = self.files.borrow_mut();
            let entry = files.get_mut(path).expect("fake has the file");
            let lines: Vec<String> = entry
                .0
                .lines()
                .map(|l| {
                    let mut f: Vec<String> = l.split(':').map(String::from).collect();
                    if f[0] == key {
                        edit(&mut f);
                    }
                    f.join(":")
                })
                .collect();
            entry.0 = lines.join("\n") + "\n";
            self.written.borrow_mut().insert(path.into());
        }
    }

    impl System for Fake {
        fn run(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
            let line = format!("{cmd} {}", args.join(" "));
            self.log.borrow_mut().push(line.clone());
            match (cmd, args) {
                // Like the real tool: an already-locked password gets no second `!`.
                ("usermod", ["-L", u]) => self.edit("/etc/shadow", u, |f| {
                    if !f[1].starts_with('!') {
                        f[1] = format!("!{}", f[1])
                    }
                }),
                ("usermod", ["-U", u]) => self.edit("/etc/shadow", u, |f| {
                    f[1] = f[1].strip_prefix('!').unwrap_or(&f[1]).to_string()
                }),
                ("usermod", ["-p", p, u]) => self.edit("/etc/shadow", u, |f| f[1] = p.to_string()),
                ("chage", ["-E", e, u]) => self.edit("/etc/shadow", u, |f| {
                    f[7] = if *e == "-1" {
                        String::new()
                    } else {
                        e.to_string()
                    }
                }),
                ("gpasswd", [op, u, g]) => self.edit("/etc/group", g, |f| {
                    let others = f[3].split(',').filter(|m| !m.is_empty() && m != u);
                    let mut members: Vec<String> = others.map(String::from).collect();
                    if *op == "-a" {
                        members.push(u.to_string());
                    }
                    f[3] = members.join(",");
                }),
                ("setfacl", ["-m", spec, path]) => {
                    // Like the kernel: a named entry brings a mask with it,
                    // and only `-b` takes the mask away again.
                    let user = spec.split(':').nth(1).unwrap_or("").to_string();
                    self.acls.borrow_mut().insert((path.to_string(), user));
                    self.acls
                        .borrow_mut()
                        .insert((path.to_string(), "<mask>".into()));
                }
                ("setfacl", ["-b", path]) => self.acls.borrow_mut().retain(|(p, _)| p != path),
                ("setfacl", ["-x", spec, path]) => {
                    let user = spec.split(':').nth(1).unwrap_or("").to_string();
                    self.acls.borrow_mut().remove(&(path.to_string(), user));
                }
                _ => {}
            }
            let reply = self
                .replies
                .borrow()
                .get(&line)
                .cloned()
                .unwrap_or_default();
            // A canned reply starting with "ERR " plays a failing command.
            match reply.strip_prefix("ERR ") {
                Some(e) => Err(e.to_string()),
                None => Ok(reply),
            }
        }
        fn query(&self, cmd: &str, args: &[&str]) -> Result<String, String> {
            if cmd == "getfacl" {
                let path = args.last().unwrap_or(&"");
                let acls = self.acls.borrow();
                let entries = acls
                    .iter()
                    .filter(|(p, _)| p == path)
                    .map(|(_, u)| match &**u {
                        "<mask>" => "mask::r-x\n".to_string(),
                        u => format!("user:{u}:---\n"),
                    });
                let named: String = entries.collect();
                return Ok(format!("user::rwx\ngroup::r-x\n{named}other::r-x\n"));
            }
            self.run(cmd, args)
        }
        fn read(&self, path: &str) -> Option<String> {
            self.files.borrow().get(path).map(|f| f.0.clone())
        }
        fn write(&self, path: &str, data: &str, mode: u32, owner: u32) -> Result<(), String> {
            self.written.borrow_mut().insert(path.into());
            self.files
                .borrow_mut()
                .insert(path.into(), (data.into(), mode, owner));
            Ok(())
        }
        fn remove(&self, path: &str) -> Result<(), String> {
            self.written.borrow_mut().insert(path.into());
            if self.files.borrow_mut().remove(path).is_some() {
                return Ok(());
            }
            if self.list(path).is_empty() && self.dirs.borrow_mut().remove(path) {
                return Ok(());
            }
            Err(format!("can't remove {path}"))
        }
        fn mkdir(&self, path: &str, _mode: u32) -> Result<(), String> {
            self.written.borrow_mut().insert(path.into());
            self.dirs.borrow_mut().insert(path.into());
            Ok(())
        }
        fn list(&self, dir: &str) -> Vec<String> {
            let prefix = format!("{dir}/");
            let files = self.files.borrow();
            let dirs = self.dirs.borrow();
            let names = files.keys().chain(dirs.iter()).filter_map(|p| {
                let rest = p.strip_prefix(&prefix)?;
                Some(rest.split('/').next()?.to_string())
            });
            let set: BTreeSet<String> = names.collect();
            set.into_iter().collect()
        }
        fn owner(&self, path: &str) -> Option<u32> {
            self.files.borrow().get(path).map(|f| f.2)
        }
        fn resolve(&self, path: &str) -> Option<String> {
            let p = self.links.get(path).map(String::as_str).unwrap_or(path);
            let exists = self.files.borrow().contains_key(p)
                || self.dirs.borrow().contains(p)
                || !self.list(p).is_empty();
            exists.then(|| p.to_string())
        }
        fn mtime(&self, path: &str) -> Option<i64> {
            self.mtimes.borrow().get(path).copied()
        }
    }
}
