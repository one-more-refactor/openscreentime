//! Talking to the family's server: pairing and the sync.
//! Wraps HTTPS via `ureq` (blocking, rustls). The agent only dials out;
//! nothing listens on this computer. The JSON here is the protocol in
//! docs/REWRITE.md, field for field.
//! It never changes anything on the computer itself — the loop decides what
//! to do with an answer, and a failed sync just means "keep the last one".

use crate::account::Login;
use ost_rules::Rules;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct SyncRequest {
    pub agent_version: &'static str,
    pub utc_offset_min: i32,
    pub logins: Vec<Login>,
    pub usage: Vec<UsageRow>,
    pub locked: Vec<u32>,
    /// Kids ask through the web page now; the field stays for the protocol.
    pub asks: Vec<serde_json::Value>,
    pub code_grants: Vec<CodeGrant>,
}

/// One person's total for one day so far. The server replaces, never adds.
#[derive(Debug, Serialize)]
pub struct UsageRow {
    pub uid: u32,
    pub day: String,
    pub seconds: u64,
    /// Catalog id or app name → seconds open.
    pub apps: BTreeMap<String, u64>,
    /// Site → seconds.
    pub sites: BTreeMap<String, u64>,
    /// Seconds in each hour of the day (24 numbers, or none).
    pub hours: Vec<u64>,
}

/// More time given on this computer (code or `sudo ost grant`): the next
/// stop moved `minutes` later, to `until`. Kept until it has passed or the
/// server's `override_until` covers it. Times are RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeGrant {
    pub id: String,
    pub uid: u32,
    pub minutes: u32,
    pub at: String,
    /// The override end we applied; `None` when nothing was ahead to move.
    pub until: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub people: Vec<Person>,
    pub unlock_secret: Option<String>,
    pub poll_secs: u64,
    pub asks: Vec<AskStatus>,
}

/// What a parent said to a kid's "more time?" (asked on the kid's page).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AskStatus {
    pub id: String,
    pub uid: u32,
    pub status: String,
    pub minutes: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub uid: u32,
    pub person_id: String,
    pub name: String,
    pub rules: Rules,
    pub paused: bool,
    pub override_until: Option<String>,
    pub granted_secs_today: u64,
    pub used_secs_elsewhere_today: u64,
    pub kid_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PairStart {
    pub code: String,
    pub secret: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct Paired {
    pub device_id: String,
    pub token: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("ost/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn sync(server: &str, token: &str, req: &SyncRequest) -> Result<Answer, String> {
    agent()
        .post(&format!("{server}/agent/sync"))
        .set("Authorization", &format!("Bearer {token}"))
        .send_json(req)
        .map_err(err)?
        .into_json()
        .map_err(err)
}

pub fn pair_start(server: &str, hostname: &str, logins: &[Login]) -> Result<PairStart, String> {
    let body = serde_json::json!({ "hostname": hostname, "logins": logins });
    agent()
        .post(&format!("{server}/agent/pair"))
        .send_json(body)
        .map_err(err)?
        .into_json()
        .map_err(err)
}

/// `Ok(None)` while nobody has claimed the code yet (HTTP 202).
pub fn pair_poll(server: &str, code: &str, secret: &str) -> Result<Option<Paired>, String> {
    let resp = agent()
        .get(&format!("{server}/agent/pair/{code}"))
        .set("X-Pair-Secret", secret)
        .call()
        .map_err(err)?;
    if resp.status() == 202 {
        return Ok(None);
    }
    resp.into_json().map(Some).map_err(err)
}
