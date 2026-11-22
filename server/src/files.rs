//! What the server hands out as-is: the app catalog, the health check, the
//! agent installer (from `OST_AGENT_DIR`, else built in) and binary (from
//! `OST_AGENT_DIR`), and the built console
//! (from `OST_WEB_DIR`, as the fallback for every other path).
//!
//! All public. None of it is a secret: a computer proves itself at pairing,
//! not by downloading the agent. Downloads never leave `OST_AGENT_DIR`.

use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{json, Value};
use tower_http::services::{ServeDir, ServeFile};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `GET /api/catalog` — `rules/catalog.json`, byte for byte.
pub async fn catalog() -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        rules::catalog::JSON,
    )
        .into_response()
}

/// `GET /health` — the database answers.
pub async fn health(State(app): State<AppState>) -> ApiResult<Json<Value>> {
    sqlx::query("SELECT 1").execute(&app.db).await?;
    Ok(Json(
        json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }),
    ))
}

/// A plain file name: no separators, no `..`, no hidden files.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

async fn agent_file(app: &AppState, name: &str) -> ApiResult<Vec<u8>> {
    let dir = app
        .settings
        .agent_dir
        .as_ref()
        .ok_or_else(|| ApiError::not_found("this server has no agent build (OST_AGENT_DIR)"))?;
    if !plain_name(name) {
        return Err(ApiError::bad("not a file name"));
    }
    tokio::fs::read(PathBuf::from(dir).join(name))
        .await
        .map_err(|_| ApiError::not_found(format!("no {name} here")))
}

/// The installer shipped with this source tree, for servers whose
/// `OST_AGENT_DIR` has none.
const INSTALL_SH: &str = include_str!("../../deploy/install.sh");

/// `GET /install.sh` — `OST_AGENT_DIR/install.sh` if there is one, else the
/// built-in copy, with `@OST_SERVER@` replaced by this server's public URL,
/// so `curl …/install.sh | sudo sh` needs no arguments.
pub async fn install_sh(State(app): State<AppState>) -> ApiResult<Response> {
    let script = match agent_file(&app, "install.sh").await {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| ApiError::internal("install.sh isn't text"))?
        }
        Err(_) => INSTALL_SH.to_string(),
    };
    let body = script.replace("@OST_SERVER@", &app.settings.public_url);
    Ok((
        [(header::CONTENT_TYPE, "text/x-shellscript; charset=utf-8")],
        body,
    )
        .into_response())
}

/// `GET /download/{file}` — the agent binary (`ost`) and its checksums.
pub async fn download(
    State(app): State<AppState>,
    Path(file): Path<String>,
) -> ApiResult<Response> {
    let body = agent_file(&app, &file).await?;
    let disposition = format!("attachment; filename=\"{file}\"");
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        body,
    )
        .into_response())
}

/// The console for every path no route claimed; unknown paths get
/// `index.html` (the console routes on the URL hash). Without `OST_WEB_DIR`,
/// a plain 404.
pub fn with_console(router: Router<AppState>, web_dir: Option<&str>) -> Router<AppState> {
    match web_dir {
        Some(dir) => {
            let index = PathBuf::from(dir).join("index.html");
            router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => router.fallback(|| async { ApiError::not_found("no such page") }),
    }
}
