//! A person's day: which day it is for them, what they used, what they were
//! given, and what the rules say about it.
//!
//! "Today" is always a computer's local day (the agent reports its UTC
//! offset). For a person, it is the day of the computer of theirs that synced
//! last. Usage totals and grants are filed under that day. This file asks the
//! rules question through `rules::time::evaluate` — the same function the
//! agent locks with — and never decides anything of its own.

use chrono::{DateTime, Duration, FixedOffset, Utc};
use rules::time::{evaluate, Day, Verdict};
use rules::Rules;
use serde_json::{json, Value};
use sqlx::{SqliteConnection, SqlitePool};

use crate::error::ApiResult;

/// No real time zone is further than 14 hours from UTC.
pub const MAX_OFFSET_MIN: i32 = 14 * 60;

pub fn tz(offset_min: i32) -> FixedOffset {
    let secs = offset_min.clamp(-MAX_OFFSET_MIN, MAX_OFFSET_MIN) * 60;
    FixedOffset::east_opt(secs).unwrap_or_else(|| FixedOffset::east_opt(0).unwrap())
}

/// `YYYY-MM-DD` of `at` on a clock `offset_min` east of UTC.
pub fn local_day(offset_min: i32, at: DateTime<Utc>) -> String {
    at.with_timezone(&tz(offset_min))
        .format("%Y-%m-%d")
        .to_string()
}

/// A person's day so far.
#[derive(Debug, Clone)]
pub struct Today {
    pub offset_min: i32,
    pub day: String,
    pub used_secs: i64,
    pub granted_secs: i64,
}

/// The UTC offset of the person's most recently seen computer (0 if none).
pub async fn person_offset(db: &SqlitePool, person_id: &str) -> ApiResult<i32> {
    let off: Option<i32> = sqlx::query_scalar(
        "SELECT d.utc_offset_min FROM devices d JOIN logins l ON l.device_id = d.id
          WHERE l.person_id = ? ORDER BY d.last_seen DESC LIMIT 1",
    )
    .bind(person_id)
    .fetch_optional(db)
    .await?;
    Ok(off.unwrap_or(0))
}

/// Seconds a person used on `day`, on every computer and login of theirs.
pub async fn used_secs(db: &SqlitePool, person_id: &str, day: &str) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(SUM(u.seconds), 0) FROM usage u
           JOIN logins l ON l.device_id = u.device_id AND l.uid = u.uid
          WHERE l.person_id = ? AND u.day = ?",
    )
    .bind(person_id)
    .bind(day)
    .fetch_one(db)
    .await?)
}

/// Seconds granted to a person for `day` (all sources).
pub async fn granted_secs(db: &SqlitePool, person_id: &str, day: &str) -> ApiResult<i64> {
    let minutes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(minutes), 0) FROM grants WHERE person_id = ? AND day = ?",
    )
    .bind(person_id)
    .bind(day)
    .fetch_one(db)
    .await?;
    Ok(minutes * 60)
}

pub async fn today(db: &SqlitePool, person_id: &str) -> ApiResult<Today> {
    let offset_min = person_offset(db, person_id).await?;
    let day = local_day(offset_min, Utc::now());
    Ok(Today {
        used_secs: used_secs(db, person_id, &day).await?,
        granted_secs: granted_secs(db, person_id, &day).await?,
        offset_min,
        day,
    })
}

/// Write "more time" into the history (the console's "earned today"); the
/// time itself is an override ([`more_time_until`]). Idempotent by `id`.
pub async fn grant(
    conn: &mut SqliteConnection,
    id: &str,
    person_id: &str,
    day: &str,
    minutes: i64,
    source: &str,
) -> ApiResult<bool> {
    let done = sqlx::query(
        "INSERT OR IGNORE INTO grants (id, person_id, day, minutes, source, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(person_id)
    .bind(day)
    .bind(minutes)
    .bind(source)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The rules verdict for this person right now, on their computer's clock.
pub fn verdict(
    rules: &Rules,
    paused: bool,
    override_until: Option<DateTime<Utc>>,
    today: &Today,
) -> Verdict<FixedOffset> {
    let tz = tz(today.offset_min);
    let now = Utc::now().with_timezone(&tz);
    let ov = override_until.map(|t| t.with_timezone(&tz));
    // Grants are history, not budget: "more time" already moved the
    // override (`more_time_until`); counting it again would give it twice.
    let day = Day {
        used_secs: today.used_secs.max(0) as u64,
        granted_secs: 0,
    };
    evaluate(rules, &now, day, ov.as_ref(), paused)
}

/// "More time" — every kind (a parent's "+N", an approved ask, an unlock
/// code) means **the next stop moves N minutes later**, whatever the stop is
/// (limit, bedtime, allowed hours). Returns the override end that does that:
/// from the next stop if they are allowed now, from now if they are stopped
/// (a pause is ignored here; it still beats any override). `None` when
/// nothing stops them in the next two days — nothing to extend.
pub async fn more_time_until(
    db: &SqlitePool,
    p: &crate::people::Person,
    minutes: i64,
) -> ApiResult<Option<DateTime<Utc>>> {
    let today = today(db, &p.id).await?;
    let v = verdict(&p.rules(), false, p.override_active(), &today);
    let base = match (v.allowed, v.stop_at) {
        (false, _) => Utc::now(),
        (true, Some(stop)) => stop.to_utc(),
        (true, None) => return Ok(None),
    };
    Ok(Some(base + Duration::minutes(minutes)))
}

/// Move a person's override to `until` unless it already runs longer.
pub async fn push_override(
    conn: &mut SqliteConnection,
    person_id: &str,
    until: DateTime<Utc>,
) -> ApiResult<()> {
    let current: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT override_until FROM people WHERE id = ?")
            .bind(person_id)
            .fetch_one(&mut *conn)
            .await?;
    if current.is_none_or(|c| c < until) {
        sqlx::query("UPDATE people SET override_until = ? WHERE id = ?")
            .bind(until)
            .bind(person_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Minutes until the screen stops, as the computer would show it: 0 when
/// stopped, `None` when nothing stops them within the next two days.
pub fn left_minutes(v: &Verdict<FixedOffset>) -> Option<u32> {
    if !v.allowed {
        return Some(0);
    }
    v.minutes_left
        .or_else(|| v.budget_left_secs.map(|s| s.div_ceil(60) as u32))
}

/// The verdict in the console's `RulesVerdict` shape.
pub fn verdict_json(
    v: &Verdict<FixedOffset>,
    override_until: Option<DateTime<Utc>>,
    today: &Today,
) -> Value {
    json!({
        "allowed": v.allowed,
        "reason": v.reason,
        "minutes_left": v.minutes_left,
        "stop_at": v.stop_at.map(|t| t.to_rfc3339()),
        "resume_at": v.resume_at.map(|t| t.to_rfc3339()),
        "budget_left_secs": v.budget_left_secs,
        "override_until": override_until.filter(|t| *t > Utc::now()),
        "utc_offset_secs": today.offset_min * 60,
    })
}

/// Minutes of a daily limit, `None` for no limit.
pub fn limit_minutes(rules: &Rules) -> Option<u32> {
    (rules.daily_limit_minutes > 0).then_some(rules.daily_limit_minutes)
}
