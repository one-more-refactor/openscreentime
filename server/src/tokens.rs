//! Random secrets and how they are kept.
//!
//! Every bearer secret a caller presents (session, device token, invite,
//! recovery code, pair secret) is stored as its sha256 and compared in
//! constant time. The one exception is the kid token, see `logins` in the migration.

use rand::{Rng, RngCore};
use sha2::{Digest, Sha256};

/// `bytes` random bytes, hex-encoded.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

/// A code meant to be read and typed by a person: letters and digits with
/// the look-alikes (0/O, 1/I/L) left out.
pub fn human_code(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// Constant-time equality, so a wrong guess learns nothing from the timing.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = (a.len() != b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Now, in unix seconds (for the expiry columns).
pub fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}
