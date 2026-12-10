//! `alt remote`, `alt remote -v` and `alt remote get-url` beside git's.

use crate::like_git::Pair;

#[test]
fn remotes_and_their_addresses_are_listed_as_git_lists_them() {
    let pair = Pair::new();
    assert_eq!(pair.same(&["remote"]), "");
    assert_eq!(pair.same(&["remote", "-v"]), "");
    pair.both(&["remote", "add", "origin", "https://example.com/r.git"]);
    pair.both(&["remote", "add", "up", "/srv/up.git"]);
    assert_eq!(pair.same(&["remote"]), "origin\nup\n");
    let verbose = pair.same(&["remote", "-v"]);
    assert_eq!(
        verbose,
        "origin\thttps://example.com/r.git (fetch)\norigin\thttps://example.com/r.git (push)\n\
         up\t/srv/up.git (fetch)\nup\t/srv/up.git (push)\n"
    );
    assert_eq!(pair.same(&["remote", "--verbose"]), verbose);
    for args in [
        &["get-url", "origin"][..],
        &["get-url", "--push", "origin"],
        &["get-url", "--all", "up"],
        &["get-url", "--push", "--all", "up"],
    ] {
        pair.same(&[&["remote"], args].concat());
    }
    let said = pair.same_failure(&["remote", "get-url", "nope"], 2);
    assert_eq!(said, "error: No such remote 'nope'\n");
}

/// An address with a user and a password in it is given as it is
/// stored, as git gives it: a script clones from what it is given.
#[test]
fn an_address_with_a_password_is_given_as_it_is_stored() {
    let pair = Pair::new();
    let url = "https://user:token@example.com/r.git";
    pair.both(&["remote", "add", "origin", url]);
    for args in [&["get-url", "origin"][..], &["get-url", "--push", "origin"]] {
        assert_eq!(pair.same(&[&["remote"], args].concat()), format!("{url}\n"));
    }
    assert_eq!(
        pair.same(&["remote", "-v"]),
        format!("origin\t{url} (fetch)\norigin\t{url} (push)\n")
    );
}
