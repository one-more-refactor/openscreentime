//! Pairing a computer — no tokens to copy.
//!
//! 1. `sudo ost pair` → `POST /agent/pair {hostname, logins}` → a code, a
//!    secret only that agent knows, and the console URL to open.
//! 2. A signed-in parent opens `/pair/CODE`, names the computer and says
//!    whose each login is: `GET` + `POST /api/pair/{code}`. Admin logins are
//!    refused here (`logins.rs`).
//! 3. The agent polls `GET /agent/pair/{code}` with `X-Pair-Secret` until it
//!    gets its device token — exactly once; then the code is dead.
//!
//! Codes expire 15 minutes after they are made, or after they are claimed.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::devices;
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::logins::{self, admin_refused, manageable, Login, MAX_LOGINS};
use crate::state::AppState;
use crate::tokens::{human_code, new_id, random_hex, same, sha256_hex, unix_now};
use crate::totp;

pub const CODE_TTL_SECS: i64 = 15 * 60;

#[derive(sqlx::FromRow)]
struct Pairing {
    code: String,
    secret_hash: String,
    hostname: String,
    logins: String,
    expires_at: i64,
    device_id: Option<String>,
    token: Option<String>,
}

impl Pairing {
    fn logins(&self) -> Vec<Login> {
        serde_json::from_str(&self.logins).unwrap_or_default()
    }
    fn expired(&self) -> bool {
        self.expires_at <= unix_now()
    }
}

async fn find(db: &sqlx::SqlitePool, code: &str) -> ApiResult<Pairing> {
    sqlx::query_as(
        "SELECT code, secret_hash, hostname, logins, expires_at, device_id, token
           FROM pairings WHERE code = ?",
    )
    .bind(code.trim().to_ascii_uppercase())
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found("no such pairing code — run `sudo ost pair` again"))
}

fn expired() -> ApiError {
    ApiError::gone("this pairing code has expired — run `sudo ost pair` again")
}

#[derive(Deserialize)]
pub struct PairStart {
    hostname: String,
    #[serde(default)]
    logins: Vec<Login>,
}

/// `POST /agent/pair` (public, rate-limited) → `{code, secret, url}`.
pub async fn start(
    State(app): State<AppState>,
    Json(req): Json<PairStart>,
) -> ApiResult<Json<Value>> {
    let hostname: String = req.hostname.trim().chars().take(64).collect();
    if hostname.is_empty() {
        return Err(ApiError::bad("hostname is required"));
    }
    let logins: Vec<Login> = req.logins.into_iter().take(MAX_LOGINS).collect();
    sqlx::query("DELETE FROM pairings WHERE expires_at <= ?")
        .bind(unix_now())
        .execute(&app.db)
        .await?;
    let code = human_code(8);
    let secret = random_hex(32);
    sqlx::query(
        "INSERT INTO pairings (code, secret_hash, hostname, logins, expires_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&code)
    .bind(sha256_hex(&secret))
    .bind(&hostname)
    .bind(serde_json::to_string(&logins).map_err(ApiError::internal)?)
    .bind(unix_now() + CODE_TTL_SECS)
    .execute(&app.db)
    .await?;
    Ok(Json(json!({
        "url": app.settings.link(&format!("/pair/{code}")),
        "code": code,
        "secret": secret,
        "expires_in_secs": CODE_TTL_SECS,
    })))
}

/// `GET /agent/pair/{code}` with `X-Pair-Secret` (public, rate-limited):
/// `202` while waiting, `200 {device_id, token}` once claimed (and never
/// again), `410` when expired.
pub async fn poll(
    State(app): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let p = find(&app.db, &code).await?;
    let given = headers
        .get("x-pair-secret")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !same(&sha256_hex(given.trim()), &p.secret_hash) {
        return Err(ApiError::unauthorized("wrong pairing secret"));
    }
    if p.expired() {
        sqlx::query("DELETE FROM pairings WHERE code = ?")
            .bind(&p.code)
            .execute(&app.db)
            .await?;
        return Err(expired());
    }
    match (p.device_id, p.token) {
        (Some(device_id), Some(token)) => {
            // Deleting the row is what makes the token one-time; if two polls
            // race, only the one whose delete took effect hands it out.
            let gone = sqlx::query("DELETE FROM pairings WHERE code = ? AND token IS NOT NULL")
                .bind(&p.code)
                .execute(&app.db)
                .await?;
            if gone.rows_affected() != 1 {
                return Err(ApiError::not_found("already picked up"));
            }
            Ok((
                StatusCode::OK,
                Json(json!({ "device_id": device_id, "token": token })),
            ))
        }
        _ => Ok((StatusCode::ACCEPTED, Json(json!({ "status": "waiting" })))),
    }
}

/// `GET /api/pair/{code}` — what the pair page shows: the computer and its
/// logins, admins marked as not manageable.
pub async fn show(
    State(app): State<AppState>,
    _p: Parent,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let p = find(&app.db, &code).await?;
    if p.expired() {
        return Err(expired());
    }
    let logins: Vec<Value> = p
        .logins()
        .iter()
        .map(|l| {
            json!({ "uid": l.uid, "name": l.name, "full_name": l.full_name,
                    "admin": l.admin, "manageable": manageable(l.uid, l.admin) })
        })
        .collect();
    Ok(Json(json!({
        "code": p.code,
        "hostname": p.hostname,
        "logins": logins,
        "claimed": p.device_id.is_some(),
        "expires_at": chrono::DateTime::from_timestamp(p.expires_at, 0),
    })))
}

#[derive(Deserialize)]
pub struct Claim {
    #[serde(default)]
    name: String,
    #[serde(default)]
    logins: Vec<Assignment>,
}

#[derive(Deserialize)]
pub struct Assignment {
    uid: u32,
    person_id: Option<String>,
}

/// `POST /api/pair/{code} {name, logins: [{uid, person_id | null}]}` — the
/// parent claims the computer. Logins left out are not managed.
pub async fn claim(
    State(app): State<AppState>,
    _p: Parent,
    Path(code): Path<String>,
    Json(req): Json<Claim>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let p = find(&app.db, &code).await?;
    if p.device_id.is_some() {
        return Err(ApiError::conflict("this computer was already claimed"));
    }
    if p.expired() {
        return Err(expired());
    }
    let reported = p.logins();
    for a in &req.logins {
        let Some(l) = reported.iter().find(|l| l.uid == a.uid) else {
            return Err(ApiError::bad(format!(
                "this computer has no login {}",
                a.uid
            )));
        };
        if let Some(person) = &a.person_id {
            if !manageable(l.uid, l.admin) {
                return Err(admin_refused(&l.name));
            }
            crate::people::get(&app.db, person).await?;
        }
    }
    let name: String = match req.name.trim() {
        "" => p.hostname.clone(),
        n => n.chars().take(64).collect(),
    };

    let device_id = new_id();
    let token = random_hex(32);
    let mut tx = app.db.begin().await?;
    // Claimed once: the UPDATE only matches an unclaimed row, inside the
    // same transaction as the device it creates.
    let won = sqlx::query(
        "UPDATE pairings SET device_id = ?, token = ?, expires_at = ?
          WHERE code = ? AND device_id IS NULL",
    )
    .bind(&device_id)
    .bind(&token)
    .bind(unix_now() + CODE_TTL_SECS)
    .bind(&p.code)
    .execute(&mut *tx)
    .await?;
    if won.rows_affected() != 1 {
        return Err(ApiError::conflict("this computer was already claimed"));
    }
    sqlx::query(
        "INSERT INTO devices (id, name, hostname, token_hash, unlock_secret, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&device_id)
    .bind(&name)
    .bind(&p.hostname)
    .bind(sha256_hex(&token))
    .bind(totp::new_secret())
    .bind(chrono::Utc::now())
    .execute(&mut *tx)
    .await?;
    logins::upsert(&mut tx, &device_id, &reported).await?;
    for a in req.logins.iter().filter(|a| a.person_id.is_some()) {
        sqlx::query("UPDATE logins SET person_id = ? WHERE device_id = ? AND uid = ?")
            .bind(&a.person_id)
            .bind(&device_id)
            .bind(a.uid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    let d = devices::get(&app.db, &device_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "device": devices::device_json(&app.db, &d).await? })),
    ))
}
