//! Offline unlock codes. `ost code 123456` (anyone) and `sudo ost grant`
//! drop a small request file into `/run/openscreentime/codes/` (sticky and
//! world-writable, like /tmp). The loop reads it, deletes it, and checks the
//! code: TOTP (RFC 6238, 30 s steps, 6 digits, ±1 step), each step used once,
//! 5 wrong in a row → codes ignored for 15 minutes (in memory only).
//! The file's *owner* says who asked — never its content. It never follows a
//! symlink there and never writes into that directory itself.

use crate::system::System;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use std::collections::BTreeSet;

pub const DIR: &str = "/run/openscreentime/codes";

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Request {
    /// `None` only from root (`sudo ost grant`), which needs no code.
    pub code: Option<String>,
    pub minutes: Option<u32>,
    #[serde(rename = "for")]
    pub for_user: Option<String>,
}

pub struct Incoming {
    pub from_uid: u32,
    pub req: Request,
}

/// Collect and delete every request waiting in [`DIR`].
pub fn take(sys: &dyn System) -> Vec<Incoming> {
    let mut out = vec![];
    for name in sys.list(DIR) {
        if name.ends_with(".ost-tmp") {
            continue; // still being written
        }
        let path = format!("{DIR}/{name}");
        let from_uid = sys.owner(&path);
        let data = from_uid.and_then(|_| sys.read(&path));
        let _ = sys.remove(&path);
        let req = data
            .filter(|d| d.len() <= 4096)
            .and_then(|d| serde_json::from_str(&d).ok());
        if let (Some(from_uid), Some(req)) = (from_uid, req) {
            out.push(Incoming { from_uid, req });
        }
    }
    out
}

/// Write a request as the calling user; returns its path.
pub fn submit(sys: &dyn System, req: &Request, uid: u32) -> Result<String, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = format!("{DIR}/{nanos}-{}", std::process::id());
    let json = serde_json::to_string(req).map_err(|e| e.to_string())?;
    sys.write(&path, &json, 0o600, uid)?;
    Ok(path)
}

/// The 6-digit TOTP for `key` at time step `step` (RFC 6238 / 4226).
pub fn totp(key: &[u8], step: u64) -> String {
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("hmac takes any key length");
    mac.update(&step.to_be_bytes());
    let d = mac.finalize().into_bytes();
    let off = (d[19] & 0x0f) as usize;
    let bin = u32::from_be_bytes([d[off] & 0x7f, d[off + 1], d[off + 2], d[off + 3]]);
    format!("{:06}", bin % 1_000_000)
}

/// RFC 4648 base32 (what authenticator apps use), padding and case ignored.
pub fn base32(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (vec![], 0u64, 0);
    for c in s
        .trim_end_matches('=')
        .chars()
        .filter(|c| !c.is_whitespace())
    {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u64 - 'A' as u64,
            c @ '2'..='7' => c as u64 - '2' as u64 + 26,
            _ => return None,
        };
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The guard in front of the codes. Memory only: a restart forgets it, which
/// at worst gives a guesser a fresh 5 tries.
#[derive(Default)]
pub struct Gate {
    used: BTreeSet<u64>,
    wrong: u32,
    ignore_until: u64,
}

impl Gate {
    pub fn check(&mut self, secret: Option<&str>, code: &str, now_unix: u64) -> Result<(), String> {
        if now_unix < self.ignore_until {
            return Err("Too many wrong codes. Try again in a while.".into());
        }
        let step = now_unix / 30;
        let key = secret.and_then(base32);
        let hit = key.and_then(|k| {
            (step.saturating_sub(1)..=step + 1)
                .find(|s| !self.used.contains(s) && totp(&k, *s) == code.trim())
        });
        if let Some(s) = hit {
            self.used.insert(s);
            self.used.retain(|u| u + 2 >= step);
            self.wrong = 0;
            return Ok(());
        }
        self.wrong += 1;
        if self.wrong >= 5 {
            self.wrong = 0;
            self.ignore_until = now_unix + 15 * 60;
        }
        Err("That code didn't work.".into())
    }
}
