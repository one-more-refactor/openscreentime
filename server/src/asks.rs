//! "Can I have more time?" — asks, and a parent's answer.
//!
//! An ask comes from the kid page (`kid.rs`) or from an agent's sync; either
//! way it carries an id, so sending it twice files it once. Approving one
//! moves the person's next stop that many minutes later (an override,
//! `day.rs`), kept as a grant with the ask's id; the computer gets it on
//! its next sync. An ask is answered once; a second answer is a 409.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{SqliteConnection, SqlitePool};

use crate::day;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::settings::Settings;
use crate::state::AppState;

/// Asks are for 1 to 240 minutes.
pub const MAX_MINUTES: i64 = 240;

#[derive(sqlx::FromRow)]
pub struct AskRow {
    pub id: String,
    pub person_id: String,
    pub device_id: Option<String>,
    pub minutes: i64,
    pub note: String,
    pub status: String,
    pub granted_minutes: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
}

pub const ASK_COLS: &str =
    "id, person_id, device_id, minutes, note, status, granted_minutes, created_at, decided_at";

/// File an ask. Returns false if that id was already filed.
pub async fn file(
    conn: &mut SqliteConnection,
    id: &str,
    person_id: &str,
    device_id: Option<&str>,
    minutes: i64,
    note: &str,
) -> ApiResult<bool> {
    let note: String = note.trim().chars().take(200).collect();
    let done = sqlx::query(
        "INSERT OR IGNORE INTO asks (id, person_id, device_id, minutes, note, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(person_id)
    .bind(device_id)
    .bind(minutes.clamp(1, MAX_MINUTES))
    .bind(note)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub fn approve_url(settings: &Settings, id: &str) -> String {
    settings.link(&format!("/approve/{id}"))
}

/// The console's view of an ask, with whose and which computer.
pub async fn ask_json(app: &AppState, a: &AskRow) -> ApiResult<Value> {
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM people WHERE id = ?")
        .bind(&a.person_id)
        .fetch_optional(&app.db)
        .await?;
    let device_name: Option<String> = match &a.device_id {
        Some(d) => {
            sqlx::query_scalar("SELECT name FROM devices WHERE id = ?")
                .bind(d)
                .fetch_optional(&app.db)
                .await?
        }
        None => None,
    };
    Ok(json!({
        "id": a.id,
        "account_id": a.person_id,
        "name": name,
        "minutes": a.minutes,
        "note": a.note,
        "status": a.status,
        "granted_minutes": a.granted_minutes,
        "created_at": a.created_at,
        "decided_at": a.decided_at,
        "device_id": a.device_id,
        "device_name": device_name,
        "approve_url": approve_url(&app.settings, &a.id),
    }))
}

pub async fn get(db: &SqlitePool, id: &str) -> ApiResult<AskRow> {
    sqlx::query_as(&format!("SELECT {ASK_COLS} FROM asks WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| ApiError::not_found("no such ask"))
}

/// Every ask still waiting, newest first (for the home screen).
pub async fn pending_json(app: &AppState) -> ApiResult<Vec<Value>> {
    let rows: Vec<AskRow> = sqlx::query_as(&format!(
        "SELECT {ASK_COLS} FROM asks WHERE status = 'pending' ORDER BY created_at DESC LIMIT 100"
    ))
    .fetch_all(&app.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for a in &rows {
        out.push(ask_json(app, a).await?);
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    status: Option<String>,
}

/// `GET /api/asks[?status=pending]` — the latest 100.
pub async fn list(
    State(app): State<AppState>,
    _p: Parent,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let rows: Vec<AskRow> = sqlx::query_as(&format!(
        "SELECT {ASK_COLS} FROM asks WHERE (?1 IS NULL OR status = ?1)
          ORDER BY created_at DESC LIMIT 100"
    ))
    .bind(q.status)
    .fetch_all(&app.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for a in &rows {
        out.push(ask_json(&app, a).await?);
    }
    Ok(Json(json!({ "requests": out })))
}

/// `GET /api/asks/{id}` — what the approve page shows.
pub async fn show(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let a = get(&app.db, &id).await?;
    Ok(Json(json!({ "request": ask_json(&app, &a).await? })))
}

#[derive(Deserialize, Default)]
pub struct Approve {
    /// Minutes to give; defaults to what was asked.
    #[serde(default)]
    minutes: Option<i64>,
}

/// `POST /api/asks/{id}/approve {minutes?}`
pub async fn approve(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    body: Option<Json<Approve>>,
) -> ApiResult<Json<Value>> {
    let a = get(&app.db, &id).await?;
    let minutes = body.and_then(|b| b.0.minutes).unwrap_or(a.minutes);
    if !(1..=MAX_MINUTES).contains(&minutes) {
        return Err(ApiError::bad("between 1 and 240 minutes"));
    }
    // "More time": the next stop moves `minutes` later (day.rs).
    let person = crate::people::get(&app.db, &a.person_id).await?;
    let today = day::today(&app.db, &a.person_id).await?;
    let until = day::more_time_until(&app.db, &person, minutes).await?;
    let mut tx = app.db.begin().await?;
    answer(&mut tx, &id, "approved", Some(minutes)).await?;
    day::grant(&mut tx, &id, &a.person_id, &today.day, minutes, "ask").await?;
    if let Some(until) = until {
        day::push_override(&mut tx, &a.person_id, until).await?;
    }
    tx.commit().await?;
    let a = get(&app.db, &id).await?;
    Ok(Json(json!({ "request": ask_json(&app, &a).await? })))
}

/// `POST /api/asks/{id}/deny`
pub async fn deny(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    get(&app.db, &id).await?;
    let mut conn = app.db.acquire().await?;
    answer(&mut conn, &id, "denied", None).await?;
    drop(conn);
    let a = get(&app.db, &id).await?;
    Ok(Json(json!({ "request": ask_json(&app, &a).await? })))
}

/// Answer a pending ask; refuses one that was already answered.
async fn answer(
    conn: &mut SqliteConnection,
    id: &str,
    status: &str,
    minutes: Option<i64>,
) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE asks SET status = ?, granted_minutes = ?, decided_at = ?
          WHERE id = ? AND status = 'pending'",
    )
    .bind(status)
    .bind(minutes)
    .bind(Utc::now())
    .bind(id)
    .execute(&mut *conn)
    .await?;
    if done.rows_affected() != 1 {
        return Err(ApiError::conflict("this ask was already answered"));
    }
    Ok(())
}
