//! Every route, grouped by who may call it.
//!
//! - **public** — health, catalog, first-run state, the installer;
//! - **door** (public, rate-limited) — sign-in, registration, recovery, and
//!   the agent's pairing calls;
//! - **parent** — everything else under `/api/`, behind the `Parent`
//!   extractor (a session cookie) in each handler;
//! - **kid** — `/api/kid*`, behind the `Kid` extractor;
//! - **agent** — `/agent/sync`, behind the `Agent` extractor.
//!
//! Unknown `/api` and `/agent` paths are JSON 404s; everything else is the
//! console.

use axum::middleware::from_fn_with_state;
use axum::routing::{any, get, post};
use axum::Router;

use crate::auth::{invites, passkeys, recovery, session};
use crate::error::ApiError;
use crate::state::AppState;
use crate::{asks, devices, family, files, kid, logins, pairing, people, rate_limit, sync, usage};

pub fn router(app: AppState) -> Router {
    let public = Router::new()
        .route("/health", get(files::health))
        .route("/api/catalog", get(files::catalog))
        .route("/api/auth/config", get(session::config))
        .route("/api/auth/logout", post(session::logout))
        .route("/install.sh", get(files::install_sh))
        .route("/download/{file}", get(files::download));

    let auth_door = Router::new()
        .route("/api/auth/register/start", post(passkeys::register_start))
        .route("/api/auth/register/finish", post(passkeys::register_finish))
        .route("/api/auth/login/start", post(passkeys::login_start))
        .route("/api/auth/login/finish", post(passkeys::login_finish))
        .route("/api/auth/recover", post(recovery::recover))
        .route_layer(from_fn_with_state(app.clone(), rate_limit::auth));

    // The parent's claim is rate-limited with the agent's calls: all three
    // are keyed by a pairing code.
    let pair_door = Router::new()
        .route("/agent/pair", post(pairing::start))
        .route("/agent/pair/{code}", get(pairing::poll))
        .route("/api/pair/{code}", get(pairing::show).post(pairing::claim))
        .route_layer(from_fn_with_state(app.clone(), rate_limit::pair));

    let parent = Router::new()
        .route("/api/me", get(session::me))
        .route("/api/me/passkeys", get(passkeys::list))
        .route("/api/me/passkeys/new/start", post(passkeys::add_start))
        .route("/api/me/passkeys/new/finish", post(passkeys::add_finish))
        .route(
            "/api/me/passkeys/{id}",
            axum::routing::delete(passkeys::delete),
        )
        .route(
            "/api/me/recovery-codes",
            get(recovery::status).post(recovery::regenerate),
        )
        .route("/api/invites", post(invites::create))
        .route("/api/family", get(family::get))
        .route("/api/members", get(people::list).post(people::create))
        .route(
            "/api/members/{id}",
            axum::routing::patch(people::patch).delete(people::delete),
        )
        .route(
            "/api/members/{id}/policy",
            axum::routing::put(people::set_policy),
        )
        .route("/api/members/{id}/pause", post(people::pause))
        .route("/api/members/{id}/override", post(people::set_override))
        .route("/api/members/{id}/grant", post(people::grant))
        .route("/api/members/{id}/history", get(usage::history))
        .route("/api/usage/where", get(usage::where_time_went))
        .route("/api/devices", get(devices::list))
        .route(
            "/api/devices/{id}",
            axum::routing::patch(devices::patch).delete(devices::delete),
        )
        .route("/api/devices/{id}/unlock-code", get(devices::unlock_code))
        .route(
            "/api/devices/{id}/unlock-code/rotate",
            post(devices::rotate_unlock_code),
        )
        .route(
            "/api/device-users/{id}/assign-account",
            post(logins::assign),
        )
        .route("/api/asks", get(asks::list))
        .route("/api/asks/{id}", get(asks::show))
        .route("/api/asks/{id}/approve", post(asks::approve))
        .route("/api/asks/{id}/deny", post(asks::deny));

    let kid = Router::new()
        .route("/api/kid", get(kid::me))
        .route("/api/kid/ask", post(kid::ask));

    let agent = Router::new().route("/agent/sync", post(sync::sync));

    let not_found = || async { ApiError::not_found("no such endpoint") };
    let api = public
        .merge(auth_door)
        .merge(pair_door)
        .merge(parent)
        .merge(kid)
        .merge(agent)
        .route("/api/{*rest}", any(not_found))
        .route("/agent/{*rest}", any(not_found));

    let web_dir = app.settings.web_dir.clone();
    files::with_console(api, web_dir.as_deref()).with_state(app)
}
