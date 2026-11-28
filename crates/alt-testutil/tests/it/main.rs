//! The repository the fixtures build is the same on every system.

use alt_testutil::{git, make_repo};

/// The entries of the tree of `rev`, each with its mode, as git lists them.
fn modes(repo: &std::path::Path, rev: &str) -> Vec<(String, String)> {
    let listed = git(repo, &["ls-tree", "-r", "-z", rev]);
    let entries = listed.split_terminator('\0').map(|entry| {
        let (told, name) = entry.split_once('\t').unwrap();
        let mode = told.split(' ').next().unwrap();
        (name.to_owned(), mode.to_owned())
    });
    entries.collect()
}

#[test]
fn the_repository_has_the_same_trees_on_every_system() {
    let tmp = alt_os::temp::tempdir().unwrap();
    make_repo(tmp.path(), "sha1");
    let first = git(tmp.path(), &["rev-list", "--max-parents=0", "HEAD"]);
    let expected = [
        ("a.txt", "100644"),
        ("b.bin", "100644"),
        ("big.txt", "100644"),
        ("exec.sh", "100755"),
        ("has \"quotes\".txt", "100644"),
        ("link", "120000"),
        ("sub/c.txt", "100644"),
    ];
    let expected = expected.map(|(name, mode)| (name.to_owned(), mode.to_owned()));
    assert_eq!(modes(tmp.path(), first.trim()), expected);
    assert_eq!(git(tmp.path(), &["cat-file", "blob", "HEAD:link"]), "a.txt");
    assert_eq!(
        git(tmp.path(), &["cat-file", "blob", "HEAD:has \"quotes\".txt"]),
        "q\n"
    );
    // the tree of the first commit holds nothing a run makes anew
    let tree = git(
        tmp.path(),
        &["rev-parse", &format!("{}^{{tree}}", first.trim())],
    );
    assert_eq!(tree.trim(), "c8b6fa7dcd8ea6627efbc765f480ae5223e35275");

    // the second has a link to a commit besides, which the commit that
    // takes all of the working tree drops again, and the last the file
    // of the branch
    let mut second = expected.to_vec();
    second.push(("submod".to_owned(), "160000".to_owned()));
    assert_eq!(modes(tmp.path(), "feat~1"), second);
    let mut last = expected.to_vec();
    last.insert(4, ("f.txt".to_owned(), "100644".to_owned()));
    assert_eq!(modes(tmp.path(), "HEAD"), last);
}
