//! Passkey ceremonies (WebAuthn via `webauthn-rs`): create the household,
//! accept an invite, sign in, and add or remove a passkey.
//!
//! Every ceremony is two calls — `start` hands the browser a challenge,
//! `finish` checks its answer — tied together by a short-lived cookie.
//! Passkeys are discoverable, so signing in needs no name first. Registration
//! is open exactly twice: on a server with no parent (with the setup code),
//! and with an unused invite link. Never otherwise.

use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use serde_json::{json, Value};
use webauthn_rs::prelude::{
    CreationChallengeResponse, DiscoverableKey, Passkey, PublicKeyCredential,
    RegisterPublicKeyCredential,
};

use super::{recovery, session};
use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::state::{AppState, Ceremony, CeremonyKind};
use crate::tokens::{new_id, random_hex, same, sha256_hex, unix_now};

const CEREMONY_COOKIE: &str = "ost_ceremony";
const CEREMONY_TTL: Duration = Duration::from_secs(300);

fn webauthn_err(e: impl std::fmt::Display) -> ApiError {
    ApiError::bad(format!("passkey: {e}"))
}

/// Park a ceremony until its `finish` call; returns the cookie that finds it.
fn stash(app: &AppState, jar: CookieJar, kind: CeremonyKind) -> CookieJar {
    let key = random_hex(16);
    let mut all = app.ceremonies.lock().unwrap_or_else(|p| p.into_inner());
    all.retain(|_, c| c.started.elapsed() < CEREMONY_TTL);
    all.insert(
        key.clone(),
        Ceremony {
            started: Instant::now(),
            kind,
        },
    );
    jar.add(session::cookie(app, CEREMONY_COOKIE, key))
}

/// Take (once) the ceremony this browser started.
fn take(app: &AppState, jar: &CookieJar) -> ApiResult<CeremonyKind> {
    let key = jar
        .get(CEREMONY_COOKIE)
        .map(|c| c.value().to_string())
        .ok_or_else(|| ApiError::bad("no passkey step in progress"))?;
    let mut all = app.ceremonies.lock().unwrap_or_else(|p| p.into_inner());
    all.remove(&key)
        .filter(|c| c.started.elapsed() < CEREMONY_TTL)
        .map(|c| c.kind)
        .ok_or_else(|| ApiError::bad("that took too long — try again"))
}

/// webauthn-rs doesn't ask for a discoverable credential by default; "sign
/// in with a passkey" with no name first needs one.
fn discoverable(ccr: CreationChallengeResponse) -> Value {
    let mut v = serde_json::to_value(ccr).unwrap_or_default();
    if let Some(sel) = v.pointer_mut("/publicKey/authenticatorSelection") {
        sel["residentKey"] = json!("required");
        sel["requireResidentKey"] = json!(true);
    }
    v
}

async fn store_passkey(
    conn: &mut sqlx::SqliteConnection,
    parent_id: &str,
    pk: &Passkey,
) -> ApiResult<()> {
    let json = serde_json::to_string(pk).map_err(ApiError::internal)?;
    sqlx::query(
        "INSERT INTO passkeys (id, parent_id, credential_id, passkey, nickname, created_at)
         VALUES (?, ?, ?, ?, 'passkey', ?)",
    )
    .bind(new_id())
    .bind(parent_id)
    .bind(pk.cred_id().as_ref())
    .bind(json)
    .bind(chrono::Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---- Create the household / accept an invite -------------------------------

#[derive(Deserialize)]
pub struct RegisterStart {
    #[serde(default)]
    name: String,
    /// First run: the code from the setup link.
    #[serde(default)]
    setup_token: Option<String>,
    /// A second parent: the token from the invite link.
    #[serde(default)]
    invite: Option<String>,
}

/// `POST /api/auth/register/start`
pub async fn register_start(
    State(app): State<AppState>,
    jar: CookieJar,
    Json(req): Json<RegisterStart>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let name = req.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad("what's your name?"));
    }
    let invite_hash = match req.invite.as_deref() {
        Some(invite) => {
            let hash = sha256_hex(invite.trim());
            let ok: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM invites WHERE token_hash = ? AND expires_at > ?")
                    .bind(&hash)
                    .bind(unix_now())
                    .fetch_optional(&app.db)
                    .await?;
            ok.ok_or_else(|| ApiError::gone("that invite link was used or has expired"))?;
            Some(hash)
        }
        None => {
            first_run_open(&app).await?;
            if !same(
                req.setup_token.as_deref().unwrap_or("").trim(),
                &app.bootstrap_token,
            ) {
                return Err(ApiError::unauthorized(
                    "open the setup link from the server's log (or OST_BOOTSTRAP_TOKEN)",
                ));
            }
            None
        }
    };

    let parent_id = uuid::Uuid::new_v4();
    let (ccr, reg) = app
        .webauthn
        .start_passkey_registration(parent_id, &name, &name, None)
        .map_err(webauthn_err)?;
    let kind = CeremonyKind::NewParent {
        parent_id,
        name,
        invite_hash,
        reg,
    };
    Ok((stash(&app, jar, kind), Json(discoverable(ccr))))
}

async fn first_run_open(app: &AppState) -> ApiResult<()> {
    let parents: i64 = sqlx::query_scalar("SELECT count(*) FROM parents")
        .fetch_one(&app.db)
        .await?;
    if parents > 0 {
        return Err(ApiError::forbidden(
            "registration_closed",
            "this server already has a household — sign in instead",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Credential<T> {
    credential: T,
}

/// `POST /api/auth/register/finish` → the new parent, signed in, and their
/// recovery codes (shown this once).
pub async fn register_finish(
    State(app): State<AppState>,
    jar: CookieJar,
    Json(req): Json<Credential<RegisterPublicKeyCredential>>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let CeremonyKind::NewParent {
        parent_id,
        name,
        invite_hash,
        reg,
    } = take(&app, &jar)?
    else {
        return Err(ApiError::bad("no registration in progress"));
    };
    let pk = app
        .webauthn
        .finish_passkey_registration(&req.credential, &reg)
        .map_err(webauthn_err)?;
    let parent_id = parent_id.to_string();

    let mut tx = app.db.begin().await?;
    // Checked again inside the transaction: start and finish aren't atomic,
    // and two browsers may race for the first account or the same invite.
    match &invite_hash {
        Some(hash) => {
            let used = sqlx::query("DELETE FROM invites WHERE token_hash = ? AND expires_at > ?")
                .bind(hash)
                .bind(unix_now())
                .execute(&mut *tx)
                .await?;
            if used.rows_affected() != 1 {
                return Err(ApiError::gone("that invite link was used or has expired"));
            }
        }
        None => {
            let parents: i64 = sqlx::query_scalar("SELECT count(*) FROM parents")
                .fetch_one(&mut *tx)
                .await?;
            if parents > 0 {
                return Err(ApiError::forbidden(
                    "registration_closed",
                    "this server already has a household — sign in instead",
                ));
            }
        }
    }
    sqlx::query("INSERT INTO parents (id, name, created_at) VALUES (?, ?, ?)")
        .bind(&parent_id)
        .bind(&name)
        .bind(chrono::Utc::now())
        .execute(&mut *tx)
        .await?;
    store_passkey(&mut tx, &parent_id, &pk).await?;
    let codes = recovery::issue(&mut tx, &parent_id).await?;
    let cookie = session::start(&app, &mut tx, &parent_id).await?;
    let account = session::account_json(&mut tx, &parent_id).await?;
    tx.commit().await?;

    let jar = jar
        .remove(session::cookie(&app, CEREMONY_COOKIE, String::new()))
        .add(cookie);
    Ok((
        jar,
        Json(json!({ "account": account, "recovery_codes": codes })),
    ))
}

// ---- Sign in -----------------------------------------------------------------

/// `POST /api/auth/login/start` — no name: the passkey says whose it is.
pub async fn login_start(
    State(app): State<AppState>,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (mut rcr, auth) = app
        .webauthn
        .start_discoverable_authentication()
        .map_err(webauthn_err)?;
    // webauthn-rs marks this for autofill UI; the console uses a button.
    rcr.mediation = None;
    let body = serde_json::to_value(rcr).map_err(ApiError::internal)?;
    Ok((stash(&app, jar, CeremonyKind::SignIn(auth)), Json(body)))
}

/// `POST /api/auth/login/finish`
pub async fn login_finish(
    State(app): State<AppState>,
    jar: CookieJar,
    Json(req): Json<Credential<PublicKeyCredential>>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let CeremonyKind::SignIn(state) = take(&app, &jar)? else {
        return Err(ApiError::bad("no sign-in in progress"));
    };
    let unknown = || ApiError::unauthorized("that passkey isn't registered here");
    let (_, cred_id) = app
        .webauthn
        .identify_discoverable_authentication(&req.credential)
        .map_err(|_| unknown())?;
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT id, parent_id, passkey FROM passkeys WHERE credential_id = ?")
            .bind(cred_id)
            .fetch_optional(&app.db)
            .await?;
    let (pk_id, parent_id, stored) = row.ok_or_else(unknown)?;
    let mut pk: Passkey = serde_json::from_str(&stored).map_err(ApiError::internal)?;
    let result = app
        .webauthn
        .finish_discoverable_authentication(&req.credential, state, &[DiscoverableKey::from(&pk)])
        .map_err(|e| ApiError::unauthorized(format!("passkey: {e}")))?;

    // Keep the signature counter current (it is how a cloned key shows).
    pk.update_credential(&result);
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE passkeys SET passkey = ?, last_used_at = ? WHERE id = ?")
        .bind(serde_json::to_string(&pk).map_err(ApiError::internal)?)
        .bind(chrono::Utc::now())
        .bind(&pk_id)
        .execute(&mut *tx)
        .await?;
    let cookie = session::start(&app, &mut tx, &parent_id).await?;
    let account = session::account_json(&mut tx, &parent_id).await?;
    tx.commit().await?;
    let jar = jar
        .remove(session::cookie(&app, CEREMONY_COOKIE, String::new()))
        .add(cookie);
    Ok((jar, Json(json!({ "account": account }))))
}

// ---- Your passkeys (signed in) -----------------------------------------------

/// `GET /api/me/passkeys`
pub async fn list(State(app): State<AppState>, parent: Parent) -> ApiResult<Json<Value>> {
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, nickname, created_at, last_used_at FROM passkeys
          WHERE parent_id = ? ORDER BY created_at",
    )
    .bind(&parent.id)
    .fetch_all(&app.db)
    .await?;
    let passkeys: Vec<Value> = rows
        .into_iter()
        .map(|(id, nickname, created_at, last_used_at)| {
            json!({ "id": id, "nickname": nickname, "created_at": created_at,
                    "last_used_at": last_used_at })
        })
        .collect();
    Ok(Json(json!({ "passkeys": passkeys })))
}

/// `POST /api/me/passkeys/new/start` — also how a parent who signed in with
/// a recovery code gets a passkey again.
pub async fn add_start(
    State(app): State<AppState>,
    parent: Parent,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let uuid = uuid::Uuid::parse_str(&parent.id).map_err(ApiError::internal)?;
    let (ccr, reg) = app
        .webauthn
        .start_passkey_registration(uuid, &parent.name, &parent.name, None)
        .map_err(webauthn_err)?;
    let kind = CeremonyKind::AddPasskey {
        parent_id: parent.id,
        reg,
    };
    Ok((stash(&app, jar, kind), Json(discoverable(ccr))))
}

/// `POST /api/me/passkeys/new/finish`
pub async fn add_finish(
    State(app): State<AppState>,
    parent: Parent,
    jar: CookieJar,
    Json(req): Json<Credential<RegisterPublicKeyCredential>>,
) -> ApiResult<(CookieJar, StatusCode)> {
    let CeremonyKind::AddPasskey { parent_id, reg } = take(&app, &jar)? else {
        return Err(ApiError::bad("no new passkey in progress"));
    };
    // The ceremony must belong to the session finishing it.
    if parent_id != parent.id {
        return Err(ApiError::bad("no new passkey in progress"));
    }
    let pk = app
        .webauthn
        .finish_passkey_registration(&req.credential, &reg)
        .map_err(webauthn_err)?;
    let mut conn = app.db.acquire().await?;
    store_passkey(&mut conn, &parent.id, &pk).await?;
    let jar = jar.remove(session::cookie(&app, CEREMONY_COOKIE, String::new()));
    Ok((jar, StatusCode::NO_CONTENT))
}

/// `DELETE /api/me/passkeys/{id}` — never your last one: that would leave
/// only the recovery codes between you and your household.
pub async fn delete(
    State(app): State<AppState>,
    parent: Parent,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM passkeys WHERE parent_id = ?")
        .bind(&parent.id)
        .fetch_one(&app.db)
        .await?;
    if count <= 1 {
        return Err(ApiError::conflict(
            "add another passkey before removing this one",
        ));
    }
    let done = sqlx::query("DELETE FROM passkeys WHERE id = ? AND parent_id = ?")
        .bind(&id)
        .bind(&parent.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::not_found("no such passkey"));
    }
    Ok(StatusCode::NO_CONTENT)
}
