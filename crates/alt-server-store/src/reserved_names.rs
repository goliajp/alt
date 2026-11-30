//! The names no repository is given, and the repositories that have one of
//! them from before it was kept.
use crate::{Result, Store};

/// The first segments of the paths the instance answers for itself, its
/// services and the pages of its browser bundle, and those kept for pages it
/// may yet have. A repository has its pages at the path of its name, so none
/// is given one of these.
pub const RESERVED_REPOSITORY_NAMES: [&str; 32] = [
    "repos",
    "reviews",
    "people",
    "settings",
    "admin",
    "search",
    "web",
    "git",
    "v1",
    "api",
    "oauth",
    "cloud",
    "livez",
    "healthz",
    "assets",
    "device",
    "login",
    "logout",
    "new",
    "help",
    "about",
    "docs",
    "explore",
    "account",
    "users",
    "orgs",
    "status",
    "static",
    "raw",
    "inbox",
    "notifications",
    "metrics",
];

impl Store {
    /// The repositories under a name the instance answers at for itself, by
    /// name: created before the name was kept, their pages are not reached.
    pub fn repositories_under_reserved_names(&mut self) -> Result<Vec<String>> {
        // none of the names has a comma in it
        let held = "SELECT coalesce(string_agg(id, ',' ORDER BY id), '') FROM alt_repositories WHERE id = ANY($1)";
        let names = RESERVED_REPOSITORY_NAMES.to_vec();
        let held: String = self.client.query_one(held, &[&names])?.get(0);
        let held = held.split(',').filter(|name| !name.is_empty());
        Ok(held.map(str::to_owned).collect())
    }
}
