//! # openscreentime-server — one household's screen-time server
//!
//! Parents sign in with passkeys and set each kid's rules in the console;
//! computers pair once and then sync every 15 seconds. That is all it does.
//! It never reaches out to a computer (agents dial in), never runs anything
//! on one, and never holds more than one household.
//!
//! Start at [`router::router`]: every route and who may call it.

pub mod asks;
pub mod auth;
pub mod day;
pub mod devices;
pub mod error;
pub mod extract;
pub mod family;
pub mod files;
pub mod kid;
pub mod logins;
pub mod pairing;
pub mod people;
pub mod rate_limit;
pub mod router;
pub mod settings;
pub mod state;
pub mod sync;
pub mod tokens;
pub mod totp;
pub mod usage;
