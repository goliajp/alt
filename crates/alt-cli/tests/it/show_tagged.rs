//! `alt show` of an annotated tag beside git's: the tag, then what it
//! points to.

use crate::like_git::Pair;

#[test]
fn a_tag_is_shown_before_what_it_points_to() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.write("in/g", "g\n");
    pair.commit_all_at("base\n\nwith a body", 1_700_000_001);
    pair.write("f", "2\n");
    pair.commit_all_at("second", 1_700_000_002);
    pair.both(&["tag", "-a", "-m", "the subject\n\nand a body", "v1"]);
    pair.both(&["tag", "-a", "-m", "of a tag", "nested", "v1"]);
    pair.both(&["tag", "-a", "-m", "of a file", "file", "HEAD:f"]);
    pair.both(&["tag", "-a", "-m", "of a tree", "tree", "HEAD^{tree}"]);
    pair.both(&["tag", "light"]);
    let layouts: [&[&str]; 11] = [
        &["--pretty=raw"],
        &["--pretty=raw", "-s"],
        &["--pretty=oneline"],
        &["--pretty=oneline", "-s"],
        &["--format=%H %s"],
        &["--format=%H %s", "-s"],
        &["--pretty=format:%H"],
        &["--pretty=format:%H", "-s"],
        &["--format="],
        &["--format=%S", "--name-only"],
        &["--pretty=raw", "--name-status"],
    ];
    for name in [
        "v1",
        "nested",
        "file",
        "tree",
        "light",
        "v1^{commit}",
        "v1^{}",
    ] {
        for layout in layouts {
            pair.same(&[&["show"], layout, &[name]].concat());
        }
    }
    pair.same(&["show", "--pretty=raw", "HEAD^{tree}"]);
    pair.same(&["show", "--pretty=raw", "HEAD:in"]);
}
