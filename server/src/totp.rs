//! Unlock codes: a standard TOTP (RFC 6238 — SHA-1, 30 s, 6 digits) per
//! computer.
//!
//! The server makes the secret, gives it to the agent on every sync and shows
//! it to parents as an `otpauth://` link for their authenticator app. The
//! agent checks codes offline. The server never checks a code itself.

use hmac::{Hmac, Mac};
use sha1::Sha1;

pub const PERIOD: i64 = 30;

/// 20 random bytes, base32 without padding (what authenticator apps expect).
pub fn new_secret() -> String {
    let mut bytes = [0u8; 20];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut bytes);
    base32::encode(base32::Alphabet::Rfc4648 { padding: false }, &bytes)
}

/// The 6-digit code at unix time `t`.
pub fn code_at(secret: &str, t: i64) -> Option<String> {
    let key = base32::decode(base32::Alphabet::Rfc4648 { padding: false }, secret)?;
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    mac.update(&((t / PERIOD) as u64).to_be_bytes());
    let h = mac.finalize().into_bytes();
    // RFC 4226 dynamic truncation.
    let off = (h[19] & 0x0f) as usize;
    let bin = u32::from_be_bytes([h[off] & 0x7f, h[off + 1], h[off + 2], h[off + 3]]);
    Some(format!("{:06}", bin % 1_000_000))
}

/// `otpauth://totp/OpenScreenTime:<label>?secret=…&issuer=OpenScreenTime`
pub fn otpauth_url(secret: &str, label: &str) -> String {
    let label: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!(
        "otpauth://totp/OpenScreenTime:{label}?secret={secret}&issuer=OpenScreenTime&period={PERIOD}&digits=6"
    )
}
