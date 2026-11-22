//! `POST /agent/sync` — the agent's one call, every `poll_secs`.
//!
//! In: what the computer saw (its logins, today's usage totals, who is
//! locked, asks and unlock-code grants made on it). Out: for each managed
//! login, the person's rules and their day so far, plus the unlock secret.
//!
//! Everything in is idempotent — usage rows are replaced, asks and grants
//! carry the agent's ids — so a sync can be re-sent after any failure. The
//! answer never lists an admin login or a uid below 1000.
//!
//! "More time" of every kind is an override, never budget (`day.rs`): an
//! unlock code moves `override_until` to the `until` the agent applied. The
//! answer is computed after the request is recorded, so it already carries
//! that override (the agent drops its code grants once a sync succeeds).
//! `granted_secs_today` is therefore always 0; it stays for the wire format.

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqliteConnection;

use crate::day::{self, local_day, MAX_OFFSET_MIN};
use crate::error::ApiResult;
use crate::extract::Agent;
use crate::logins::{self, Login};
use crate::state::AppState;
use crate::usage::{self, UsageRow};
use crate::{asks, people};

pub const POLL_SECS: u32 = 15;
/// The most asks or code grants one sync may carry.
const MAX_ITEMS: usize = 50;

#[derive(Deserialize)]
pub struct SyncReq {
    #[serde(default)]
    agent_version: String,
    #[serde(default)]
    utc_offset_min: i32,
    #[serde(default)]
    logins: Vec<Login>,
    #[serde(default)]
    usage: Vec<UsageRow>,
    #[serde(default)]
    locked: Vec<u32>,
    #[serde(default)]
    asks: Vec<AgentAsk>,
    #[serde(default)]
    code_grants: Vec<CodeGrant>,
}

#[derive(Deserialize)]
pub struct AgentAsk {
    id: String,
    uid: u32,
    minutes: i64,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
pub struct CodeGrant {
    id: String,
    uid: u32,
    minutes: i64,
    /// The override the agent applied locally. (`at` is accepted and unused.)
    #[serde(default)]
    until: Option<DateTime<Utc>>,
}

/// Agent-chosen ids are short and plain (the agent uses UUIDs).
fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The person a login on this computer belongs to — only if it may be
/// managed at all.
async fn managed_person(
    conn: &mut SqliteConnection,
    device_id: &str,
    uid: u32,
) -> ApiResult<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT person_id FROM logins
          WHERE device_id = ? AND uid = ? AND person_id IS NOT NULL AND admin = 0 AND uid >= 1000",
    )
    .bind(device_id)
    .bind(uid)
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// Apply the computer's unlock codes, each once (by its id). The agent sends
/// `until`, the override it already applied locally; the server takes it,
/// capped at `now + minutes + 24 h` so a wrong clock can't buy a week. Without
/// `until` (an older agent), the code is "more time" like any other: the
/// next stop moves `minutes` later. Never shortens a longer override.
async fn apply_code_grants(app: &AppState, device_id: &str, grants: &[CodeGrant]) -> ApiResult<()> {
    for g in grants.iter().filter(|g| plain_id(&g.id)).take(MAX_ITEMS) {
        let person = {
            let mut conn = app.db.acquire().await?;
            managed_person(&mut conn, device_id, g.uid).await?
        };
        let Some(person) = person else { continue };
        let minutes = g.minutes.clamp(1, asks::MAX_MINUTES);
        let cap = Utc::now() + Duration::minutes(minutes) + Duration::hours(24);
        let until = match g.until {
            Some(u) => Some(u.min(cap)),
            None => {
                day::more_time_until(&app.db, &people::get(&app.db, &person).await?, minutes)
                    .await?
            }
        };
        let mut tx = app.db.begin().await?;
        let new = sqlx::query(
            "INSERT OR IGNORE INTO code_unlocks (id, person_id, until, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&g.id)
        .bind(&person)
        .bind(until.unwrap_or_else(Utc::now))
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        // A re-sent sync finds the id already there and changes nothing.
        if let (1, Some(until)) = (new.rows_affected(), until) {
            day::push_override(&mut tx, &person, until).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

/// Write down what the computer reported, in one transaction.
async fn record(app: &AppState, device_id: &str, req: &SyncReq, offset: i32) -> ApiResult<()> {
    let mut tx = app.db.begin().await?;
    let version: String = req.agent_version.chars().take(32).collect();
    sqlx::query(
        "UPDATE devices SET agent_version = ?, utc_offset_min = ?, last_seen = ? WHERE id = ?",
    )
    .bind(version)
    .bind(offset)
    .bind(Utc::now())
    .bind(device_id)
    .execute(&mut *tx)
    .await?;
    logins::upsert(&mut tx, device_id, &req.logins).await?;

    sqlx::query("UPDATE logins SET locked = 0 WHERE device_id = ?")
        .bind(device_id)
        .execute(&mut *tx)
        .await?;
    for uid in req.locked.iter().take(logins::MAX_LOGINS) {
        sqlx::query("UPDATE logins SET locked = 1 WHERE device_id = ? AND uid = ?")
            .bind(device_id)
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    }

    usage::store(&mut tx, device_id, &req.usage).await?;

    for a in req.asks.iter().filter(|a| plain_id(&a.id)).take(MAX_ITEMS) {
        if let Some(person) = managed_person(&mut tx, device_id, a.uid).await? {
            asks::file(&mut tx, &a.id, &person, Some(device_id), a.minutes, &a.note).await?;
        }
    }
    tx.commit().await?;
    // After the usage above is in: "more time" is measured from it.
    apply_code_grants(app, device_id, &req.code_grants).await
}

/// `POST /agent/sync`
pub async fn sync(
    State(app): State<AppState>,
    agent: Agent,
    Json(req): Json<SyncReq>,
) -> ApiResult<Json<Value>> {
    let offset = req.utc_offset_min.clamp(-MAX_OFFSET_MIN, MAX_OFFSET_MIN);
    record(&app, &agent.device_id, &req, offset).await?;

    let today = local_day(offset, Utc::now());
    let managed: Vec<(u32, String, String)> = sqlx::query_as(
        "SELECT uid, person_id, kid_token FROM logins
          WHERE device_id = ? AND person_id IS NOT NULL AND admin = 0 AND uid >= 1000
          ORDER BY uid",
    )
    .bind(&agent.device_id)
    .fetch_all(&app.db)
    .await?;

    let mut out = Vec::with_capacity(managed.len());
    for (uid, person_id, kid_token) in managed {
        let p = people::get(&app.db, &person_id).await?;
        let total = day::used_secs(&app.db, &p.id, &today).await?;
        let here: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(seconds), 0) FROM usage WHERE device_id = ? AND uid = ? AND day = ?",
        )
        .bind(&agent.device_id)
        .bind(uid)
        .bind(&today)
        .fetch_one(&app.db)
        .await?;
        out.push(json!({
            "uid": uid,
            "person_id": p.id,
            "name": p.name,
            "rules": p.rules(),
            "paused": p.paused,
            "override_until": p.override_active(),
            // Always 0: more time is in `override_until` (see the header).
            "granted_secs_today": 0,
            "used_secs_elsewhere_today": (total - here).max(0),
            "kid_token": kid_token,
        }));
    }

    // Recent asks of the people managed here — from the kid page or this
    // computer — with the login to notify when a parent answers.
    let answers: Vec<(String, u32, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT a.id, MIN(l.uid), a.status, a.minutes, a.granted_minutes FROM asks a
           JOIN logins l ON l.person_id = a.person_id AND l.device_id = ?
                        AND l.admin = 0 AND l.uid >= 1000
          WHERE a.created_at > ?
          GROUP BY a.id ORDER BY a.created_at",
    )
    .bind(&agent.device_id)
    .bind(Utc::now() - Duration::hours(48))
    .fetch_all(&app.db)
    .await?;
    let answers: Vec<Value> = answers
        .into_iter()
        .map(|(id, uid, status, asked, granted)| {
            json!({ "id": id, "uid": uid, "status": status, "minutes": granted.unwrap_or(asked) })
        })
        .collect();

    let secret: String = sqlx::query_scalar("SELECT unlock_secret FROM devices WHERE id = ?")
        .bind(&agent.device_id)
        .fetch_one(&app.db)
        .await?;
    Ok(Json(json!({
        "people": out,
        "asks": answers,
        "unlock_secret": secret,
        "poll_secs": POLL_SECS,
    })))
}
