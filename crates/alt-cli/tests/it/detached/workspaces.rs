//! Detached heads beside parallel workspaces: a detached HEAD holds no
//! branch and moves none, `alt undo` takes back what detached it or was
//! committed on it, and a workspace is made detached as git makes a
//! working tree.

use std::path::Path;
use std::process::Output;

use super::{Both, ended, last_logged};
use crate::like_git::{alt, files, git, index_at, ok};

/// Every branch with the commit it is at, as `for-each-ref` lists them.
fn branches(repo: &Path, alt_repo: bool) -> String {
    let args = [
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        "refs/heads",
    ];
    let listed = ok(match alt_repo {
        true => alt(repo, &args),
        false => git(repo, &args),
    });
    assert!(!listed.is_empty(), "no branch listed in {}", repo.display());
    listed
}

/// `args` in both trees: what each ended with must be the same.
fn beside(ours: &Path, theirs: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let (a, g) = (ended(&alt(ours, args)), ended(&git(theirs, args)));
    assert_eq!(a, g, "{args:?}");
    a
}

/// [`Both`] with a workspace `ws` beside alt's tree and a working tree
/// `ws` on a branch of that name beside git's, and the two trees.
fn with_workspace(
    both: &Both,
    scene: &crate::scene::Scene,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let (ours, theirs) = (scene.path().join("a/ws"), scene.path().join("g/ws"));
    ok(alt(
        &both.alt,
        &["workspace", "add", "ws", ours.to_str().unwrap()],
    ));
    let add = [
        "worktree",
        "add",
        "-q",
        "-b",
        "ws",
        theirs.to_str().unwrap(),
    ];
    ok(git(&both.git, &add));
    (ours, theirs)
}

#[test]
fn a_detached_head_holds_no_branch_and_is_moved_by_none() {
    let both = Both::new();
    let scene = crate::scene::Scene::new();
    let (ours, theirs) = with_workspace(&both, &scene);
    // `main` is the default tree's: here it is only a commit to be at
    beside(&ours, &theirs, &["checkout", "--detach", "main"]);
    beside(&ours, &theirs, &["switch", "--detach", "main"]);
    let at = ok(alt(&ours, &["rev-parse", "HEAD"]));
    // `+` before the branch the default tree has checked out; `ws`, which
    // this tree left, is held by none
    for args in [
        &["branch"][..],
        &["branch", "-v"],
        &["status"],
        &["branch", "--show-current"],
    ] {
        beside(&ours, &theirs, args);
    }
    for args in [&["branch"][..], &["branch", "-v"]] {
        beside(&both.alt, &both.git, args);
    }
    // the other way: the default tree takes, moves and deletes any branch
    for args in [
        &["switch", "ws"][..],
        &["branch", "-f", "main", "v1"],
        &["branch", "side", "v1"],
        &["branch", "-f", "side", "HEAD"],
        &["branch", "-m", "side", "side2"],
        &["branch", "-D", "side2"],
        &["branch", "-D", "main"],
        &["branch", "main", "v2"],
        &["switch", "main"],
        &["branch", "-D", "ws"],
    ] {
        beside(&both.alt, &both.git, args);
    }
    // and the detached HEAD is where it was, its tree as it was
    assert_eq!(ok(alt(&ours, &["rev-parse", "HEAD"])), at);
    assert_eq!(files(&ours), files(&theirs));
    for args in [
        &["branch"][..],
        &["status"],
        &["log", "--oneline", "-n", "1"],
    ] {
        beside(&ours, &theirs, args);
    }
    assert_eq!(last_logged(&ours), last_logged(&theirs));
}

#[test]
fn what_moves_a_detached_head_moves_no_branch() {
    let both = Both::new();
    let scene = crate::scene::Scene::new();
    let (ours, theirs) = with_workspace(&both, &scene);
    let main_at = ok(alt(&both.alt, &["rev-parse", "HEAD"]));
    ok(alt(&both.alt, &["branch", "topic", "origin/main"]));
    ok(git(&both.git, &["branch", "topic", "origin/main"]));
    let before = branches(&both.alt, true);
    assert_eq!(before, branches(&both.git, false));
    for (tree, twin) in [(&both.alt, &both.git), (&ours, &theirs)] {
        beside(tree, twin, &["checkout", "-q", "v1"]);
        for root in [tree, twin] {
            std::fs::write(root.join("d"), "d\n").unwrap();
        }
        let moves: [&[&str]; 7] = [
            &["add", "d"],
            &["commit", "-m", "d"],
            &["commit", "--amend", "-m", "d2"],
            &["cherry-pick", "topic"],
            &["revert", "--no-edit", "HEAD"],
            &["reset", "--hard", "HEAD~1"],
            &["merge", "--no-edit", "topic"],
        ];
        for args in moves {
            let (a, g) = (alt(tree, args), git(twin, args));
            assert_eq!(a.status.code(), Some(0), "{args:?}: {}", ended(&a).2);
            assert_eq!(g.status.code(), Some(0), "{args:?}");
            // every branch is where it was, by alt's count and by git's
            assert_eq!(branches(&both.alt, true), before, "{args:?}");
            assert_eq!(branches(&both.git, false), before, "{args:?}");
            let (head, theirs_head) = (
                alt(tree, &["rev-parse", "HEAD"]),
                git(twin, &["rev-parse", "HEAD"]),
            );
            assert_eq!(ok(head), ok(theirs_head), "{args:?}");
        }
        assert_eq!(last_logged(tree), last_logged(twin));
    }
    // the default tree's HEAD moved alone, and not the workspace's with it
    assert_ne!(ok(alt(&both.alt, &["rev-parse", "HEAD"])), main_at);
    let code = |o: Output| o.status.code();
    assert_eq!(code(alt(&ours, &["symbolic-ref", "-q", "HEAD"])), Some(1));
    assert_eq!(
        code(alt(&both.alt, &["symbolic-ref", "-q", "HEAD"])),
        Some(1)
    );
}

/// Where HEAD of the default tree points, or the commit it is at.
fn head_of(repo: &Path) -> String {
    let named = alt(repo, &["symbolic-ref", "-q", "HEAD"]);
    match named.status.success() {
        true => ok(named),
        false => ok(alt(repo, &["rev-parse", "HEAD"])),
    }
}

#[test]
fn undo_takes_back_a_detaching_checkout_and_a_commit_on_a_detached_head() {
    let both = Both::new();
    let repo = &both.alt;
    std::fs::write(repo.join("b"), "staged\n").unwrap();
    ok(alt(repo, &["add", "b"]));
    std::fs::write(repo.join("b"), "not staged\n").unwrap();
    std::fs::write(repo.join("n"), "new\n").unwrap();
    let index = || index_at(repo, &repo.join(".alt/index"));
    let was = (head_of(repo), index(), files(repo));
    assert_eq!(was.0, "refs/heads/main\n");
    ok(alt(repo, &["checkout", "-q", "v1"]));
    assert_ne!(head_of(repo), was.0);
    ok(alt(repo, &["undo"]));
    // HEAD on its branch again, the changes carried over still there
    assert_eq!((head_of(repo), index(), files(repo)), was);

    let branches_were = branches(repo, true);
    ok(alt(repo, &["checkout", "-q", "v1"]));
    let detached = head_of(repo);
    std::fs::write(repo.join("a"), "on v1\n").unwrap();
    ok(alt(repo, &["add", "a"]));
    ok(alt(repo, &["commit", "-m", "on v1"]));
    assert_ne!(head_of(repo), detached);
    ok(alt(repo, &["undo"]));
    // HEAD at the commit it was at, still detached; no branch moved
    assert_eq!(head_of(repo), detached);
    let v1 = ok(git(&both.git, &["rev-parse", "v1^{commit}"]));
    assert_eq!(detached, v1);
    assert_eq!(branches(repo, true), branches_were);
}

/// What `workspace add` and `git worktree add` say and end with, the trees
/// at `a/<name>` beside alt's repository and `g/<name>` beside git's.
fn added(
    both: &Both,
    scene: &crate::scene::Scene,
    name: &str,
    rest: &[&str],
) -> (Option<i32>, String, String) {
    let (ours, theirs) = (
        scene.path().join("a").join(name),
        scene.path().join("g").join(name),
    );
    let (ours, theirs) = (ours.to_str().unwrap(), theirs.to_str().unwrap());
    let detach: Vec<&str> = rest.iter().copied().filter(|a| *a == "--detach").collect();
    let named: Vec<&str> = rest.iter().copied().filter(|a| *a != "--detach").collect();
    let mut by_alt = vec!["workspace", "add", name, ours];
    by_alt.extend(&named);
    by_alt.extend(&detach);
    let mut by_git = vec!["worktree", "add"];
    by_git.extend(&detach);
    by_git.push(theirs);
    by_git.extend(&named);
    let (a, g) = (
        ended(&alt(&both.alt, &by_alt)),
        ended(&git(&both.git, &by_git)),
    );
    assert_eq!(a, g, "{rest:?}");
    a
}

#[test]
fn a_workspace_is_made_detached_as_git_makes_a_working_tree() {
    let both = Both::new();
    let scene = crate::scene::Scene::new();
    let cases: [(&str, &[&str], i32); 10] = [
        ("d1", &["--detach"], 0),
        ("d2", &["--detach", "v1"], 0),
        ("d3", &["HEAD~1"], 0),
        ("d4", &["v2"], 0),
        ("d5", &["--detach", "main"], 0),
        ("d6", &["origin/old"], 0),
        ("d7", &["--detach", "nosuch"], 128),
        ("d8", &["nosuch"], 128),
        ("d9", &["v1^{tree}"], 128),
        ("d11", &["--detach", "v1^{tree}"], 128),
    ];
    // a branch there is, and one made after the workspace
    ok(alt(&both.alt, &["branch", "side", "v1"]));
    ok(git(&both.git, &["branch", "side", "v1"]));
    for (name, rest, code) in cases {
        assert_eq!(added(&both, &scene, name, rest).0, Some(code), "{rest:?}");
    }
    added(&both, &scene, "d10", &["--detach", "side"]);
    added(&both, &scene, "b1", &["side"]);
    added(&both, &scene, "b2", &[]);
    // a branch named as the tree is there: it is checked out
    ok(alt(&both.alt, &["branch", "b3", "v1"]));
    ok(git(&both.git, &["branch", "b3", "v1"]));
    added(&both, &scene, "b3", &[]);
    for name in ["d1", "d2", "d3", "d4", "d5", "d6", "d10", "b1", "b2", "b3"] {
        let (ours, theirs) = (
            scene.path().join("a").join(name),
            scene.path().join("g").join(name),
        );
        assert_eq!(files(&ours), files(&theirs), "{name}");
        for args in [
            &["status"][..],
            &["branch"],
            &["log", "--oneline", "--decorate", "-n", "1"],
        ] {
            let (a, g) = (ended(&alt(&ours, args)), ended(&git(&theirs, args)));
            assert_eq!(a, g, "{name}: {args:?}");
        }
    }
    // the listing beside git's, the repository's own tree first
    let roots = |listed: String, root: &Path, trees: &Path| {
        let root = std::fs::canonicalize(root).unwrap();
        let trees = std::fs::canonicalize(trees).unwrap();
        let listed = listed.replace(trees.to_str().unwrap(), "<trees>");
        let listed = listed.replace(root.to_str().unwrap(), "<root>");
        listed
            .lines()
            .filter(|l| !l.starts_with("name "))
            .map(|l| format!("{l}\n"))
            .collect::<String>()
    };
    let porcelain = ok(alt(&both.alt, &["workspace", "list", "--porcelain"]));
    let theirs = ok(git(&both.git, &["worktree", "list", "--porcelain"]));
    assert_eq!(
        roots(porcelain, &both.alt, &scene.path().join("a")),
        roots(theirs, &both.git, &scene.path().join("g"))
    );
    assert_eq!(
        ok(alt(&both.alt, &["workspace", "list"])).lines().count(),
        11
    );
    let listed = ok(alt(&both.alt, &["workspace", "list", "--json"]));
    let d1 = listed
        .split("{\"name\"")
        .find(|w| w.contains("\"d1\""))
        .unwrap();
    let v_main = ok(alt(&both.alt, &["rev-parse", "main"]));
    assert!(d1.contains("\"branch\":null"), "{d1}");
    assert!(
        d1.contains(&format!("\"head\":\"{}\"", v_main.trim_end())),
        "{d1}"
    );
    let made = ok(alt(
        &both.alt,
        &[
            "workspace",
            "add",
            "j",
            scene.path().join("j").to_str().unwrap(),
            "v1",
            "--json",
        ],
    ));
    assert!(made.contains("\"branch\":null"), "{made}");
}
