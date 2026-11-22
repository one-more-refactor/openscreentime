//! `GET /api/family` — the console's home screen in one request: every kid
//! with their day, every computer, the asks waiting, and the parents.
//!
//! A kid's day is the sum over all their computers and logins. "Time left"
//! and "why it stops" come from the same rules function the agent locks
//! with (`day.rs`), so the console and the computer agree.

use axum::extract::State;
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};

use crate::devices::DeviceRow;
use crate::error::ApiResult;
use crate::extract::Parent;
use crate::people::Person;
use crate::state::AppState;
use crate::{asks, day, devices, people};

/// One kid, the way the home screen and the person page show them.
async fn child_json(app: &AppState, p: &Person, asks: &[Value]) -> ApiResult<Value> {
    let rules = p.rules();
    let today = day::today(&app.db, &p.id).await?;
    let v = day::verdict(&rules, p.paused, p.override_active(), &today);

    // Their computers, and whether any of their logins there is locked now.
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT device_id, locked FROM logins WHERE person_id = ? ORDER BY device_id",
    )
    .bind(&p.id)
    .fetch_all(&app.db)
    .await?;
    let mut ids: Vec<&String> = rows.iter().map(|(id, _)| id).collect();
    ids.dedup(); // sorted by device_id above
    let mut devs: Vec<Value> = Vec::new();
    for device_id in ids {
        let d: DeviceRow = devices::get(&app.db, device_id).await?;
        devs.push(json!({
            "id": d.id,
            "name": d.name,
            "status": if d.online() { "online" } else { "offline" },
            "locked": rows.iter().any(|(id, l)| id == device_id && *l),
        }));
    }
    let pending = asks
        .iter()
        .filter(|a| a["account_id"] == json!(p.id))
        .count();

    let mut c = p.json();
    c["key"] = json!(p.id);
    c["account_id"] = json!(p.id);
    c["name"] = json!(p.name);
    c["used_minutes"] = json!(today.used_secs / 60);
    c["earned_minutes"] = json!(today.granted_secs / 60);
    c["limit_minutes"] = json!(day::limit_minutes(&rules));
    c["left_minutes"] = json!(day::left_minutes(&v));
    c["rules"] = day::verdict_json(&v, p.override_until, &today);
    c["utc_offset_secs"] = json!(today.offset_min * 60);
    c["locked"] = json!(rows.iter().any(|(_, l)| *l));
    c["devices"] = json!(devs);
    c["pending_requests"] = json!(pending);
    c["managed"] = json!(true);
    Ok(c)
}

/// `GET /api/family`
pub async fn get(State(app): State<AppState>, _p: Parent) -> ApiResult<Json<Value>> {
    let requests = asks::pending_json(&app).await?;
    let mut children = Vec::new();
    for p in people::all(&app.db).await? {
        children.push(child_json(&app, &p, &requests).await?);
    }
    let parents: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM parents ORDER BY created_at")
            .fetch_all(&app.db)
            .await?;
    let parents: Vec<Value> = parents
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "display_name": name }))
        .collect();
    Ok(Json(json!({
        "children": children,
        "devices": devices::all_json(&app.db).await?,
        "requests": requests,
        "parents": parents,
        "server_time": Utc::now(),
    })))
}
