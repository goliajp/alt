//! `-C <dir>` before the command, beside git's.

use crate::like_git::{Pair, alt, fails, git, ok};

#[test]
fn a_command_runs_where_the_directories_before_it_lead() {
    let pair = Pair::new();
    pair.write("d/e/x", "x\n");
    pair.commit_all("c1");
    let outside = pair.alt.parent().unwrap();
    let cases: [&[&str]; 5] = [
        &["-C", "d", "rev-parse", "--show-prefix"],
        &["-C", "d", "-C", "e", "rev-parse", "--show-prefix"],
        &[
            "-C",
            "d/e",
            "-C",
            "..",
            "rev-parse",
            "--show-prefix",
            "HEAD",
        ],
        &["-C", "", "-C", "d", "rev-parse", "--show-prefix"],
        &["-C", "d", "log", "--oneline", "-n", "1"],
    ];
    for args in cases {
        assert!(!pair.same(args).is_empty(), "{args:?}");
    }
    // from outside both, each named in full
    let named = |root: &std::path::Path| root.join("d").to_str().unwrap().to_owned();
    let (a, g) = (named(&pair.alt), named(&pair.git));
    let said = ok(alt(outside, &["-C", &a, "rev-parse", "--show-prefix"]));
    assert_eq!(said, "d/\n");
    let said = ok(git(outside, &["-C", &g, "rev-parse", "--show-prefix"]));
    assert_eq!(said, "d/\n");
    let said = pair.same_failure(&["-C", "nowhere", "status"], 128);
    assert_eq!(
        said,
        "fatal: cannot change to 'nowhere': No such file or directory\n"
    );
    // after the command it is the command's own
    fails(alt(&pair.alt, &["rev-parse", "-C", "d"]), 2);
}
