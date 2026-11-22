//! Screen time per computer, per login, per day — and the two ways the
//! console reads it: "where the time went" (one day, by app and computer)
//! and the history (a few weeks, by day).
//!
//! The agent sends **totals so far** for each day; storing one replaces the
//! row, so a re-sent sync changes nothing. Only catalog apps are kept (no
//! window titles, no sites: plain Debian has no DNS log to read them from).

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{Duration, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqliteConnection;

use crate::day::local_day;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::state::AppState;

const DAY_SECS: i64 = 86_400;
/// An offline computer may upload weeks later; anything older is dropped.
const MAX_AGE_DAYS: i64 = 60;
/// The most rows one sync may carry.
pub const MAX_ROWS: usize = 500;

#[derive(Debug, Deserialize)]
pub struct UsageRow {
    pub uid: u32,
    pub day: String,
    pub seconds: i64,
    #[serde(default)]
    pub apps: BTreeMap<String, i64>,
}

/// Store a computer's daily totals (replace, never add).
pub async fn store(
    conn: &mut SqliteConnection,
    device_id: &str,
    rows: &[UsageRow],
) -> ApiResult<()> {
    let today = Utc::now().date_naive();
    for r in rows.iter().take(MAX_ROWS) {
        let Ok(day) = NaiveDate::parse_from_str(&r.day, "%Y-%m-%d") else {
            continue;
        };
        // Allow a day ahead: the computer's clock may be east of UTC.
        if day > today + Duration::days(1) || day < today - Duration::days(MAX_AGE_DAYS) {
            continue;
        }
        let apps: BTreeMap<&str, i64> = r
            .apps
            .iter()
            .filter(|(id, _)| rules::catalog::app(id).is_some())
            .map(|(id, s)| (id.as_str(), (*s).clamp(0, DAY_SECS)))
            .collect();
        sqlx::query(
            "INSERT INTO usage (device_id, uid, day, seconds, apps) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (device_id, uid, day) DO UPDATE SET
                 seconds = excluded.seconds, apps = excluded.apps",
        )
        .bind(device_id)
        .bind(r.uid)
        .bind(day.format("%Y-%m-%d").to_string())
        .bind(r.seconds.clamp(0, DAY_SECS))
        .bind(serde_json::to_string(&apps).map_err(ApiError::internal)?)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// One person's usage rows in a day range, with the computer's name.
async fn rows_for(
    app: &AppState,
    person_id: &str,
    from: &str,
    to: &str,
) -> ApiResult<Vec<(String, String, String, i64, String)>> {
    Ok(sqlx::query_as(
        "SELECT u.day, u.device_id, d.name, u.seconds, u.apps FROM usage u
           JOIN logins l ON l.device_id = u.device_id AND l.uid = u.uid
           JOIN devices d ON d.id = u.device_id
          WHERE l.person_id = ? AND u.day >= ? AND u.day <= ?
          ORDER BY u.day, d.name",
    )
    .bind(person_id)
    .bind(from)
    .bind(to)
    .fetch_all(&app.db)
    .await?)
}

#[derive(Deserialize)]
pub struct WhereQuery {
    account_id: String,
    #[serde(default)]
    day: Option<String>,
}

/// `GET /api/usage/where?account_id=…[&day=YYYY-MM-DD]` — one day (today on
/// the person's clock by default): seconds per app and per computer.
pub async fn where_time_went(
    State(app): State<AppState>,
    _p: Parent,
    Query(q): Query<WhereQuery>,
) -> ApiResult<Json<Value>> {
    let person = crate::people::get(&app.db, &q.account_id).await?;
    let day = match q.day {
        Some(d) => d,
        None => crate::day::today(&app.db, &person.id).await?.day,
    };
    let mut apps: BTreeMap<String, i64> = BTreeMap::new();
    let mut devices: Vec<Value> = Vec::new();
    for (_, device_id, name, seconds, apps_json) in rows_for(&app, &person.id, &day, &day).await? {
        let per_app: BTreeMap<String, i64> = serde_json::from_str(&apps_json).unwrap_or_default();
        for (k, s) in per_app {
            *apps.entry(k).or_default() += s;
        }
        devices.push(json!({ "id": device_id, "name": name, "seconds": seconds }));
    }
    let mut apps: Vec<(String, i64)> = apps.into_iter().collect();
    apps.sort_by_key(|a| std::cmp::Reverse(a.1));
    let apps: Vec<Value> = apps
        .into_iter()
        .map(|(key, seconds)| json!({ "key": key, "seconds": seconds }))
        .collect();
    Ok(Json(
        json!({ "day": day, "apps": apps, "devices": devices }),
    ))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(default)]
    days: Option<i64>,
}

/// `GET /api/members/{id}/history?days=14` — one entry per day, oldest
/// first, each with its computers.
pub async fn history(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    let person = crate::people::get(&app.db, &id).await?;
    let n = q.days.unwrap_or(14).clamp(1, MAX_AGE_DAYS);
    let offset = crate::day::person_offset(&app.db, &person.id).await?;
    let now = Utc::now();
    let days: Vec<String> = (0..n)
        .rev()
        .map(|i| local_day(offset, now - Duration::days(i)))
        .collect();
    let (from, to) = (days[0].clone(), days[days.len() - 1].clone());
    let rows = rows_for(&app, &person.id, &from, &to).await?;
    let grants: Vec<(String, i64)> = sqlx::query_as(
        "SELECT day, SUM(minutes) FROM grants WHERE person_id = ? AND day >= ? AND day <= ?
          GROUP BY day",
    )
    .bind(&person.id)
    .bind(&from)
    .bind(&to)
    .fetch_all(&app.db)
    .await?;
    let out: Vec<Value> = days
        .iter()
        .map(|d| {
            let mine: Vec<_> = rows.iter().filter(|r| &r.0 == d).collect();
            let used: i64 = mine.iter().map(|r| r.3).sum();
            let earned = grants.iter().find(|g| &g.0 == d).map_or(0, |g| g.1);
            let devices: Vec<Value> = mine
                .iter()
                .map(|r| json!({ "id": r.1, "name": r.2, "used_minutes": r.3 / 60 }))
                .collect();
            json!({ "day": d, "used_minutes": used / 60, "earned_minutes": earned,
                    "devices": devices })
        })
        .collect();
    Ok(Json(json!({ "days": out })))
}
