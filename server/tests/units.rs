//! Small pure pieces: TOTP against the RFC, local days.

use openscreentime_server::{day, totp};

/// RFC 6238 appendix B, SHA-1, secret "12345678901234567890".
#[test]
fn totp_matches_the_rfc_vectors() {
    let secret = base32::encode(
        base32::Alphabet::Rfc4648 { padding: false },
        b"12345678901234567890",
    );
    assert_eq!(totp::code_at(&secret, 59).unwrap(), "287082");
    assert_eq!(totp::code_at(&secret, 1_111_111_109).unwrap(), "081804");
    assert_eq!(totp::code_at(&secret, 2_000_000_000).unwrap(), "279037");
    assert_eq!(totp::new_secret().len(), 32);
}

#[test]
fn local_day_follows_the_computers_clock() {
    let at = chrono::DateTime::parse_from_rfc3339("2026-11-22T23:30:00Z")
        .unwrap()
        .to_utc();
    assert_eq!(day::local_day(0, at), "2026-11-22");
    assert_eq!(day::local_day(60, at), "2026-11-23");
    assert_eq!(day::local_day(-600, at), "2026-11-22");
    // Nonsense offsets are clamped, not trusted.
    assert_eq!(day::local_day(100_000, at), day::local_day(14 * 60, at));
}
