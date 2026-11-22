//! The built-in app and category catalog — the "block YouTube with one click"
//! list.
//!
//! The data is `rules/catalog.json`, compiled into the binary. The server
//! serves it to the console as-is (`GET /api/catalog`); the agent uses it to
//! turn "block Steam" into concrete things: domains for `/etc/hosts`, program
//! names to deny with a file ACL, Flatpak ids to deny the same way.
//!
//! - Domains are blocked with all their subdomains.
//! - `processes` are exact executable names of a real native Linux client,
//!   never something generic like `java` or `python3`. The kernel cuts a
//!   running program's name (`comm`) to 15 bytes, so matching a running
//!   process compares against the first 15 bytes ([`app_for_process`]).
//! - A category is its own domains plus every app filed under it.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The catalog file, exactly as shipped.
pub const JSON: &str = include_str!("../catalog.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub category: String,
    pub domains: Vec<String>,
    pub processes: Vec<String>,
    pub flatpaks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub blurb: String,
    /// Domains that belong to the category but not to a named app.
    pub domains: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    categories: Vec<Category>,
    apps: Vec<App>,
}

fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    // A broken catalog.json is a build mistake; the test below catches it.
    C.get_or_init(|| serde_json::from_str(JSON).expect("rules/catalog.json is valid"))
}

pub fn apps() -> &'static [App] {
    &catalog().apps
}

pub fn categories() -> &'static [Category] {
    &catalog().categories
}

pub fn app(id: &str) -> Option<&'static App> {
    apps().iter().find(|a| a.id == id)
}

pub fn category(id: &str) -> Option<&'static Category> {
    categories().iter().find(|c| c.id == id)
}

/// The catalog app a running program belongs to, by its `comm` name (the
/// kernel's copy of the executable name, cut to 15 bytes).
pub fn app_for_process(comm: &str) -> Option<&'static App> {
    let cut = |p: &str| p.as_bytes()[..p.len().min(15)].to_vec();
    apps()
        .iter()
        .find(|a| a.processes.iter().any(|p| cut(p) == comm.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_and_is_consistent() {
        assert!(apps().len() > 30);
        for a in apps() {
            assert!(
                category(&a.category).is_some(),
                "{} files under unknown {}",
                a.id,
                a.category
            );
            for d in &a.domains {
                assert!(crate::is_domain(d), "{}: bad domain {d}", a.id);
            }
            for p in &a.processes {
                assert!(
                    !p.is_empty() && !p.contains('/'),
                    "{}: bad process {p}",
                    a.id
                );
                assert!(!["java", "python3", "python", "sh", "bash", "node"].contains(&p.as_str()));
            }
        }
        for c in categories() {
            for d in &c.domains {
                assert!(crate::is_domain(d), "{}: bad domain {d}", c.id);
            }
        }
    }

    #[test]
    fn processes_map_back_to_apps() {
        assert_eq!(
            app_for_process("steam").map(|a| a.id.as_str()),
            Some("steam")
        );
        assert!(app_for_process("gnome-shell").is_none());
        assert_eq!(
            app_for_process("whatsapp-for-li").map(|a| a.id.as_str()),
            Some("whatsapp")
        );
    }
}
