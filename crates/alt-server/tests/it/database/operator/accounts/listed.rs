//! Accounts are listed a page at a time.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn accounts_are_listed_a_page_of_up_to_a_hundred_at_a_time() {
    let (db, store, _) = instance();
    drop(store);
    for login in ["alice", "bob"] {
        let create = ["account-create", "--login", login, "--display-name", login];
        db.ok_given(&create, &format!("{PASSWORD}\n"));
    }
    let ids = |page: &alt_json::Value| -> Vec<String> {
        (page["accounts"].as_array().unwrap().iter())
            .map(|account| account["id"].as_str().unwrap().to_owned())
            .collect()
    };
    // the longest page there is
    let all = db.ok(&["account-list", "--limit", "100"]);
    assert_eq!(ids(&all).len(), 3);
    assert_eq!(all["next"], alt_json::Value::Null);
    // a page that is as long as what is left names no next one
    let exact = db.ok(&["account-list", "--limit", "3"]);
    assert_eq!(
        (ids(&exact), &exact["next"]),
        (ids(&all), &alt_json::Value::Null)
    );
    // one at a time, each page names where the next begins
    let (mut found, mut after) = (Vec::new(), String::new());
    loop {
        let page = db.ok(&["account-list", "--limit", "1", "--after", &after]);
        found.extend(ids(&page));
        assert_eq!(ids(&page).len(), 1);
        match page["next"].as_str() {
            Some(next) => {
                assert_eq!(Some(next), found.last().map(String::as_str));
                after = next.to_owned();
            }
            None => break,
        }
    }
    assert_eq!(found, ids(&all));
    for outside in ["0", "101"] {
        let said = failure(&db.run(&["account-list", "--limit", outside]));
        assert!(
            said.contains("operator action was refused: --limit is 1 to 100"),
            "{outside}: {said}"
        );
    }
}
