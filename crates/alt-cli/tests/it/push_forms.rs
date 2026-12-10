//! `alt push` with `--tags`, `--delete`, `:<ref>` and `-u` beside git's,
//! each pushing to a server of its own that starts as the other's: what
//! each says, and the refs it leaves here and there.

use std::path::{Path, PathBuf};

use crate::like_git::{Pair, alt, git, ok};
use crate::wire_test_server;

/// The pair, with a server for each made from the git side.
pub(crate) struct Served {
    pub(crate) pair: Pair,
    _dir: alt_os::temp::TempDir,
    pub(crate) servers: [PathBuf; 2],
    pub(crate) urls: [String; 2],
}

impl Served {
    /// The same push in both: the same status and stdout, and git's
    /// stderr, the address of its server put for alt's, first in alt's.
    pub(crate) fn same(&self, args: &[&str], code: i32) -> String {
        let (a, g) = (alt(&self.pair.alt, args), git(&self.pair.git, args));
        let text = |bytes: &[u8], url: &str| String::from_utf8_lossy(bytes).replace(url, "<url>");
        let (a_said, g_said) = (
            text(&a.stderr, &self.urls[0]),
            text(&g.stderr, &self.urls[1]),
        );
        assert_eq!(a.status.code(), Some(code), "{args:?}: {a_said}");
        assert_eq!(g.status.code(), Some(code), "{args:?}: {g_said}");
        assert_eq!(text(&a.stdout, ""), text(&g.stdout, ""), "{args:?}");
        assert!(
            a_said.starts_with(&g_said),
            "{args:?}\nalt: {a_said}\ngit: {g_said}"
        );
        g_said
    }

    pub(crate) fn told(&self, args: &[&str]) -> String {
        ok(alt(&self.pair.alt, args))
    }

    /// The refs of the two servers are the same.
    pub(crate) fn assert_same_servers(&self) {
        let listed = |dir: &Path| {
            ok(git(
                dir,
                &["for-each-ref", "--format=%(refname) %(objectname)"],
            ))
        };
        assert_eq!(listed(&self.servers[0]), listed(&self.servers[1]));
    }
}

/// The pair at `second`, with `feat` there and tags `v1` and `v2` (annotated)
/// on it, and servers that have `main` and `f2` at `first`.
pub(crate) fn served() -> Served {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.both(&["branch", "f2"]);
    let dir = alt_os::temp::tempdir().unwrap();
    let servers = ["alt.git", "git.git"].map(|name| dir.path().join(name));
    for server in &servers {
        let made = alt_testutil::git_command()
            .args(["clone", "-q", "--bare"])
            .arg(&pair.git)
            .arg(server)
            .output()
            .unwrap();
        ok(made);
    }
    let urls = servers.clone().map(wire_test_server::spawn);
    ok(alt(&pair.alt, &["remote", "add", "origin", &urls[0]]));
    ok(git(&pair.git, &["remote", "add", "origin", &urls[1]]));
    pair.both(&["fetch", "origin"]);
    pair.write("a", "a\nb\n");
    pair.commit_all_at("second", 1_700_000_002);
    pair.both(&["branch", "feat"]);
    pair.both(&["tag", "v1"]);
    pair.both(&["tag", "-a", "-m", "annotated", "v2"]);
    Served {
        pair,
        _dir: dir,
        servers,
        urls,
    }
}

#[test]
fn tags_and_branches_pushed_and_their_upstreams_are_as_git_has_them() {
    let s = served();
    let said = s.same(&["push", "--tags", "origin"], 0);
    let tags = " * [new tag]         v1 -> v1\n * [new tag]         v2 -> v2\n";
    assert_eq!(said, format!("To <url>\n{tags}"));
    assert_eq!(
        s.same(&["push", "--tags", "origin"], 0),
        "Everything up-to-date\n"
    );
    let said = s.same(&["push", "origin", "feat"], 0);
    assert_eq!(said, "To <url>\n * [new branch]      feat -> feat\n");
    // the branch the remote has at what is pushed follows it all the same
    s.same(&["push", "-u", "origin", "feat"], 0);
    let followed = s.told(&["rev-parse", "--abbrev-ref", "feat@{u}"]);
    assert_eq!(followed, "origin/feat\n");
    s.same(&["push", "-n", "-u", "origin", "main"], 0);
    // a dry run sets no upstream
    for listed in [
        s.told(&["config", "--list"]),
        ok(git(&s.pair.git, &["config", "--list"])),
    ] {
        assert!(!listed.contains("branch.main.merge"), "{listed}");
    }
    let said = s.same(&["push", "--set-upstream", "origin", "main"], 0);
    assert!(said.ends_with("  main -> main\n"), "{said}");
    for args in [&["branch", "-avv"][..], &["status", "-sb"]] {
        s.pair.same(args);
    }
    assert_eq!(s.told(&["status", "-sb"]), "## main...origin/main\n");
    s.assert_same_servers();
}

#[test]
fn refs_of_the_remote_are_deleted_as_git_deletes_them() {
    let s = served();
    s.same(&["push", "origin", "feat", "feat:f3"], 0);
    let said = s.same(&["push", "--delete", "origin", "f2"], 0);
    assert_eq!(said, "To <url>\n - [deleted]         f2\n");
    s.same(&["push", "origin", ":f3"], 0);
    s.same(&["push", "-d", "origin", "refs/heads/feat"], 0);
    s.pair.same(&["branch", "-a"]);
    s.assert_same_servers();
    let said = s.same(&["push", "--delete", "origin", "nope"], 1);
    let missing = "error: unable to delete 'nope': remote ref does not exist\n";
    assert_eq!(
        said,
        format!("{missing}error: failed to push some refs to '<url>'\n")
    );
    let said = s.same(&["push", "--delete", "origin"], 128);
    assert_eq!(
        said,
        "fatal: --delete doesn't make sense without any refs\n"
    );
    let said = s.same(&["push", "--delete", "origin", "a:b"], 128);
    assert_eq!(
        said,
        "fatal: --delete only accepts plain target ref names\n"
    );
    s.assert_same_servers();
}
