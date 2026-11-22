//! Paired computers in the console: the list, renaming, removing, and each
//! computer's unlock-code secret.
//!
//! A computer only exists once a parent claimed its pairing code
//! (`pairing.rs`); there is no "pending" device and no enroll token.
//! "Online" means it synced in the last 90 seconds. Removing a computer
//! kills its token at once; the server can't reach the computer to undo
//! anything there (`sudo ost uninstall` does that).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::day::local_day;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::logins::{LoginRow, LOGIN_COLS};
use crate::state::AppState;
use crate::totp;

/// An agent syncs every 15 s; six missed syncs and it shows as offline.
pub const ONLINE_SECS: i64 = 90;

#[derive(sqlx::FromRow)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub hostname: String,
    pub unlock_secret: String,
    pub agent_version: String,
    pub utc_offset_min: i32,
    pub last_seen: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

pub const DEVICE_COLS: &str =
    "id, name, hostname, unlock_secret, agent_version, utc_offset_min, last_seen, created_at";

impl DeviceRow {
    pub fn online(&self) -> bool {
        self.last_seen
            .is_some_and(|t| (Utc::now() - t).num_seconds() < ONLINE_SECS)
    }
}

pub async fn get(db: &SqlitePool, id: &str) -> ApiResult<DeviceRow> {
    sqlx::query_as(&format!("SELECT {DEVICE_COLS} FROM devices WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| ApiError::not_found("no such computer"))
}

/// The console's `Device`, with its logins (`users`) and their minutes on
/// this computer today.
pub async fn device_json(db: &SqlitePool, d: &DeviceRow) -> ApiResult<Value> {
    let logins: Vec<LoginRow> = sqlx::query_as(&format!(
        "SELECT {LOGIN_COLS} FROM logins WHERE device_id = ? ORDER BY uid"
    ))
    .bind(&d.id)
    .fetch_all(db)
    .await?;
    let today = local_day(d.utc_offset_min, Utc::now());
    let mut users = Vec::with_capacity(logins.len());
    for l in &logins {
        let secs: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(seconds), 0) FROM usage WHERE device_id = ? AND uid = ? AND day = ?",
        )
        .bind(&d.id)
        .bind(l.uid)
        .bind(&today)
        .fetch_one(db)
        .await?;
        let mut u = l.json();
        u["used_minutes_today"] = json!(secs / 60);
        users.push(u);
    }
    Ok(json!({
        "id": d.id,
        "name": d.name,
        "hostname": d.hostname,
        "agent_version": d.agent_version,
        "status": if d.online() { "online" } else { "offline" },
        "locked": logins.iter().any(|l| l.locked),
        "last_seen": d.last_seen,
        "created_at": d.created_at,
        "utc_offset_secs": d.utc_offset_min * 60,
        "users": users,
    }))
}

pub async fn all_json(db: &SqlitePool) -> ApiResult<Vec<Value>> {
    let rows: Vec<DeviceRow> = sqlx::query_as(&format!(
        "SELECT {DEVICE_COLS} FROM devices ORDER BY lower(name)"
    ))
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for d in &rows {
        out.push(device_json(db, d).await?);
    }
    Ok(out)
}

/// `GET /api/devices`
pub async fn list(State(app): State<AppState>, _p: Parent) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "devices": all_json(&app.db).await? })))
}

#[derive(Deserialize)]
pub struct Rename {
    name: String,
}

/// `PATCH /api/devices/{id} {name}`
pub async fn patch(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<Rename>,
) -> ApiResult<Json<Value>> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad("a name, please (up to 64 characters)"));
    }
    get(&app.db, &id).await?;
    sqlx::query("UPDATE devices SET name = ? WHERE id = ?")
        .bind(name)
        .bind(&id)
        .execute(&app.db)
        .await?;
    let d = get(&app.db, &id).await?;
    Ok(Json(json!({ "device": device_json(&app.db, &d).await? })))
}

/// `DELETE /api/devices/{id}` — its token stops working; its logins and
/// their usage go with it.
pub async fn delete(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let done = sqlx::query("DELETE FROM devices WHERE id = ?")
        .bind(&id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::not_found("no such computer"));
    }
    Ok(StatusCode::NO_CONTENT)
}

fn unlock_json(d: &DeviceRow, secret: &str) -> Value {
    let now = Utc::now().timestamp();
    json!({
        "code": totp::code_at(secret, now),
        "seconds_left": totp::PERIOD - now % totp::PERIOD,
        "period": totp::PERIOD,
        "device_name": d.name,
        "secret": secret,
        "otpauth_url": totp::otpauth_url(secret, &d.name),
    })
}

/// `GET /api/devices/{id}/unlock-code` — the current code, and the secret as
/// an `otpauth://` link to put the codes in an authenticator app.
pub async fn unlock_code(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let d = get(&app.db, &id).await?;
    Ok(Json(unlock_json(&d, &d.unlock_secret)))
}

/// `POST /api/devices/{id}/unlock-code/rotate` — a new secret. Old codes
/// stop working once the computer syncs; authenticator apps need the new link.
pub async fn rotate_unlock_code(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let d = get(&app.db, &id).await?;
    let secret = totp::new_secret();
    sqlx::query("UPDATE devices SET unlock_secret = ? WHERE id = ?")
        .bind(&secret)
        .bind(&id)
        .execute(&app.db)
        .await?;
    Ok(Json(unlock_json(&d, &secret)))
}
