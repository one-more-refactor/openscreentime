//! # ost-rules — what a person may do, written down once
//!
//! Three things live here, shared by the server and the agent so they can
//! never disagree:
//!
//! 1. [`Rules`] — the rules document a parent edits for one person. It is
//!    plain JSON; the console sends it, the server stores it, the agent reads
//!    it. Every field has a default, so `{}` is valid and means "no limits".
//! 2. [`time::evaluate`] — the one rules function: *may this person use the
//!    screen right now, and if so until when?*
//! 3. [`catalog`] — the built-in list of apps and categories behind the
//!    one-click blocks ("block YouTube"), loaded from `catalog.json`.
//!
//! Nothing here touches the clock, the disk or the network. That is on
//! purpose: everything is a pure function you can test with a fixed time.

pub mod catalog;
pub mod time;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One person's rules. `{}` is valid and means "no limits, nothing blocked".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Minutes of screen time per day. `0` = no daily limit.
    pub daily_limit_minutes: u32,
    /// When the screen may be used at all. A weekday without a window of its
    /// own is unrestricted; see [`time`] for the exact semantics.
    pub allowed_hours: Vec<Window>,
    /// Every night, may cross midnight. `None` = no bedtime.
    pub bedtime: Option<Bedtime>,
    /// Blocked sites, each with all its subdomains (`youtube.com` covers
    /// `m.youtube.com`).
    pub blocked_sites: Vec<String>,
    /// Blocked catalog categories (ids from `catalog.json`).
    pub blocked_categories: Vec<String>,
    /// Blocked catalog apps (ids from `catalog.json`): their sites are
    /// blocked and their programs can't be started.
    pub blocked_apps: Vec<String>,
    /// Per-app daily minutes (catalog app id → minutes). After that many
    /// minutes the app is blocked for the rest of the day.
    pub app_limits: BTreeMap<String, u32>,
}

/// An allowed-hours window: on these weekdays, from `start` to `end`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// Weekdays, `0` = Sunday … `6` = Saturday.
    pub days: Vec<u8>,
    /// `"HH:MM"`.
    pub start: String,
    /// `"HH:MM"`; `"00:00"` means midnight at the end of the day.
    pub end: String,
}

/// Bedtime: every night from `start` to `end`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bedtime {
    pub start: String,
    pub end: String,
}

/// The most sites one person's rules may list.
pub const MAX_SITES: usize = 500;

impl Rules {
    /// Check the rules a parent is about to save. The agent never turns a bad
    /// rule into a lockout anyway, but the parent should hear "that window is
    /// empty" when they make it, not discover it later.
    pub fn validate(&self) -> Result<(), String> {
        time::validate(self)?;
        if self.blocked_sites.len() > MAX_SITES {
            return Err(format!(
                "that's {} sites — keep it to {MAX_SITES} or fewer",
                self.blocked_sites.len()
            ));
        }
        if let Some(bad) = self.blocked_sites.iter().find(|s| !is_domain(s)) {
            return Err(format!("\"{bad}\" isn't a site name, like example.com"));
        }
        for id in &self.blocked_categories {
            if catalog::category(id).is_none() {
                return Err(format!("there's no category called \"{id}\""));
            }
        }
        for id in self.blocked_apps.iter().chain(self.app_limits.keys()) {
            if catalog::app(id).is_none() {
                return Err(format!("there's no app called \"{id}\""));
            }
        }
        Ok(())
    }

    /// Every domain these rules block: listed sites, plus the domains of
    /// blocked apps and categories (a category includes its apps). Sorted,
    /// lowercase, no duplicates.
    pub fn blocked_domains(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .blocked_sites
            .iter()
            .map(|s| s.to_lowercase())
            .collect();
        for app in self.blocked_app_defs() {
            out.extend(app.domains.iter().cloned());
        }
        for cat in self
            .blocked_categories
            .iter()
            .filter_map(|id| catalog::category(id))
        {
            out.extend(cat.domains.iter().cloned());
        }
        out.retain(|d| is_domain(d));
        out.sort();
        out.dedup();
        out
    }

    /// Every catalog app blocked outright: listed apps plus every app filed
    /// under a blocked category.
    pub fn blocked_app_defs(&self) -> Vec<&'static catalog::App> {
        let mut out: Vec<_> = catalog::apps()
            .iter()
            .filter(|a| {
                self.blocked_apps.contains(&a.id) || self.blocked_categories.contains(&a.category)
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}

/// A plausible domain name: letters, digits, `-` and `.`, with a dot, no
/// leading or trailing dot. Anything else could break `/etc/hosts`.
pub fn is_domain(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_document_means_no_limits() {
        let r: Rules = serde_json::from_str("{}").unwrap();
        assert_eq!(r, Rules::default());
        assert!(r.validate().is_ok());
        assert!(r.blocked_domains().is_empty());
    }

    #[test]
    fn a_category_blocks_its_apps_too() {
        let r = Rules {
            blocked_categories: vec!["social".into()],
            ..Default::default()
        };
        let apps: Vec<_> = r.blocked_app_defs().iter().map(|a| a.id.as_str()).collect();
        assert!(apps.contains(&"tiktok"), "{apps:?}");
        assert!(r.blocked_domains().iter().any(|d| d == "tiktok.com"));
    }

    #[test]
    fn junk_sites_are_refused_and_never_reach_hosts() {
        let r = Rules {
            blocked_sites: vec!["evil.com\n1.2.3.4 bank.com".into()],
            ..Default::default()
        };
        assert!(r.validate().is_err());
        assert!(r.blocked_domains().is_empty());
    }

    #[test]
    fn unknown_catalog_ids_are_refused() {
        let r = Rules {
            blocked_apps: vec!["nope".into()],
            ..Default::default()
        };
        assert!(r.validate().is_err());
    }
}
