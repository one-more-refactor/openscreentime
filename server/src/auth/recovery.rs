//! Recovery codes: the way back in when a parent loses every passkey.
//!
//! Eight codes, shown once at registration (or when a parent makes a fresh
//! set), stored as sha256, each good for one sign-in. Signing in with one
//! (`POST /api/auth/recover`) gives a normal session; the console then asks
//! for a new passkey straight away (`/api/me/passkeys/new/*`).

use axum::extract::State;
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqliteConnection;

use super::session;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::state::AppState;
use crate::tokens::{human_code, sha256_hex};

const CODES: usize = 8;

/// "abcd-EFGH 2345" and "ABCDEFGH2345" are the same code.
fn normalize(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Replace the parent's codes with a fresh set and return them (plain text,
/// for showing once).
pub async fn issue(conn: &mut SqliteConnection, parent_id: &str) -> ApiResult<Vec<String>> {
    sqlx::query("DELETE FROM recovery_codes WHERE parent_id = ?")
        .bind(parent_id)
        .execute(&mut *conn)
        .await?;
    let mut codes = Vec::with_capacity(CODES);
    for _ in 0..CODES {
        let raw = human_code(12); // ~59 bits; it is rate-limited and one-time
        sqlx::query("INSERT INTO recovery_codes (code_hash, parent_id) VALUES (?, ?)")
            .bind(sha256_hex(&raw))
            .bind(parent_id)
            .execute(&mut *conn)
            .await?;
        codes.push(format!("{}-{}-{}", &raw[..4], &raw[4..8], &raw[8..]));
    }
    Ok(codes)
}

#[derive(Deserialize)]
pub struct Recover {
    code: String,
}

/// `POST /api/auth/recover {code}` → signed in; the code is spent.
pub async fn recover(
    State(app): State<AppState>,
    jar: CookieJar,
    Json(req): Json<Recover>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let mut tx = app.db.begin().await?;
    // Spending the code and reading whose it was is one statement, so the
    // same code can't sign in twice even from two tabs at once.
    let parent_id: Option<String> = sqlx::query_scalar(
        "UPDATE recovery_codes SET used_at = ?
          WHERE code_hash = ? AND used_at IS NULL RETURNING parent_id",
    )
    .bind(chrono::Utc::now())
    .bind(sha256_hex(&normalize(&req.code)))
    .fetch_optional(&mut *tx)
    .await?;
    let parent_id = parent_id.ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "wrong_code",
            "that recovery code isn't valid (each one works once)",
        )
    })?;
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM recovery_codes WHERE parent_id = ? AND used_at IS NULL",
    )
    .bind(&parent_id)
    .fetch_one(&mut *tx)
    .await?;
    let cookie = session::start(&app, &mut tx, &parent_id).await?;
    let account = session::account_json(&mut tx, &parent_id).await?;
    tx.commit().await?;
    Ok((
        jar.add(cookie),
        Json(json!({ "account": account, "recovery_codes_left": left, "add_passkey": true })),
    ))
}

/// `GET /api/me/recovery-codes` — how many are left, never which.
pub async fn status(State(app): State<AppState>, parent: Parent) -> ApiResult<Json<Value>> {
    let unused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM recovery_codes WHERE parent_id = ? AND used_at IS NULL",
    )
    .bind(&parent.id)
    .fetch_one(&app.db)
    .await?;
    Ok(Json(json!({ "unused": unused, "total": CODES })))
}

/// `POST /api/me/recovery-codes` — a fresh set, shown once; the old set dies.
pub async fn regenerate(State(app): State<AppState>, parent: Parent) -> ApiResult<Json<Value>> {
    let mut tx = app.db.begin().await?;
    let codes = issue(&mut tx, &parent.id).await?;
    tx.commit().await?;
    Ok(Json(json!({ "codes": codes })))
}
