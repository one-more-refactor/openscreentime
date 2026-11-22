//! Who is calling: the three extractors every handler starts with.
//!
//! - [`Parent`] — a console session cookie. The only way into `/api/*`
//!   parent routes; a bearer token of any kind is ignored here.
//! - [`Agent`] — a paired computer's bearer token (`/agent/sync`).
//! - [`Kid`] — a kid token (`/api/kid*`): one person, read own day + ask.
//!
//! A handler that takes none of these is public, and the router says so.

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum_extra::extract::cookie::CookieJar;

use crate::auth::session::SESSION_COOKIE;
use crate::error::ApiError;
use crate::state::AppState;
use crate::tokens::{sha256_hex, unix_now};

/// A signed-in parent.
pub struct Parent {
    pub id: String,
    pub name: String,
}

/// A paired computer.
pub struct Agent {
    pub device_id: String,
}

/// A kid's own page: one person, as seen from one computer (the kid token
/// belongs to their login there).
pub struct Kid {
    pub person_id: String,
    pub device_id: String,
}

fn bearer(parts: &Parts) -> Option<&str> {
    let v = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let t = v.strip_prefix("Bearer ")?.trim();
    (!t.is_empty()).then_some(t)
}

impl FromRequestParts<AppState> for Parent {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, ApiError> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get(SESSION_COOKIE)
            .map(|c| c.value().to_string())
            .ok_or_else(|| ApiError::unauthorized("sign in first"))?;
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT p.id, p.name FROM sessions s JOIN parents p ON p.id = s.parent_id
              WHERE s.token_hash = ? AND s.expires_at > ?",
        )
        .bind(sha256_hex(&token))
        .bind(unix_now())
        .fetch_optional(&app.db)
        .await?;
        let (id, name) = row.ok_or_else(|| ApiError::unauthorized("sign in again"))?;
        Ok(Parent { id, name })
    }
}

impl FromRequestParts<AppState> for Agent {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, ApiError> {
        let token = bearer(parts).ok_or_else(|| ApiError::unauthorized("no device token"))?;
        // A removed computer's token simply stops matching: 401.
        let device_id: Option<String> =
            sqlx::query_scalar("SELECT id FROM devices WHERE token_hash = ?")
                .bind(sha256_hex(token))
                .fetch_optional(&app.db)
                .await?;
        let device_id = device_id.ok_or_else(|| ApiError::unauthorized("unknown device"))?;
        Ok(Agent { device_id })
    }
}

impl FromRequestParts<AppState> for Kid {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, ApiError> {
        let token = bearer(parts).ok_or_else(|| ApiError::unauthorized("no kid token"))?;
        // Only a managed login's token works: unassign the login and its
        // token stops at once.
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT person_id, device_id FROM logins
              WHERE kid_token = ? AND person_id IS NOT NULL",
        )
        .bind(token)
        .fetch_optional(&app.db)
        .await?;
        let (person_id, device_id) =
            row.ok_or_else(|| ApiError::unauthorized("unknown kid token"))?;
        Ok(Kid {
            person_id,
            device_id,
        })
    }
}
