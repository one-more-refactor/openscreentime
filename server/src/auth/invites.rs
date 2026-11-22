//! Inviting the other parent: a one-time link, valid three days.
//!
//! The link carries a random token (only its sha256 is stored). Opening it
//! lets one person register a passkey as a parent of this household
//! (`/api/auth/register/*` with `invite`); then the invite is gone. A parent
//! is a parent: there are no lesser roles.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiResult;
use crate::extract::Parent;
use crate::state::AppState;
use crate::tokens::{random_hex, sha256_hex, unix_now};

const INVITE_DAYS: i64 = 3;

/// `POST /api/invites` → `{url, expires_at}`.
pub async fn create(State(app): State<AppState>, parent: Parent) -> ApiResult<Json<Value>> {
    let token = random_hex(24);
    let expires_at = unix_now() + INVITE_DAYS * 86_400;
    sqlx::query("DELETE FROM invites WHERE expires_at <= ?")
        .bind(unix_now())
        .execute(&app.db)
        .await?;
    sqlx::query("INSERT INTO invites (token_hash, created_by, expires_at) VALUES (?, ?, ?)")
        .bind(sha256_hex(&token))
        .bind(&parent.id)
        .bind(expires_at)
        .execute(&app.db)
        .await?;
    let expires = chrono::DateTime::from_timestamp(expires_at, 0).unwrap_or_default();
    Ok(Json(json!({
        "url": app.settings.link(&format!("/invite/{token}")),
        "token": token,
        "expires_at": expires,
    })))
}
