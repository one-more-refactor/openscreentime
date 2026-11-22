//! Console sessions: a random token in an HttpOnly cookie, its sha256 in the
//! database, 30 days, not sliding.
//!
//! Also `GET /api/auth/config` (is this a fresh server?), `GET /api/me` and
//! sign out. A session is only ever made by a finished passkey ceremony or a
//! recovery code; nothing else mints one.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde_json::{json, Value};
use sqlx::SqliteConnection;

use crate::error::ApiResult;
use crate::extract::Parent;
use crate::state::AppState;
use crate::tokens::{random_hex, sha256_hex, unix_now};

pub const SESSION_COOKIE: &str = "ost_session";
const SESSION_DAYS: i64 = 30;

/// Make a session for `parent_id` and return the cookie that carries it.
pub async fn start(
    app: &AppState,
    conn: &mut SqliteConnection,
    parent_id: &str,
) -> ApiResult<Cookie<'static>> {
    let token = random_hex(32);
    sqlx::query("INSERT INTO sessions (token_hash, parent_id, expires_at) VALUES (?, ?, ?)")
        .bind(sha256_hex(&token))
        .bind(parent_id)
        .bind(unix_now() + SESSION_DAYS * 86_400)
        .execute(&mut *conn)
        .await?;
    // Lazy clean-up: expired sessions are never valid anyway.
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(unix_now())
        .execute(&mut *conn)
        .await?;
    Ok(cookie(app, SESSION_COOKIE, token))
}

/// An HttpOnly, SameSite=Lax cookie; Secure unless the server is plain http.
pub fn cookie(app: &AppState, name: &'static str, value: String) -> Cookie<'static> {
    Cookie::build((name, value))
        .path("/")
        .http_only(true)
        .secure(app.settings.cookie_secure())
        .same_site(SameSite::Lax)
        .build()
}

/// The signed-in parent, as the console shows them.
pub async fn account_json(conn: &mut SqliteConnection, parent_id: &str) -> ApiResult<Value> {
    let (id, name, created_at): (String, String, String) =
        sqlx::query_as("SELECT id, name, created_at FROM parents WHERE id = ?")
            .bind(parent_id)
            .fetch_one(&mut *conn)
            .await?;
    Ok(json!({ "id": id, "display_name": name, "role": "parent", "created_at": created_at }))
}

/// `GET /api/auth/config` — public. A fresh server shows "create your
/// household", which always needs the setup code.
pub async fn config(State(app): State<AppState>) -> ApiResult<Json<Value>> {
    let parents: i64 = sqlx::query_scalar("SELECT count(*) FROM parents")
        .fetch_one(&app.db)
        .await?;
    Ok(Json(
        json!({ "needs_setup": parents == 0, "setup_code_required": parents == 0 }),
    ))
}

/// `GET /api/me`
pub async fn me(State(app): State<AppState>, parent: Parent) -> ApiResult<Json<Value>> {
    let mut conn = app.db.acquire().await?;
    let account = account_json(&mut conn, &parent.id).await?;
    Ok(Json(json!({ "account": account })))
}

/// `POST /api/auth/logout` — ends this session (only this one).
pub async fn logout(
    State(app): State<AppState>,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    if let Some(c) = jar.get(SESSION_COOKIE) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(sha256_hex(c.value()))
            .execute(&app.db)
            .await?;
    }
    Ok((
        jar.remove(cookie(&app, SESSION_COOKIE, String::new())),
        StatusCode::NO_CONTENT,
    ))
}
