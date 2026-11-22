//! The kid's own page: `GET /api/kid` and `POST /api/kid/ask`.
//!
//! Called with the kid token the agent leaves on the kid's computer (one per
//! managed login, so an ask knows which computer it came from). That token
//! reads one person's day and asks for more time — nothing else: it is not a
//! session, so every parent route refuses it. A kid has one ask
//! waiting at a time; asking again returns the one already waiting.

use axum::extract::State;
use axum::Json;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::asks::{self, AskRow, ASK_COLS, MAX_MINUTES};
use crate::day;
use crate::error::{ApiError, ApiResult};
use crate::extract::Kid;
use crate::people;
use crate::state::AppState;
use crate::tokens::new_id;

/// The newest ask still waiting (`pending`), or the newest answered in the
/// last 12 hours, so the page can say "yes!" for a while.
async fn latest(app: &AppState, person_id: &str, pending: bool) -> ApiResult<Option<AskRow>> {
    let since = match pending {
        true => chrono::DateTime::UNIX_EPOCH,
        false => Utc::now() - Duration::hours(12),
    };
    Ok(sqlx::query_as(&format!(
        "SELECT {ASK_COLS} FROM asks
          WHERE person_id = ? AND (status = 'pending') = ? AND COALESCE(decided_at, created_at) > ?
          ORDER BY created_at DESC LIMIT 1"
    ))
    .bind(person_id)
    .bind(pending)
    .bind(since)
    .fetch_optional(&app.db)
    .await?)
}

/// `GET /api/kid` — name, time used and left, why it stops, what is blocked,
/// and the ask waiting on a parent (if any).
pub async fn me(State(app): State<AppState>, kid: Kid) -> ApiResult<Json<Value>> {
    let p = people::get(&app.db, &kid.person_id).await?;
    let rules = p.rules();
    let today = day::today(&app.db, &p.id).await?;
    let v = day::verdict(&rules, p.paused, p.override_active(), &today);

    let pending = latest(&app, &p.id, true).await?.map(|a| {
        json!({ "id": a.id, "minutes": a.minutes, "note": a.note, "created_at": a.created_at,
                "approve_url": asks::approve_url(&app.settings, &a.id) })
    });
    let last_answer = latest(&app, &p.id, false).await?.map(|a| {
        json!({ "id": a.id, "status": a.status, "minutes": a.granted_minutes.unwrap_or(0),
                "decided_at": a.decided_at })
    });
    let apps: Vec<&str> = rules
        .blocked_app_defs()
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    let categories: Vec<&str> = rules
        .blocked_categories
        .iter()
        .filter_map(|id| rules::catalog::category(id))
        .map(|c| c.name.as_str())
        .collect();
    let app_limits: Vec<Value> = rules
        .app_limits
        .iter()
        .map(|(id, m)| {
            let name = rules::catalog::app(id).map_or(id.as_str(), |a| a.name.as_str());
            json!({ "app": id, "name": name, "minutes": m })
        })
        .collect();

    Ok(Json(json!({
        "name": p.name,
        "avatar": p.avatar,
        "used_minutes": today.used_secs / 60,
        "granted_minutes": today.granted_secs / 60,
        "limit_minutes": day::limit_minutes(&rules),
        "budget_left_minutes": v.budget_left_secs.map(|s| s.div_ceil(60)),
        "minutes_left": day::left_minutes(&v),
        "allowed": v.allowed,
        "reason": v.reason,
        "stop_at": v.stop_at.map(|t| t.to_rfc3339()),
        "resume_at": v.resume_at.map(|t| t.to_rfc3339()),
        "paused": p.paused,
        "override_until": p.override_active(),
        "utc_offset_secs": today.offset_min * 60,
        "blocked": { "sites": rules.blocked_sites, "apps": apps, "categories": categories },
        "app_limits": app_limits,
        "pending_ask": pending,
        "last_answer": last_answer,
    })))
}

#[derive(Deserialize)]
pub struct Ask {
    minutes: i64,
    #[serde(default)]
    note: String,
}

/// `POST /api/kid/ask {minutes, note}` → `{id, approve_url}`; the page shows
/// the URL as a QR code for a parent's phone.
pub async fn ask(
    State(app): State<AppState>,
    kid: Kid,
    Json(req): Json<Ask>,
) -> ApiResult<Json<Value>> {
    if !(1..=MAX_MINUTES).contains(&req.minutes) {
        return Err(ApiError::bad("between 1 and 240 minutes"));
    }
    let id = match latest(&app, &kid.person_id, true).await? {
        Some(waiting) => waiting.id,
        None => {
            let id = new_id();
            let mut conn = app.db.acquire().await?;
            asks::file(
                &mut conn,
                &id,
                &kid.person_id,
                Some(&kid.device_id),
                req.minutes,
                &req.note,
            )
            .await?;
            id
        }
    };
    Ok(Json(
        json!({ "id": id, "approve_url": asks::approve_url(&app.settings, &id) }),
    ))
}
