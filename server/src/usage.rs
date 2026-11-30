//! Screen time per computer, per login, per day — and the two ways the
//! console reads it: "where the time went" (a day or a run of days: by app,
//! site, hour and computer) and the history (a few weeks, by day).
//!
//! The agent sends **totals so far** for each day; storing one replaces the
//! row, so a re-sent sync changes nothing. Kept per day: seconds per app (a
//! catalog id, or the name the app's launcher has), per site (a host name
//! from the browser's history — never an address or a title) and per hour.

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
/// The most apps or sites kept per row, and listed in an answer.
const MAX_NAMES: usize = 200;
const TOP: usize = 50;

#[derive(Debug, Deserialize)]
pub struct UsageRow {
    pub uid: u32,
    pub day: String,
    pub seconds: i64,
    #[serde(default)]
    pub apps: BTreeMap<String, i64>,
    #[serde(default)]
    pub sites: BTreeMap<String, i64>,
    #[serde(default)]
    pub hours: Vec<i64>,
}

/// An app outside the catalog goes by its launcher's name: short, printable.
fn app_name(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 48 && !s.chars().any(char::is_control)
}

/// The entries of a `{name: seconds}` map worth keeping, as JSON.
fn kept(map: &BTreeMap<String, i64>, ok: impl Fn(&str) -> bool) -> ApiResult<String> {
    let kept: BTreeMap<&str, i64> = map
        .iter()
        .filter(|(name, _)| ok(name))
        .take(MAX_NAMES)
        .map(|(name, s)| (name.as_str(), (*s).clamp(0, DAY_SECS)))
        .collect();
    serde_json::to_string(&kept).map_err(ApiError::internal)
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
        let hours: Vec<i64> = match r.hours.len() {
            24 => r.hours.iter().map(|s| (*s).clamp(0, 3600)).collect(),
            _ => vec![],
        };
        sqlx::query(
            "INSERT INTO usage (device_id, uid, day, seconds, apps, sites, hours)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (device_id, uid, day) DO UPDATE SET
                 seconds = excluded.seconds, apps = excluded.apps,
                 sites = excluded.sites, hours = excluded.hours",
        )
        .bind(device_id)
        .bind(r.uid)
        .bind(day.format("%Y-%m-%d").to_string())
        .bind(r.seconds.clamp(0, DAY_SECS))
        .bind(kept(&r.apps, app_name)?)
        .bind(kept(&r.sites, rules::is_domain)?)
        .bind(serde_json::to_string(&hours).map_err(ApiError::internal)?)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// One usage row, with the computer's name.
#[derive(sqlx::FromRow)]
struct Row {
    day: String,
    device_id: String,
    name: String,
    seconds: i64,
    apps: String,
    sites: String,
    hours: String,
}

/// One person's usage rows in a day range.
async fn rows_for(app: &AppState, person_id: &str, from: &str, to: &str) -> ApiResult<Vec<Row>> {
    Ok(sqlx::query_as(
        "SELECT u.day, u.device_id, d.name, u.seconds, u.apps, u.sites, u.hours FROM usage u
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
    #[serde(default)]
    days: Option<i64>,
}

/// Add a row's `{name: seconds}` JSON into the totals.
fn add(totals: &mut BTreeMap<String, i64>, json: &str) {
    let map: BTreeMap<String, i64> = serde_json::from_str(json).unwrap_or_default();
    for (name, secs) in map {
        *totals.entry(name).or_default() += secs;
    }
}

/// The biggest [`TOP`] of the totals, as `[{key, seconds}]`.
fn top(totals: BTreeMap<String, i64>) -> Vec<Value> {
    let mut all: Vec<(String, i64)> = totals.into_iter().filter(|t| t.1 > 0).collect();
    all.sort_by_key(|t| std::cmp::Reverse(t.1));
    all.truncate(TOP);
    let entry = |(key, seconds)| json!({ "key": key, "seconds": seconds });
    all.into_iter().map(entry).collect()
}

/// `GET /api/usage/where?account_id=…[&day=YYYY-MM-DD][&days=N]` — where the
/// time went on one day (today on the person's clock by default), or over
/// the `days` days that end with it: seconds per app, site, hour of the day
/// and computer.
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
    let last = NaiveDate::parse_from_str(&day, "%Y-%m-%d")
        .map_err(|_| ApiError::bad("day is YYYY-MM-DD"))?;
    let n = q.days.unwrap_or(1).clamp(1, MAX_AGE_DAYS);
    let from = (last - Duration::days(n - 1))
        .format("%Y-%m-%d")
        .to_string();

    let (mut apps, mut sites) = (BTreeMap::new(), BTreeMap::new());
    let mut devices: BTreeMap<String, (String, i64)> = BTreeMap::new();
    let (mut hours, mut total) = ([0i64; 24], 0);
    for r in rows_for(&app, &person.id, &from, &day).await? {
        add(&mut apps, &r.apps);
        add(&mut sites, &r.sites);
        let by_hour: Vec<i64> = serde_json::from_str(&r.hours).unwrap_or_default();
        for (sum, secs) in hours.iter_mut().zip(by_hour) {
            *sum += secs;
        }
        total += r.seconds;
        devices.entry(r.device_id).or_insert((r.name, 0)).1 += r.seconds;
    }
    let devices: Vec<Value> = devices
        .into_iter()
        .map(|(id, (name, seconds))| json!({ "id": id, "name": name, "seconds": seconds }))
        .collect();
    Ok(Json(json!({
        "day": day, "from": from, "seconds": total,
        "apps": top(apps), "sites": top(sites), "hours": hours, "devices": devices,
    })))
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
            let mine: Vec<_> = rows.iter().filter(|r| &r.day == d).collect();
            let used: i64 = mine.iter().map(|r| r.seconds).sum();
            let earned = grants.iter().find(|g| &g.0 == d).map_or(0, |g| g.1);
            let devices: Vec<Value> = mine
                .iter()
                .map(|r| json!({ "id": r.device_id, "name": r.name, "used_minutes": r.seconds / 60 }))
                .collect();
            json!({ "day": d, "used_minutes": used / 60, "earned_minutes": earned,
                    "devices": devices })
        })
        .collect();
    Ok(Json(json!({ "days": out })))
}
