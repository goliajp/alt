//! The pages that take work made at once: what a commit changed, the last
//! changes of a directory, and a history that is sought. Each is bounded in
//! what it reads and does, and they are bounded in how many are made at once:
//! two for one account, and half of the workers for all of them. One beyond
//! that is told to come again, as a review beyond those verified at once is.
use crate::web_route::WebRoute;
use alt_server_store::{Error, Result};
use std::collections::HashMap;
use std::sync::Mutex;

/// the pages one account has made at once
const EACH: usize = 2;

pub struct Costly {
    /// how many each account has under way; an account with none is not held
    under_way: Mutex<HashMap<String, usize>>,
    most: usize,
}

/// one such page being made, until it is dropped
pub struct Place<'a>(&'a Costly, String);

impl Costly {
    pub fn of(workers: usize) -> Self {
        Costly {
            under_way: Mutex::new(HashMap::new()),
            most: workers.div_ceil(2),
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

    pub fn begin(&self, account: &str) -> Result<Place<'_>> {
        let mut under_way = self.under_way.lock().expect("costly pages");
        let all: usize = under_way.values().sum();
        let own = under_way.get(account).copied().unwrap_or(0);
        if own >= EACH || all >= self.most {
            return Err(Error::Busy("pages that take work being made"));
        }
        under_way.insert(account.to_owned(), own + 1);
        Ok(Place(self, account.to_owned()))
    }
}

impl Drop for Place<'_> {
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
        let costly = Costly::of(6);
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
        let alone = Costly::of(1);
        let _place = alone.begin("a").unwrap();
        assert!(alone.begin("b").is_err());
    }
}
