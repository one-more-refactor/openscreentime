//! A fixed-window rate limit for the doors a stranger can knock on: sign-in,
//! registration, recovery and pairing.
//!
//! Per caller address, per group, per minute. Behind a reverse proxy every
//! caller has the proxy's address, so the limit becomes one per group for the
//! whole server — still fine for a single household, and it never trusts a
//! header a caller could forge. It never limits a signed-in parent's work or
//! an agent's sync.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;
use crate::state::AppState;

const WINDOW: Duration = Duration::from_secs(60);

/// Sign-in, registration, recovery: per minute, per address.
pub const AUTH_PER_MINUTE: u32 = 30;
/// Pairing: an agent polls about every 2 s while it waits, so more room.
pub const PAIR_PER_MINUTE: u32 = 90;

/// (group, caller) → (window start, requests in it).
type Windows = HashMap<(&'static str, IpAddr), (Instant, u32)>;

#[derive(Default)]
pub struct RateLimiter {
    windows: Mutex<Windows>,
}

impl RateLimiter {
    /// Count one request; false once the window is full.
    pub fn allow(&self, group: &'static str, ip: IpAddr, per_minute: u32) -> bool {
        let now = Instant::now();
        let mut w = self.windows.lock().unwrap_or_else(|p| p.into_inner());
        // Forget old windows now and then, so the map can't grow forever.
        if w.len() > 10_000 {
            w.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
        }
        let entry = w.entry((group, ip)).or_insert((now, 0));
        if now.duration_since(entry.0) >= WINDOW {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= per_minute
    }
}

fn caller(req: &Request) -> IpAddr {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
}

async fn limit(app: &AppState, group: &'static str, n: u32, req: Request, next: Next) -> Response {
    if app.limiter.allow(group, caller(&req), n) {
        next.run(req).await
    } else {
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many tries — wait a minute and try again",
        )
        .into_response()
    }
}

pub async fn auth(State(app): State<AppState>, req: Request, next: Next) -> Response {
    limit(&app, "auth", AUTH_PER_MINUTE, req, next).await
}

pub async fn pair(State(app): State<AppState>, req: Request, next: Next) -> Response {
    limit(&app, "pair", PAIR_PER_MINUTE, req, next).await
}
