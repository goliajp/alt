//! The pages that take work made at once: what a commit changed, the last
//! changes of a directory, and a history that is sought. Each is bounded in
//! what it reads and does, and they are bounded in how many are made at once:
//! two for one account, and half of the workers for all of them. One beyond
//! that is told to come again, as a review beyond those verified at once is.
//! The large files given to browsers as they are, are bounded the same way
//! and apart from the pages: a place of those is held until the file is sent.
use crate::web_route::WebRoute;
use alt_server_store::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// the pages one account has made at once
const EACH: usize = 2;
/// What one beyond that is refused with. A place is free again once a page
/// is made, which the worst of them takes half a second for: it is told to
/// come again in [`AGAIN`] seconds, and not in the minute other work that
/// the instance is busy with is waited out for.
pub const BUSY: &str = "pages that take work being made";
pub const AGAIN: u64 = 2;

pub struct Costly {
    /// how many each account has under way; an account with none is not held
    under_way: Mutex<HashMap<String, usize>>,
    /// how many all accounts have between them, and how many one has: one
    /// fewer than all where that is fewer than two, so that one account
    /// leaves a place to the others wherever there are two places
    most: usize,
    each: usize,
}

/// the places of an instance: of the pages that take work, and of the large
/// files given as they are
pub struct Places {
    pub pages: Arc<Costly>,
    pub files: Arc<Costly>,
}
impl Places {
    pub fn of(workers: usize) -> Self {
        let places = || Arc::new(Costly::of(workers));
        Places {
            pages: places(),
            files: places(),
        }
    }
}

/// one such page being made, until it is dropped
pub struct Place(Arc<Costly>, String);

impl Costly {
    pub fn of(workers: usize) -> Self {
        let most = workers.div_ceil(2);
        Costly {
            under_way: Mutex::new(HashMap::new()),
            most,
            each: EACH.min(most.saturating_sub(1)).max(1),
        }
    }

    /// whether the page `route` asks for is one of those held to this
    pub fn is(route: &WebRoute) -> bool {
        match route {
            WebRoute::Changes(..) | WebRoute::LastChanged(..) => true,
            WebRoute::History(_, _, sought) => *sought != super::Sought::default(),
            _ => false,
        }
    }

    pub fn begin(self: &Arc<Self>, account: &str) -> Result<Place> {
        let mut under_way = self.under_way.lock().expect("costly pages");
        let all: usize = under_way.values().sum();
        let own = under_way.get(account).copied().unwrap_or(0);
        if own >= self.each || all >= self.most {
            return Err(Error::Busy(BUSY));
        }
        under_way.insert(account.to_owned(), own + 1);
        Ok(Place(self.clone(), account.to_owned()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut under_way = self.0.under_way.lock().expect("costly pages");
        match under_way.get_mut(&self.1) {
            Some(own) if *own > 1 => *own -= 1,
            _ => drop(under_way.remove(&self.1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_has_two_such_pages_made_at_once_and_all_accounts_half_of_the_workers() {
        let costly = Arc::new(Costly::of(6));
        let (first, second) = (costly.begin("a").unwrap(), costly.begin("a").unwrap());
        assert!(matches!(costly.begin("a"), Err(Error::Busy(_))));
        // another account is not held to what this one has under way
        let other = costly.begin("b").unwrap();
        // three are under way, which is half of six workers: nobody has a fourth
        assert!(matches!(costly.begin("c"), Err(Error::Busy(_))));
        assert!(matches!(costly.begin("b"), Err(Error::Busy(_))));
        drop(first);
        let third = costly.begin("a").unwrap();
        assert!(costly.begin("a").is_err());
        drop((second, third, other));
        // an account with nothing under way is not held
        assert!(costly.under_way.lock().unwrap().is_empty());
        // one worker has its one page
        let alone = Arc::new(Costly::of(1));
        let _place = alone.begin("a").unwrap();
        assert!(alone.begin("b").is_err());
        // with two places for all, one account has one and leaves the other
        for workers in [3, 4] {
            let few = Arc::new(Costly::of(workers));
            let _own = few.begin("a").unwrap();
            assert!(few.begin("a").is_err(), "{workers} workers");
            let _other = few.begin("b").unwrap();
        }
    }

    const BASE: &str = "/web/repositories/repository";
    fn held(path: &str, query: Option<&str>) -> bool {
        let route = crate::web_route::parse("GET", path, query, "installation");
        Costly::is(&route.unwrap_or_else(|_| panic!("{path} {query:?}")))
    }

    #[test]
    fn the_pages_held_to_this_are_the_three_that_take_work() {
        let (commit, base) = ("0".repeat(40), BASE);
        let changes = format!("{base}/commits/{commit}/changes");
        for (path, query) in [
            (changes.as_str(), None),
            (changes.as_str(), Some("path=61&after=3")),
            (
                &format!("{base}/tree/commits"),
                Some(&*format!("commit={commit}")),
            ),
            (&format!("{base}/commits"), Some("path=61")),
            (&format!("{base}/commits"), Some("author=someone")),
            (
                &format!("{base}/commits"),
                Some(&*format!("after={commit}&author=a&path=61")),
            ),
        ] {
            assert!(held(path, query), "{path} {query:?}");
        }
    }

    #[test]
    fn every_other_page_of_a_repository_and_of_anything_else_is_not_held_to_it() {
        let (commit, digest, base) = ("0".repeat(40), "a".repeat(64), BASE);
        let within = format!("commit={commit}&path=61");
        for (path, query) in [
            (format!("{base}/commits"), None),
            (format!("{base}/commits"), Some(format!("after={commit}"))),
            (format!("{base}/commits/{commit}"), None),
            (format!("{base}/tree"), Some(within.clone())),
            (
                format!("{base}/source"),
                Some("ref=main&path=61".to_owned()),
            ),
            (format!("{base}/objects/{commit}"), Some(within.clone())),
            (format!("{base}/objects/{commit}/download"), Some(within)),
            (format!("{base}/content/{digest}/download"), None),
            (
                format!("{base}/epochs/1/requests/actor/request/review"),
                None,
            ),
            (base.to_owned(), None),
            ("/web/repositories".to_owned(), None),
            ("/web/inbox".to_owned(), None),
            ("/web/session".to_owned(), None),
            ("/web/sessions".to_owned(), None),
            ("/web/users".to_owned(), None),
            ("/web/instance".to_owned(), None),
            ("/web/instance/audit".to_owned(), None),
            ("/web/config".to_owned(), None),
            ("/web/navigation".to_owned(), None),
            ("/web/delegations".to_owned(), None),
            ("/web/client-credentials".to_owned(), None),
        ] {
            assert!(!held(&path, query.as_deref()), "{path} {query:?}");
        }
    }
}
