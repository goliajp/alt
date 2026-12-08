//! `alt for-each-ref` beside git's: which refs, in which order, laid out how.

use crate::twin::history;

#[test]
fn refs_are_listed_and_matched_as_git_lists_them() {
    let pair = history();
    pair.both(&["branch", "lane/biz", "side"]);
    pair.both(&["tag", "lane/biz/r-1", "side"]);
    let default = pair.same(&["for-each-ref", "refs/heads", "refs/tags"]);
    assert_eq!(default.lines().count(), 6, "{default}");
    assert!(
        default.contains(" commit\trefs/heads/lane/biz\n"),
        "{default}"
    );
    assert!(default.contains(" tag\trefs/tags/ann\n"), "{default}");
    let name = "--format=%(refname)";
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/heads/lane/*"]),
        "refs/heads/lane/biz\n"
    );
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/heads/lane"]),
        "refs/heads/lane/biz\n"
    );
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/heads/lane/"]),
        "refs/heads/lane/biz\n"
    );
    assert_eq!(pair.same(&["for-each-ref", name, "refs/heads/lan"]), "");
    // a star stops at a slash
    assert_eq!(pair.same(&["for-each-ref", name, "refs/tags/lane/*"]), "");
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/tags/lane/*/*"]),
        "refs/tags/lane/biz/r-1\n"
    );
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/tags/v1", "refs/heads/main"])
            .lines()
            .count(),
        2
    );
    assert_eq!(
        pair.same(&["for-each-ref", name, "refs/heads/s*"]),
        "refs/heads/side\n"
    );
    assert_eq!(
        pair.same(&[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/heads/lane/*"
        ])
        .len(),
        41
    );
}

#[test]
fn fields_are_filled_in_as_git_fills_them_in() {
    let pair = history();
    pair.both(&["tag", "lane/biz/r-1", "side"]);
    let formats = [
        "%(refname)|%(refname:short)",
        "%(objectname)|%(objectname:short)|%(objecttype)",
        "%(*objectname)|%(*objecttype)|%(*objectname:short)",
        "%(subject)|%(*subject)",
        "%(HEAD)%(refname:short)",
        "%(authorname)|%(authoremail)|%(authordate)|%(authordate:unix)",
        "%(committername)|%(committeremail)|%(committerdate)|%(committerdate:unix)",
        "%(taggername)|%(taggeremail)|%(taggerdate)|%(taggerdate:unix)",
        "%(creatordate)|%(creatordate:unix)|%(creatordate:short)|%(creatordate:iso)",
        "%(committerdate:iso-strict)|%(committerdate:rfc)|%(*committerdate:unix)",
        "%(refname)%00%(objecttype)%0a%%|%7c",
        "%+1|%41|%4|%-2|%zz|%",
        "%(refname:short)%00%(objecttype)%00%(*objectname)%00%(objectname)%00%(taggerdate:unix)",
        // the edges of a byte written as two digits
        "%ff|%FF|%7f|%80|%0A|%aB",
        "%4g|%g4|%0|%f|%%41|%%%41|%0%41",
        "%(refname)%|%(refname)%4|%(refname)%",
        "%41%42%43%(objecttype)%2c%20%09x",
        "% |%.|%(|%)|%41)",
    ];
    let mut differing = String::new();
    for format in formats {
        let format = format!("--format={format}");
        differing.extend(pair.differs(&["for-each-ref", &format, "refs/heads", "refs/tags"]));
    }
    assert!(differing.is_empty(), "{differing}");
    let listed = pair.same(&[
        "for-each-ref",
        "--format=%(refname)",
        "refs/heads",
        "refs/tags",
    ]);
    assert!(listed.lines().count() >= 5, "{listed}");
    let said = pair.same_failure(&["for-each-ref", "--format=%(nosuch)"], 128);
    assert_eq!(said, "fatal: unknown field name: nosuch\n");
}

#[test]
fn refs_are_ordered_by_the_keys_given() {
    let pair = history();
    pair.both(&["tag", "lane/biz/r-1", "side"]);
    let name = "--format=%(refname:short)";
    let orders: [&[&str]; 8] = [
        &["--sort=refname"],
        &["--sort=-refname"],
        &["--sort=objectname"],
        &["--sort=committerdate"],
        &["--sort=-committerdate"],
        &["--sort=-creatordate"],
        &["--sort=objecttype", "--sort=-refname"],
        &["--sort=-refname", "--sort=objecttype"],
    ];
    for order in orders {
        let args = [&["for-each-ref", name], order, &["refs/heads", "refs/tags"]].concat();
        assert_eq!(pair.same(&args).lines().count(), 5, "{order:?}");
    }
    let newest = [
        "for-each-ref",
        name,
        "--sort=-refname",
        "--count=2",
        "refs/tags",
    ];
    assert_eq!(pair.same(&newest), "v1\nlane/biz/r-1\n");
}
