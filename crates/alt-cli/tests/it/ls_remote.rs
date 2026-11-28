//! `alt ls-remote` beside `git ls-remote`, both asking one server.

use crate::like_git::{alt, fails};
use crate::twin::history;
use crate::wire_test_server;

#[test]
fn the_refs_of_a_remote_are_listed_as_git_lists_them() {
    let pair = history();
    pair.both(&["branch", "lane/biz", "side"]);
    pair.both(&["tag", "lane/biz/r-1", "side"]);
    let url = wire_test_server::spawn(pair.git.clone());
    let all = pair.same(&["ls-remote", &url]);
    let head = pair.same(&["rev-parse", "HEAD"]);
    assert!(
        all.starts_with(&format!("{}\tHEAD\n", head.trim())),
        "{all}"
    );
    assert!(all.contains("\trefs/tags/ann\n"), "{all}");
    assert!(all.contains("\trefs/tags/ann^{}\n"), "{all}");
    assert_eq!(all.lines().count(), 8, "{all}");
    let asked: [&[&str]; 14] = [
        &["--heads"],
        &["--tags"],
        &["--heads", "--tags"],
        &["--refs"],
        &["--refs", "--tags"],
        &["-t"],
        &["main"],
        &["refs/heads/main"],
        &["heads/main"],
        &["HEAD"],
        &["lane/*"],
        &["biz", "v1"],
        &["--heads", "s*"],
        &["nosuch"],
    ];
    for options in asked {
        let (flags, patterns): (Vec<&str>, Vec<&str>) =
            options.iter().partition(|word| word.starts_with('-'));
        let args = [&["ls-remote"], &flags[..], &[url.as_str()], &patterns[..]].concat();
        pair.same(&args);
    }
    assert_eq!(
        pair.same(&["ls-remote", "--heads", &url, "main"])
            .lines()
            .count(),
        1
    );
    assert_eq!(pair.same(&["ls-remote", &url, "nosuch"]), "");
    // by the name of a remote, and by none
    pair.both(&["remote", "add", "origin", &url]);
    assert_eq!(pair.same(&["ls-remote", "origin"]), all);
    assert_eq!(pair.same(&["ls-remote"]), all);
    assert_eq!(
        pair.same(&["ls-remote", "--tags", "origin", "v*"])
            .lines()
            .count(),
        1
    );
    let said = fails(alt(&pair.alt, &["ls-remote", "elsewhere"]), 128);
    assert!(
        said.starts_with("fatal: 'elsewhere' does not appear to be a git repository\n"),
        "{said}"
    );
}
