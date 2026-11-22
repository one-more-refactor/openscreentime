//! OS logins on a computer and whose they are — and the rule that matters
//! most here: **an admin login is never managed.**
//!
//! A login is managed when it points at a person. The agent says which
//! logins are admins (uid 0, or in sudo/wheel/adm/admin); the server also
//! refuses anything below uid 1000. Both are checked when a parent assigns a
//! login, again on every sync, and once more by a CHECK in the schema.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqliteConnection;

use crate::error::{ApiError, ApiResult};
use crate::extract::Parent;
use crate::state::AppState;
use crate::tokens::{new_id, random_hex};

/// The agent's description of one login.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Login {
    pub uid: u32,
    pub name: String,
    #[serde(default)]
    pub full_name: String,
    #[serde(default)]
    pub admin: bool,
}

/// The most logins one computer may report (a family laptop has a handful).
pub const MAX_LOGINS: usize = 200;

/// Can this login ever belong to a person?
pub fn manageable(uid: u32, admin: bool) -> bool {
    uid >= 1000 && !admin
}

fn short(s: &str) -> String {
    s.trim().chars().take(64).collect()
}

/// Refusal used wherever someone tries to manage an admin login.
pub fn admin_refused(name: &str) -> ApiError {
    ApiError::forbidden(
        "admin_login",
        format!("\"{name}\" is an admin login — admins are never managed"),
    )
}

/// Record the logins a computer reports. New ones start unmanaged. A login
/// that has become an admin loses its person in the same statement.
/// Logins that disappeared are kept (with their history) — an agent that
/// briefly reports nothing must not wipe a family's assignments.
pub async fn upsert(
    conn: &mut SqliteConnection,
    device_id: &str,
    logins: &[Login],
) -> ApiResult<()> {
    for l in logins.iter().take(MAX_LOGINS) {
        sqlx::query(
            "INSERT INTO logins (id, device_id, uid, name, full_name, admin, kid_token)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (device_id, uid) DO UPDATE SET
                 name = excluded.name,
                 full_name = excluded.full_name,
                 admin = excluded.admin,
                 person_id = CASE WHEN excluded.admin = 1 OR excluded.uid < 1000
                                  THEN NULL ELSE logins.person_id END",
        )
        .bind(new_id())
        .bind(device_id)
        .bind(l.uid)
        .bind(short(&l.name))
        .bind(short(&l.full_name))
        .bind(l.admin)
        .bind(random_hex(32))
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
pub struct LoginRow {
    pub id: String,
    pub device_id: String,
    pub uid: u32,
    pub name: String,
    pub full_name: String,
    pub admin: bool,
    pub person_id: Option<String>,
    pub locked: bool,
}

pub const LOGIN_COLS: &str = "id, device_id, uid, name, full_name, admin, person_id, locked";

impl LoginRow {
    /// The console's `DeviceUser`.
    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "device_id": self.device_id,
            "uid": self.uid,
            "os_username": self.name,
            "display_name": self.full_name,
            "admin": self.admin,
            "manageable": manageable(self.uid, self.admin),
            "account_id": self.person_id,
            "locked": self.locked,
        })
    }
}

#[derive(Deserialize)]
pub struct Assign {
    /// A person's id, or null for "not managed".
    account_id: Option<String>,
}

/// `POST /api/device-users/{id}/assign-account {account_id | null}`
pub async fn assign(
    State(app): State<AppState>,
    _p: Parent,
    Path(id): Path<String>,
    Json(req): Json<Assign>,
) -> ApiResult<Json<Value>> {
    let login: LoginRow = sqlx::query_as(&format!("SELECT {LOGIN_COLS} FROM logins WHERE id = ?"))
        .bind(&id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(|| ApiError::not_found("no such login"))?;
    if let Some(person) = &req.account_id {
        if !manageable(login.uid, login.admin) {
            return Err(admin_refused(&login.name));
        }
        crate::people::get(&app.db, person).await?;
    }
    sqlx::query("UPDATE logins SET person_id = ? WHERE id = ?")
        .bind(&req.account_id)
        .bind(&id)
        .execute(&app.db)
        .await?;
    let login: LoginRow = sqlx::query_as(&format!("SELECT {LOGIN_COLS} FROM logins WHERE id = ?"))
        .bind(&id)
        .fetch_one(&app.db)
        .await?;
    Ok(Json(json!({ "device_user": login.json() })))
}
