//! What every handler shares: the database, the passkey verifier, the
//! settings, passkey ceremonies in flight and the rate limiter.
//!
//! Also opens the SQLite file and runs the one migration. Nothing here is a
//! global: tests build their own [`App`] on an in-memory database.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;
use webauthn_rs::prelude::{DiscoverableAuthentication, PasskeyRegistration};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use crate::rate_limit::RateLimiter;
use crate::settings::Settings;
use crate::tokens;

pub type AppState = Arc<App>;

pub struct App {
    pub db: SqlitePool,
    pub webauthn: Webauthn,
    pub settings: Settings,
    /// The first-run code. From `OST_BOOTSTRAP_TOKEN`, or made up at startup
    /// and logged, so a fresh server never belongs to whoever finds it first.
    pub bootstrap_token: String,
    /// Passkey ceremonies between their start and finish call, keyed by a
    /// short-lived cookie. In memory: a restart just means "try again".
    pub ceremonies: Mutex<HashMap<String, Ceremony>>,
    pub limiter: RateLimiter,
}

/// A passkey ceremony in flight.
pub struct Ceremony {
    pub started: Instant,
    pub kind: CeremonyKind,
}

pub enum CeremonyKind {
    /// A new parent: first run (no invite) or an invited second parent.
    NewParent {
        parent_id: uuid::Uuid,
        name: String,
        invite_hash: Option<String>,
        reg: PasskeyRegistration,
    },
    /// A signed-in parent adding another passkey.
    AddPasskey {
        parent_id: String,
        reg: PasskeyRegistration,
    },
    SignIn(DiscoverableAuthentication),
}

impl App {
    /// Open the database, migrate, and get ready to serve.
    pub async fn start(settings: Settings) -> Result<AppState, String> {
        let db = open_db(&settings.db).await?;
        let url = settings.url()?;
        let rp_id = url.host_str().unwrap_or("localhost").to_string();
        let webauthn = WebauthnBuilder::new(&rp_id, &url)
            .and_then(|b| b.rp_name("OpenScreenTime").build())
            .map_err(|e| format!("passkeys can't use OST_PUBLIC_URL: {e}"))?;

        let bootstrap_token = match &settings.bootstrap_token {
            Some(t) => t.trim().to_string(),
            None => tokens::random_hex(16),
        };
        let parents: i64 = sqlx::query_scalar("SELECT count(*) FROM parents")
            .fetch_one(&db)
            .await
            .map_err(|e| e.to_string())?;
        if parents == 0 {
            // Printed, not stored: whoever can read the server's log is the
            // person setting it up. `#setup=` is the link format the console
            // already reads.
            tracing::warn!(
                "no parent yet — create the household at {}/#setup={bootstrap_token}",
                settings.public_url
            );
        }

        Ok(Arc::new(App {
            db,
            webauthn,
            settings,
            bootstrap_token,
            ceremonies: Mutex::new(HashMap::new()),
            limiter: RateLimiter::default(),
        }))
    }
}

async fn open_db(path: &str) -> Result<SqlitePool, String> {
    let memory = path == ":memory:";
    let opts = if memory {
        SqliteConnectOptions::new().in_memory(true)
    } else {
        SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
    }
    .foreign_keys(true)
    .busy_timeout(std::time::Duration::from_secs(5));
    // Every connection to `:memory:` is its own empty database, so tests use
    // exactly one.
    let pool = SqlitePoolOptions::new()
        .max_connections(if memory { 1 } else { 8 })
        .connect_with(opts)
        .await
        .map_err(|e| format!("can't open the database {path}: {e}"))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| format!("database migration failed: {e}"))?;
    Ok(pool)
}
