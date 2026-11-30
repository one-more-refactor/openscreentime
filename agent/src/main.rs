//! `ost` — the OpenScreenTime agent. This file is the command line:
//! run, install, pair, status, grant, code, app, recover, uninstall.
//! Wraps `systemctl` for the service and nothing else; every other effect
//! lives in the module named after its mechanism, and docs/TOUR.md walks
//! through one tick. (`ost history` is the loop's own helper: it runs as a
//! kid to read that kid's browser history, see sites.rs.)
//! It never edits PAM, sudoers, resolv.conf or a firewall,
//! never self-updates, and never does anything root-only for a non-root user.

mod account;
mod acl;
mod apps;
mod blockpage;
mod browsers;
mod codes;
mod dconf;
mod hosts;
mod kid;
mod launcher;
mod notify;
mod procs;
mod recover;
mod sessions;
mod sites;
mod state;
mod sync;
mod system;
#[cfg(test)]
mod tests;
mod tick;

use state::{Config, State};
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};
use system::System;

pub const UNIT: &str = "/etc/systemd/system/openscreentime.service";
const SERVICE: &str = "openscreentime";

const HELP: &str = "ost — OpenScreenTime on this computer

  sudo ost install                 set up and start the service
  sudo ost pair --server URL       connect this computer to your family's server
  ost status                       what's happening (more with sudo)
  sudo ost grant USER MINUTES      give someone MINUTES more, no code needed
  ost code 123456 [MINUTES] [--for USER]
                                   MINUTES more with a parent's code (default 30)
  ost app                          open your page (kids) or the console
  sudo ost recover                 undo every change and stop the service
  sudo ost uninstall               recover, then remove ost completely
  sudo ost run                     the service itself (systemd runs this)

  --dry-run                        say what would change, change nothing";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let dry = take_flag(&mut args, "--dry-run");
    let sys: &dyn System = if dry { &system::DryRun } else { &system::Real };
    let root = dry || my_uid() == 0;
    let cmd = if args.is_empty() {
        "help".to_string()
    } else {
        args.remove(0)
    };
    let needs_root = ["run", "install", "pair", "grant", "recover", "uninstall"];
    let result = if needs_root.contains(&cmd.as_str()) && !root {
        Err(format!("`ost {cmd}` changes the system: run it with sudo"))
    } else {
        match cmd.as_str() {
            "run" => run(sys, dry),
            "history" => match &args[..] {
                [kind, file] => sites::print(kind, file, my_uid()),
                _ => Err("usage: ost history firefox|chromium FILE".into()),
            },
            "install" => install(sys),
            "pair" => match take_opt(&mut args, "--server") {
                Some(server) => pair(sys, &server),
                None => Err("usage: sudo ost pair --server https://HOST".into()),
            },
            "status" => status(sys, root),
            "grant" => grant(sys, &args),
            "code" => code(sys, &mut args),
            "app" => app(sys),
            "recover" => recover_cmd(sys).map(|_| ()),
            "uninstall" => uninstall(sys),
            _ => {
                println!("{HELP}");
                Ok(())
            }
        }
    };
    if let Err(e) = result {
        eprintln!("ost: {e}");
        std::process::exit(1);
    }
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != flag);
    args.len() != before
}

fn take_opt(args: &mut Vec<String>, opt: &str) -> Option<String> {
    let i = args.iter().position(|a| a == opt)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn my_uid() -> u32 {
    // /proc/self belongs to the process's effective uid; no libc needed.
    std::fs::metadata("/proc/self").map_or(u32::MAX, |m| m.uid())
}

/// The service: tick every 10 s, sync every `poll_secs` when paired.
fn run(sys: &dyn System, dry: bool) -> Result<(), String> {
    let mut st = State::load(sys)?;
    tick::prepare(sys, &mut st)?;
    let (cfg, token) = (state::config(sys), state::token(sys));
    if cfg.is_none() || token.is_none() {
        eprintln!("not paired yet (sudo ost pair --server URL); nobody is managed");
    }
    let (mut mem, mut sudo) = (tick::Memory::default(), account::SudoCache::default());
    let (mut last, mut next_sync) = (Instant::now(), Instant::now());
    let mut block_page = dry; // a dry run opens no socket
    loop {
        let elapsed = last.elapsed().as_millis() as u64;
        last = Instant::now();
        let now = chrono::Local::now().fixed_offset();
        tick::tick(sys, &mut st, &mut mem, now, elapsed);
        if mem.sites_blocked && !block_page {
            blockpage::start();
            block_page = true;
        }
        if let (Some(cfg), Some(token), true) = (&cfg, &token, Instant::now() >= next_sync) {
            let wait = match sync_once(sys, &mut st, cfg, token, now, &mut sudo) {
                Ok(poll) => poll.clamp(5, 3600),
                Err(e) => {
                    eprintln!("sync: {e} (keeping the last answer)");
                    60
                }
            };
            next_sync = Instant::now() + Duration::from_secs(wait);
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

fn sync_once(
    sys: &dyn System,
    st: &mut State,
    cfg: &Config,
    token: &str,
    now: chrono::DateTime<chrono::FixedOffset>,
    sudo: &mut account::SudoCache,
) -> Result<u64, String> {
    let logins = account::logins(sys, sudo);
    let req = st.request(logins, now.offset().local_minus_utc() / 60);
    let answer = sync::sync(&cfg.server, token, &req)?;
    let poll = answer.poll_secs;
    st.absorb(answer, &now);
    st.save(sys)?;
    Ok(poll)
}

pub(crate) fn exe() -> String {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize);
    exe.map_or("/usr/local/bin/ost".into(), |p| {
        p.to_string_lossy().into_owned()
    })
}

fn unit() -> String {
    // Nothing that fights `systemctl stop`: no watchdog, no start limits.
    format!(
        "[Unit]\nDescription=OpenScreenTime agent\n\
         After=network-online.target systemd-logind.service\nWants=network-online.target\n\n\
         [Service]\nExecStart={} run\nRestart=on-failure\nRestartSec=10\n\n\
         [Install]\nWantedBy=multi-user.target\n",
        exe()
    )
}

pub fn install(sys: &dyn System) -> Result<(), String> {
    let _ = sys.run("systemctl", &["stop", SERVICE]); // one writer for state.json
    let mut st = State::load(sys)?;
    tick::prepare(sys, &mut st)?;
    sys.write(UNIT, &unit(), 0o644, 0)?;
    sys.run("systemctl", &["daemon-reload"])?;
    sys.run("systemctl", &["enable", "--now", SERVICE])?;
    println!("Installed and running. Next: sudo ost pair --server https://YOUR-SERVER");
    println!("Every change it can make is listed in docs/CHANGES-ON-YOUR-COMPUTER.md.");
    Ok(())
}

fn pair(sys: &dyn System, server: &str) -> Result<(), String> {
    let server = server.trim_end_matches('/');
    let logins = account::logins(sys, &mut Default::default()); // always fresh
    let host = sys.read("/etc/hostname").unwrap_or_default();
    let start = sync::pair_start(server, host.trim(), &logins)?;
    println!("Logins on this computer:");
    for l in &logins {
        let note = if l.admin {
            "  (admin: can't be managed)"
        } else {
            ""
        };
        println!("  {} ({}){note}", l.name, l.uid);
    }
    if let Ok(code) = qrcode::QrCode::new(start.url.as_bytes()) {
        println!(
            "\n{}",
            code.render::<qrcode::render::unicode::Dense1x2>().build()
        );
    }
    println!(
        "\nOpen this on a parent's phone or here, and sign in:\n  {}\n",
        start.url
    );
    if let Ok(user) = std::env::var("SUDO_USER") {
        // In the admin's own desktop session, detached, so we don't wait on
        // the browser.
        let machine = format!("{user}@");
        // gio (libglib2.0-bin, like gdbus) is on every GNOME; xdg-open isn't.
        let args = [
            "--user", "-M", &machine, "--quiet", "gio", "open", &start.url,
        ];
        let _ = sys.run("systemd-run", &args);
    }
    println!("Waiting for the parent (the code works for 15 minutes)…");
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    let paired = loop {
        if Instant::now() > deadline {
            return Err("the pairing code expired; run `sudo ost pair` again".into());
        }
        match sync::pair_poll(server, &start.code, &start.secret) {
            Ok(Some(p)) => break p,
            Ok(None) => {}
            Err(e) => eprintln!("(still waiting: {e})"),
        }
        std::thread::sleep(Duration::from_secs(3));
    };
    if sys.resolve(state::DIR).is_none() {
        sys.mkdir(state::DIR, 0o755)?;
    }
    let cfg = Config {
        server: server.into(),
        device_id: paired.device_id,
    };
    sys.write(state::TOKEN, &paired.token, 0o600, 0)?;
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    sys.write(state::CONFIG, &json, 0o644, 0)?;
    let _ = sys.run("systemctl", &["restart", SERVICE]);
    println!("Paired. The rules apply from the next sync (seconds).");
    Ok(())
}

fn status(sys: &dyn System, root: bool) -> Result<(), String> {
    let server = state::config(sys).map_or("not paired".into(), |c| c.server);
    let running = sys
        .query("systemctl", &["is-active", "--quiet", SERVICE])
        .is_ok();
    println!("Server:  {server}");
    println!(
        "Service: {}",
        if running { "running" } else { "not running" }
    );
    if !root {
        println!("(sudo ost status shows who is managed)");
        return Ok(());
    }
    let st = State::load(sys)?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    println!("Last answer from the server: {}", st.answer_day);
    let people = tick::managed(&st, &account::logins(sys, &mut Default::default()));
    for (login, p) in &people {
        let used = st.usage(&today, login.uid).ms / 60_000;
        let locked = if st.locks.contains_key(&login.uid) {
            ", locked"
        } else {
            ""
        };
        let paused = if p.paused { ", paused" } else { "" };
        println!(
            "  {} ({}): {used} min here today{locked}{paused}",
            p.name, login.name
        );
    }
    if people.is_empty() {
        println!("  nobody is managed on this computer");
    }
    Ok(())
}

fn grant(sys: &dyn System, args: &[String]) -> Result<(), String> {
    let [user, minutes] = args else {
        return Err("usage: sudo ost grant USER MINUTES".into());
    };
    let minutes = minutes.parse().map_err(|_| "MINUTES is a number")?;
    let req = codes::Request {
        code: None,
        minutes: Some(minutes),
        for_user: Some(user.clone()),
    };
    wait_for(sys, &codes::submit(sys, &req, 0)?)
}

fn code(sys: &dyn System, args: &mut Vec<String>) -> Result<(), String> {
    let for_user = take_opt(args, "--for");
    let usage = "usage: ost code 123456 [MINUTES] [--for USER]";
    let code = args.first().filter(|c| c.len() == 6).ok_or(usage)?.clone();
    let minutes = match args.get(1) {
        Some(m) => Some(m.parse().map_err(|_| usage)?),
        None => None,
    };
    let req = codes::Request {
        code: Some(code),
        minutes,
        for_user,
    };
    wait_for(sys, &codes::submit(sys, &req, my_uid())?)
}

/// The loop deletes a request when it has read it (within ~10 s).
fn wait_for(sys: &dyn System, path: &str) -> Result<(), String> {
    for _ in 0..25 {
        std::thread::sleep(Duration::from_secs(1));
        if sys.resolve(path).is_none() {
            println!("Checked. A notification says whether it worked.");
            return Ok(());
        }
    }
    let _ = sys.remove(path);
    Err("the OpenScreenTime service didn't pick it up; is it running?".into())
}

fn app(sys: &dyn System) -> Result<(), String> {
    let cfg = state::config(sys).ok_or("this computer isn't paired yet")?;
    // The token stays in the fragment, so it never reaches a server log.
    let url = match sys.read(&format!("{}/{}", kid::DIR, my_uid())) {
        Some(token) => format!("{}/kid#t={}", cfg.server, token.trim()),
        None => format!("{}/", cfg.server),
    };
    // The user's own action in their own session: start the browser and go.
    // gio (libglib2.0-bin, like gdbus) is on every GNOME; xdg-open isn't
    // (xdg-utils), but other desktops may only have that.
    for (cmd, args) in [("gio", vec!["open", &url]), ("xdg-open", vec![&url])] {
        if std::process::Command::new(cmd).args(&args).spawn().is_ok() {
            return Ok(());
        }
    }
    Err(format!("couldn't start a browser; open {url} yourself"))
}

fn recover_cmd(sys: &dyn System) -> Result<State, String> {
    let _ = sys.run("systemctl", &["stop", SERVICE]);
    let mut st = State::load(sys).map_err(|e| {
        format!(
            "{e}\nThe record is unreadable; see docs/CHANGES-ON-YOUR-COMPUTER.md to undo by hand."
        )
    })?;
    let failed = recover::all(sys, &mut st);
    let _ = sys.run("systemctl", &["disable", SERVICE]);
    if !failed.is_empty() {
        return Err(format!(
            "couldn't undo: {}. Run it again.",
            failed.join("; ")
        ));
    }
    println!("Everything is back as it was. The service is stopped and disabled.");
    println!("To resume: sudo systemctl enable --now {SERVICE}");
    Ok(st)
}

fn uninstall(sys: &dyn System) -> Result<(), String> {
    recover_cmd(sys)?;
    let _ = sys.remove(UNIT);
    let _ = sys.run("systemctl", &["daemon-reload"]);
    for dir in [state::DIR, codes::DIR, kid::DIR, "/run/openscreentime"] {
        for name in sys.list(dir) {
            let _ = sys.remove(&format!("{dir}/{name}"));
        }
        let _ = sys.remove(dir);
    }
    let _ = sys.remove(&exe());
    println!("OpenScreenTime is gone from this computer.");
    Ok(())
}
