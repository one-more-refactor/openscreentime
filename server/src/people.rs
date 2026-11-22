//! The kids ("members" in the console): their names, their `Rules`, and the
//! three things a parent does in the moment — pause, override, give time.
//!
//! A person is not an OS login: logins on computers point at a person
//! (`logins.rs`), and each managed login carries the kid token for that
//! person's own page on that computer. Rules are validated with `Rules::validate` before they are saved;
//! a document that fails never reaches a computer.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use rules::Rules;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::day;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::state::AppState;
use crate::tokens::new_id;

#[derive(sqlx::FromRow, Debug, Clone)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub rules: String,
    pub paused: bool,
    pub override_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

const COLS: &str = "id, name, avatar, rules, paused, override_until, created_at";

impl Person {
    /// The stored document. It was validated on save; if it somehow doesn't
    /// parse, `{}` (no limits) is the answer that can't lock anyone out.
    pub fn rules(&self) -> Rules {
        serde_json::from_str(&self.rules).unwrap_or_else(|e| {
            tracing::warn!("rules of {} don't parse ({e}); using no limits", self.id);
            Rules::default()
        })
    }

    /// An override only counts while it is in the future.
    pub fn override_active(&self) -> Option<DateTime<Utc>> {
        self.override_until.filter(|t| *t > Utc::now())
    }

    /// The console's `Member`.
    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "display_name": self.name,
            "avatar": self.avatar,
            "policy": self.rules(),
            "paused": self.paused,
            "override_until": self.override_active(),
            "created_at": self.created_at,
        })
    }
}

pub async fn get(db: &SqlitePool, id: &str) -> ApiResult<Person> {
    sqlx::query_as(&format!("SELECT {COLS} FROM people WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| ApiError::not_found("no such person"))
}

pub async fn all(db: &SqlitePool) -> ApiResult<Vec<Person>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {COLS} FROM people ORDER BY lower(name), created_at"
    ))
    .fetch_all(db)
    .await?)
}

fn clean_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad("a name, please (up to 64 characters)"));
    }
    Ok(name.to_string())
}

/// An emoji face or nothing; "" clears it.
fn clean_avatar(raw: Option<String>) -> ApiResult<Option<String>> {
    match raw.map(|a| a.trim().to_string()) {
        None => Ok(None),
        Some(a) if a.is_empty() => Ok(None),
        Some(a) if a.chars().count() <= 8 => Ok(Some(a)),
        Some(_) => Err(ApiError::bad("an avatar is one emoji")),
    }
}

/// `GET /api/members`
pub async fn list(State(app): State<AppState>, _p: Parent) -> ApiResult<Json<Value>> {
    let members: Vec<Value> = all(&app.db).await?.iter().map(Person::json).collect();
    Ok(Json(json!({ "members": members })))
}

#[derive(Deserialize)]
pub struct NewMember {
    display_name: String,
    #[serde(default)]
    avatar: Option<String>,
}

/// `POST /api/members` → a person with no limits (`{}`) until a parent sets
/// some.
pub async fn create(
    State(app): State<AppState>,
    _p: Parent,
    Json(req): Json<NewMember>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let id = new_id();
    sqlx::query(
        "INSERT INTO people (id, name, avatar, rules, created_at)
         VALUES (?, ?, ?, '{}', ?)",
    )
    .bind(&id)
    .bind(clean_name(&req.display_name)?)
    .bind(clean_avatar(req.avatar)?)
    .bind(Utc::now())
    .execute(&app.db)
    .await?;
    let p = get(&app.db, &id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "member": p.json() }))))
}

#[derive(Deserialize)]
pub struct MemberPatch {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    avatar: Option<String>,
}

/// `PATCH /api/members/{id}` — name and face.
pub async fn patch(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<MemberPatch>,
) -> ApiResult<Json<Value>> {
    let p = get(&app.db, &id).await?;
    let name = match req.display_name {
        Some(n) => clean_name(&n)?,
        None => p.name,
    };
    let avatar = match req.avatar {
        Some(a) => clean_avatar(Some(a))?,
        None => p.avatar,
    };
    sqlx::query("UPDATE people SET name = ?, avatar = ? WHERE id = ?")
        .bind(name)
        .bind(avatar)
        .bind(&id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "member": get(&app.db, &id).await?.json() })))
}

/// `DELETE /api/members/{id}` — their logins become unmanaged on the next
/// sync; their grants and asks go with them.
pub async fn delete(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let done = sqlx::query("DELETE FROM people WHERE id = ?")
        .bind(&id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::not_found("no such person"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SetPolicy {
    policy: Rules,
}

/// `PUT /api/members/{id}/policy {policy: Rules}` — the whole document.
pub async fn set_policy(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<SetPolicy>,
) -> ApiResult<Json<Value>> {
    req.policy.validate().map_err(ApiError::bad)?;
    get(&app.db, &id).await?;
    let doc = serde_json::to_string(&req.policy).map_err(ApiError::internal)?;
    sqlx::query("UPDATE people SET rules = ? WHERE id = ?")
        .bind(doc)
        .bind(&id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "member": get(&app.db, &id).await?.json() })))
}

#[derive(Deserialize)]
pub struct Pause {
    paused: bool,
}

/// `POST /api/members/{id}/pause {paused}` — stops every screen of theirs on
/// the next sync, whatever the rules say; `false` resumes.
pub async fn pause(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<Pause>,
) -> ApiResult<Json<Value>> {
    get(&app.db, &id).await?;
    sqlx::query("UPDATE people SET paused = ? WHERE id = ?")
        .bind(req.paused)
        .bind(&id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "member": get(&app.db, &id).await?.json() })))
}

#[derive(Deserialize)]
pub struct Override {
    /// RFC 3339, or null to end it.
    until: Option<DateTime<Utc>>,
}

/// `POST /api/members/{id}/override {until}` — "free until 18:00": beats the
/// limit, bedtime and allowed hours (not a pause). At most a week ahead.
pub async fn set_override(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<Override>,
) -> ApiResult<Json<Value>> {
    get(&app.db, &id).await?;
    let now = Utc::now();
    let until = match req.until {
        Some(t) if t <= now => None,
        Some(t) if t > now + Duration::days(7) => {
            return Err(ApiError::bad("an override can last a week at most"))
        }
        other => other,
    };
    sqlx::query("UPDATE people SET override_until = ? WHERE id = ?")
        .bind(until)
        .bind(&id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "member": get(&app.db, &id).await?.json() })))
}

#[derive(Deserialize)]
pub struct Grant {
    minutes: i64,
}

/// `POST /api/members/{id}/grant {minutes}` — more time (1–240): their next
/// stop moves that much later (`day::more_time_until`).
pub async fn grant(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<Grant>,
) -> ApiResult<Json<Value>> {
    if !(1..=240).contains(&req.minutes) {
        return Err(ApiError::bad("between 1 and 240 minutes"));
    }
    let p = get(&app.db, &id).await?;
    let today = day::today(&app.db, &p.id).await?;
    let until = day::more_time_until(&app.db, &p, req.minutes).await?;
    {
        let mut tx = app.db.begin().await?;
        let id = new_id();
        day::grant(&mut tx, &id, &p.id, &today.day, req.minutes, "parent").await?;
        if let Some(until) = until {
            day::push_override(&mut tx, &p.id, until).await?;
        }
        tx.commit().await?;
    }
    let granted = day::granted_secs(&app.db, &p.id, &today.day).await? / 60;
    let p = get(&app.db, &id).await?;
    Ok(Json(
        json!({ "member": p.json(), "granted_minutes_today": granted }),
    ))
}
