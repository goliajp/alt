//! The address of a remote as git names it, beside the one alt connects
//! to: insteadOf applied to both, the built-in ssh to https rewrite only
//! to the one connected to.

use alt_repo::Repository;

#[test]
fn a_remote_is_named_with_insteadof_and_without_the_builtin_rewrite() {
    let repo_dir = alt_os::temp::tempdir().unwrap();
    alt_testutil::make_repo(repo_dir.path(), "sha1");
    let alt_root = alt_os::temp::tempdir().unwrap();
    let alt_dir = alt_root.path().join(".alt");
    let git = Repository::discover(repo_dir.path()).unwrap();
    alt_import::import_git(&git, &alt_dir, "test/native", 1).unwrap();
    let config = alt_dir.join("git-import").join("config");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let rules = "[url \"http://tok@mirror/\"]\n\tinsteadOf = gh:\n\
                 [url \"http://longer/\"]\n\tinsteadOf = gh:org/\n";
    let kept = std::fs::read_to_string(&config).unwrap_or_default();
    std::fs::write(&config, kept + rules).unwrap();
    let repo = Repository::discover(alt_root.path()).unwrap();

    let scp = "git@github.com:org/r.git";
    assert_eq!(repo.named_url(scp).unwrap(), scp);
    assert_eq!(
        repo.rewrite_url(scp).unwrap(),
        "https://github.com/org/r.git"
    );
    for (url, rewritten) in [
        ("gh:x/r", "http://tok@mirror/x/r"),
        ("gh:org/r", "http://longer/r"),
        ("https://h/r", "https://h/r"),
    ] {
        assert_eq!(repo.named_url(url).unwrap(), rewritten);
        assert_eq!(repo.rewrite_url(url).unwrap(), rewritten);
    }
}
