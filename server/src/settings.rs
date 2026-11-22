//! The six settings, from the environment. Nothing else configures the server.
//!
//! - `OST_PUBLIC_URL` — the address parents type (`https://screen.example`).
//!   It is the passkey origin and relying-party id, and decides whether the
//!   session cookie is `Secure` (only a plain `http://` URL turns that off).
//! - `OST_DB` — the SQLite file (default `/var/lib/openscreentime/ost.db`).
//! - `BIND_ADDR`, `OST_WEB_DIR` (the built console), `OST_AGENT_DIR`
//!   (`install.sh` and the agent binary), `OST_BOOTSTRAP_TOKEN` (first run).

use webauthn_rs::prelude::Url;

#[derive(Debug, Clone)]
pub struct Settings {
    /// Without a trailing slash, e.g. `https://screen.example`.
    pub public_url: String,
    /// A path, or `:memory:` (tests).
    pub db: String,
    pub bind_addr: String,
    pub web_dir: Option<String>,
    pub agent_dir: Option<String>,
    pub bootstrap_token: Option<String>,
}

impl Settings {
    pub fn from_env() -> Result<Settings, String> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let s = Settings {
            public_url: var("OST_PUBLIC_URL")
                .unwrap_or_else(|| "http://localhost:8080".into())
                .trim_end_matches('/')
                .to_string(),
            db: var("OST_DB").unwrap_or_else(|| "/var/lib/openscreentime/ost.db".into()),
            bind_addr: var("BIND_ADDR").unwrap_or_else(|| "127.0.0.1:8080".into()),
            web_dir: var("OST_WEB_DIR"),
            agent_dir: var("OST_AGENT_DIR"),
            bootstrap_token: var("OST_BOOTSTRAP_TOKEN"),
        };
        s.url()?;
        Ok(s)
    }

    /// The public URL, parsed. Checked once at startup, so later callers can
    /// rely on it.
    pub fn url(&self) -> Result<Url, String> {
        let url = Url::parse(&self.public_url)
            .map_err(|e| format!("OST_PUBLIC_URL {:?}: {e}", self.public_url))?;
        if url.host_str().is_none() || !matches!(url.scheme(), "http" | "https") {
            return Err(format!(
                "OST_PUBLIC_URL {:?} must be http(s)://host",
                self.public_url
            ));
        }
        Ok(url)
    }

    /// Cookies are `Secure` unless the public URL is plain http (a laptop
    /// test setup). A typo can't turn it off: only the scheme decides.
    pub fn cookie_secure(&self) -> bool {
        !self.public_url.starts_with("http://")
    }

    /// A link into the console, e.g. `link("/pair/ABCD")` →
    /// `https://host/pair/ABCD`. The console routes on the path; the server
    /// serves it for any path that isn't /api or /agent.
    pub fn link(&self, route: &str) -> String {
        format!("{}{route}", self.public_url)
    }
}
