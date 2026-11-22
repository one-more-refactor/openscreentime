//! Parent sign-in. Passkeys only, plus one-time recovery codes.
//!
//! - `session` — the cookie, `/api/me`, sign out, first-run state.
//! - `passkeys` — create the household, accept an invite, sign in, manage
//!   your passkeys.
//! - `recovery` — the codes shown once at registration, and signing in
//!   with one.
//! - `invites` — the one-time link that lets a second parent register.

pub mod invites;
pub mod passkeys;
pub mod recovery;
pub mod session;
