//! A workspace named from outside its tree, where the tree registered for
//! it is another's now: nothing reads or writes that tree as this one's,
//! run by itself or by the daemon, and the commands that show or end such
//! a registration still do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::like_git::{Pair, alt, alt_daemon, alt_served, fails, git, ok, told};
use crate::twin::{given_to_another, history, second_tree};

type Run = fn(&Path, &[&str]) -> Output;

const RUNS: [Run; 2] = [alt, alt_served];

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Every file under `dir` with its bytes; a directory has none.
fn bytes(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.insert(path.clone(), None);
                dirs.push(path);
            } else {
                let content = std::fs::read(&path).unwrap();
                found.insert(path, Some(content));
            }
        }
    }
    found
}

/// `args` in the workspace `wt`, named.
fn in_wt<'a>(args: &[&'a str]) -> Vec<&'a str> {
    [&["--workspace", "wt"], args].concat()
}

/// A repository whose `wt` is registered where the workspace `named` of
/// another is, with work there that is not committed; and the tree.
fn foreign(named: &str) -> (Pair, PathBuf) {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    ok(alt(&pair.alt, &["branch", "free"]));
    given_to_another(&pair, &tree, named);
    std::fs::write(tree.join("a"), "not committed\n").unwrap();
    (pair, std::fs::canonicalize(tree).unwrap())
}

/// How a removal of `wt` takes the tree that is there: a tree the other
/// repository has registered, one that bears the name `wt` without that,
/// and any other.
const LEAVES: &str = "leave that tree as it is and run";
const AWAY: &str = "move that tree away, then run";
const REFUSES: &str = "run its removal, which refuses that tree and leaves it as it is";

/// What a command in `wt` is refused with where at `tree` is `what`, and
/// `how` the workspace is dropped then.
fn unlinked(tree: &Path, what: &str, how: &str) -> String {
    let tree = tree.display();
    format!(
        "fatal: the tree at '{tree}' is not the tree of workspace 'wt' of this repository: {what}\n\
         hint: where the tree of 'wt' or this repository was moved, run: \
         alt workspace repair <path of the tree now>\n\
         hint: to drop the workspace instead, {how}: alt workspace remove 'wt'\n"
    )
}

/// [`unlinked`], for the tree of the workspace `named` of the repository
/// at `root`.
fn refusal(tree: &Path, named: &str, root: &Path, how: &str) -> String {
    let root = root.display();
    let what = format!("it is the tree of workspace '{named}' of the repository at '{root}'");
    unlinked(tree, &what, how)
}

/// Drops `wt`, which a removal refuses the tree there for and does.
fn dropped_and_refused(root: &Path) {
    let said = fails(alt(root, &["workspace", "remove", "wt"]), 128);
    assert!(said.contains("cannot remove working tree"), "{said}");
    assert!(!root.join(".alt/workspaces/wt").exists());
}

#[test]
fn the_tree_of_another_repository_is_neither_read_nor_written_through_a_name() {
    for run in RUNS {
        for named in ["wt", "theirs"] {
            let (pair, tree) = foreign(named);
            let registered = pair.alt.join(".alt/workspaces/wt");
            let before = (bytes(&tree), bytes(&registered));
            let listing = ["workspace", "list", "--porcelain"];
            let listed = ok(alt(&pair.alt, &listing));
            let said = refusal(&tree, named, &tree.with_file_name("other"), LEAVES);
            for args in [
                &["reset", "--hard"][..],
                &["switch", "free"],
                &["restore", "a"],
                &["add", "."],
                &["stash"],
                &["status"],
                &["diff"],
                &["log"],
                &["rev-parse", "HEAD"],
            ] {
                let ran = run(&pair.alt, &in_wt(args));
                assert_eq!(told(&fails(ran, 128)), said, "{args:?}");
                assert_eq!(bytes(&tree), before.0, "{args:?}");
                assert_eq!(bytes(&registered), before.1, "{args:?}");
            }
            let refused = run(&pair.alt, &in_wt(&["switch", "free", "--json"]));
            let error = fails(refused, 128);
            let error = alt_json::from_slice::<alt_json::Value>(error.as_bytes()).unwrap();
            assert_eq!(error["error"]["kind"], "workspace_unlinked");
            assert_eq!(error["error"]["outcome"], "not_applied");
            assert_eq!(ok(alt(&pair.alt, &listing)), listed);
        }
    }
}

/// The commands no daemon runs.
#[test]
fn what_runs_by_itself_is_refused_too() {
    let (pair, tree) = foreign("theirs");
    let before = bytes(&tree);
    let said = refusal(&tree, "theirs", &tree.with_file_name("other"), LEAVES);
    let beside = tree.with_file_name("beside");
    for args in [
        &["ls-files"][..],
        &["show", "HEAD"],
        &["rebase", "main"],
        &["fsck"],
        &["workspace", "add", "more", text(&beside), "free"],
    ] {
        let ran = alt(&pair.alt, &in_wt(args));
        assert_eq!(told(&fails(ran, 128)), said, "{args:?}");
    }
    assert_eq!(bytes(&tree), before);
    assert!(!beside.exists());
}

/// A repository of its own made where the tree was is another's as well.
#[test]
fn a_repository_where_the_tree_was_is_left_as_it_is() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        std::fs::remove_dir_all(&tree).unwrap();
        ok(alt(pair.alt.parent().unwrap(), &["init", text(&tree)]));
        std::fs::write(tree.join("a"), "theirs\n").unwrap();
        let tree = std::fs::canonicalize(tree).unwrap();
        let before = bytes(&tree);
        let ran = run(&pair.alt, &in_wt(&["reset", "--hard"]));
        assert_eq!(
            told(&fails(ran, 128)),
            refusal(&tree, "default", &tree, REFUSES)
        );
        dropped_and_refused(&pair.alt);
        assert_eq!(bytes(&tree), before);
    }
}

/// So is a git repository, which has no `.alt`: no tree made for a
/// workspace has a `.git` alone.
#[test]
fn a_git_repository_where_the_tree_was_is_left_as_it_is() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        std::fs::remove_dir_all(&tree).unwrap();
        ok(git(
            pair.alt.parent().unwrap(),
            &["init", "-q", text(&tree)],
        ));
        std::fs::write(tree.join("a"), "theirs\n").unwrap();
        let tree = std::fs::canonicalize(tree).unwrap();
        let said = unlinked(&tree, "a git repository is there", REFUSES);
        for linked in [false, true] {
            if linked {
                // a worktree or a submodule has a file there
                std::fs::remove_dir_all(tree.join(".git")).unwrap();
                std::fs::write(tree.join(".git"), "gitdir: /elsewhere\n").unwrap();
            }
            let before = bytes(&tree);
            for args in [&["reset", "--hard"][..], &["status"], &["log"]] {
                let ran = run(&pair.alt, &in_wt(args));
                assert_eq!(told(&fails(ran, 128)), said, "{args:?}");
            }
            assert_eq!(bytes(&tree), before);
        }
        let before = bytes(&tree);
        dropped_and_refused(&pair.alt);
        assert_eq!(bytes(&tree), before);
    }
}

/// The repository was moved and the tree still names its old place: a
/// repair, as told, has the workspace named as before.
#[test]
fn a_moved_repository_uses_the_tree_once_it_is_repaired() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let tree = std::fs::canonicalize(tree).unwrap();
        let before = std::fs::canonicalize(&pair.alt).unwrap();
        let root = before.with_file_name("moved");
        std::fs::rename(&before, &root).unwrap();
        std::fs::write(tree.join("s"), "changed\n").unwrap();
        let said = refusal(&tree, "wt", &before, AWAY);
        for args in [&["status"][..], &["reset", "--hard"]] {
            assert_eq!(told(&fails(run(&root, &in_wt(args)), 128)), said);
        }
        assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"changed\n");
        ok(alt(&root, &["workspace", "repair", text(&tree)]));
        assert_eq!(ok(run(&root, &in_wt(&["status", "-s"]))), " M s\n");
    }
}

/// The other repository is not where the tree says: a removal refuses
/// the tree, which bears the name, until it is moved away, as told.
#[test]
fn a_tree_whose_repository_is_not_there_is_moved_away_before_a_removal() {
    let (pair, tree) = foreign("wt");
    let other = tree.with_file_name("other");
    std::fs::rename(&other, tree.with_file_name("unplugged")).unwrap();
    let before = bytes(&tree).into_values().collect::<Vec<_>>();
    let ran = alt(&pair.alt, &in_wt(&["reset", "--hard"]));
    let said = refusal(&tree, "wt", &other, AWAY);
    assert_eq!(told(&fails(ran, 128)), said);
    fails(alt(&pair.alt, &["workspace", "remove", "wt"]), 128);
    assert!(pair.alt.join(".alt/workspaces/wt").exists());
    let away = tree.with_file_name("away");
    std::fs::rename(&tree, &away).unwrap();
    ok(alt(&pair.alt, &["workspace", "remove", "wt"]));
    assert!(!pair.alt.join(".alt/workspaces/wt").exists());
    let kept = bytes(&away).into_values().collect::<Vec<_>>();
    assert_eq!(kept, before);
}

/// A removal run in a moved tree names the store by its whole path: the
/// one in the repository is no path from there.
#[test]
fn a_removal_run_outside_the_repository_names_the_store_in_full() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let moved = tree.with_file_name("moved");
    std::fs::rename(&tree, &moved).unwrap();
    ok(alt(&pair.alt, &["workspace", "add", "second", text(&tree)]));
    let kept = std::fs::canonicalize(pair.alt.join(".alt/workspaces/wt")).unwrap();
    let said = fails(alt(&moved, &["workspace", "remove", "wt"]), 128);
    let end = format!("does not point back to '{}'\n", kept.display());
    assert!(told(&said).ends_with(&end), "{said}");
}

/// Another workspace of the same repository is another as well.
#[test]
fn the_tree_of_another_workspace_of_the_repository_is_left_as_it_is() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        std::fs::remove_dir_all(&tree).unwrap();
        ok(alt(&pair.alt, &["workspace", "add", "second", text(&tree)]));
        std::fs::write(tree.join("a"), "not committed\n").unwrap();
        let tree = std::fs::canonicalize(tree).unwrap();
        let root = std::fs::canonicalize(&pair.alt).unwrap();
        let before = bytes(&tree);
        let ran = run(&pair.alt, &in_wt(&["reset", "--hard"]));
        assert_eq!(
            told(&fails(ran, 128)),
            refusal(&tree, "second", &root, REFUSES)
        );
        assert_eq!(bytes(&tree), before);
        let named = ["--workspace", "second", "status", "-s"];
        assert_eq!(ok(run(&pair.alt, &named)), " M a\n");
    }
}

/// Run in the tree of the workspace, which was moved, with another's
/// where it was: that one is not written, and a repair links the moved.
#[test]
fn a_moved_tree_does_not_write_what_stands_where_it_was() {
    for direct in [true, false] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let moved = tree.with_file_name("moved");
        std::fs::rename(&tree, &moved).unwrap();
        std::fs::create_dir(&tree).unwrap();
        given_to_another(&pair, &tree, "wt");
        let tree = std::fs::canonicalize(tree).unwrap();
        let before = bytes(&tree);
        let said = refusal(&tree, "wt", &tree.with_file_name("other"), LEAVES);
        let run = |args: &[&str]| match direct {
            true => alt(&moved, args),
            false => alt_daemon(&moved, args),
        };
        for args in [&["reset", "--hard"][..], &["status"]] {
            assert_eq!(told(&fails(run(args), 128)), said, "{args:?}");
        }
        assert_eq!(bytes(&tree), before);
        // the store is checked and no tree read
        ok(run(&["fsck"]));
        ok(run(&["workspace", "repair"]));
        assert_eq!(ok(run(&["status", "-s"])), "");
        ok(run(&["reset", "--hard"]));
        assert_eq!(bytes(&tree), before);
    }
}

/// `list`, `repair` and `remove` do what they do from the repository,
/// with the workspace named or not.
#[test]
fn the_registration_is_shown_and_ended_as_ever() {
    for named in ["wt", "theirs"] {
        let (pair, tree) = foreign(named);
        let before = bytes(&tree);
        let registered = pair.alt.join(".alt/workspaces/wt");
        let kept = bytes(&registered);
        let listed = ok(alt(&pair.alt, &["workspace", "list"]));
        assert_eq!(crate::like_git::workspaces(&listed), ["default", "wt"]);
        let in_named = ok(alt(&pair.alt, &in_wt(&["workspace", "list"])));
        assert_eq!(crate::like_git::workspaces(&in_named), ["default", "wt"]);
        let repair = ["workspace", "repair"];
        let said = fails(alt(&pair.alt, &repair), 1);
        let why = match named {
            "wt" => ".alt file does not belong to this workspace",
            _ => ".alt file names a different workspace",
        };
        let shown = tree.display();
        assert!(
            said.starts_with(&format!("error: {why}: {shown}/.alt\n")),
            "{said}"
        );
        let in_named = fails(alt(&pair.alt, &in_wt(&repair)), 1);
        assert_eq!(told(&in_named), told(&said));
        assert_eq!(bytes(&registered), kept);

        let args = in_wt(&["workspace", "remove", "wt"]);
        let args = if named == "wt" { &args[..] } else { &args[2..] };
        ok(alt(&pair.alt, args));
        assert!(!registered.exists());
        assert_eq!(bytes(&tree), before);
        let status = ok(alt(&tree, &["status", "-s"]));
        assert_eq!(status, " M a\nA  new\n");
    }
}

/// A tree that is this workspace's, one that is gone and one that does
/// not say whose it is are taken as they are.
#[test]
fn a_tree_that_names_no_other_is_used_as_ever() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let changed = || std::fs::write(tree.join("s"), "changed\n").unwrap();
        let whole = |args: &[&str]| ok(run(&pair.alt, &in_wt(args)));
        for lost in [false, true] {
            if lost {
                std::fs::remove_file(tree.join(".alt")).unwrap();
            }
            changed();
            assert_eq!(whole(&["status", "-s"]), " M s\n", "{lost}");
            whole(&["reset", "--hard"]);
            assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"s\n", "{lost}");
        }
        // what does not read as a marker says nothing either
        std::fs::write(tree.join(".alt"), "nothing").unwrap();
        changed();
        whole(&["reset", "--hard"]);
        assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"s\n");

        std::fs::remove_dir_all(&tree).unwrap();
        assert_eq!(
            whole(&["log", "-n", "1", "--format=%s"]),
            "feat: lane work\n"
        );
        // the client refuses the write before it asks a daemon
        let scanned = run(&pair.alt, &in_wt(&["status", "-s"]));
        let written = alt(&pair.alt, &in_wt(&["reset", "--hard"]));
        for ran in [scanned, written] {
            let said = fails(ran, 128);
            assert!(said.contains("No such file or directory"), "{said}");
        }
        assert!(!tree.exists());
    }
}

/// The repository and the tree are the same by whatever path each names
/// the other and the command is run in.
#[test]
fn paths_through_symbolic_links_name_the_same_tree() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let scene = std::fs::canonicalize(pair.alt.parent().unwrap()).unwrap();
        let link = scene.join("link");
        std::os::unix::fs::symlink(&scene, &link).unwrap();
        let name = |path: &Path| path.file_name().unwrap().to_owned();
        let (root, tree) = (name(&pair.alt), scene.join(name(&tree)));
        let linked = link.join(name(&tree));
        let (meta, marker) = (pair.alt.join(".alt/workspaces/wt/meta"), tree.join(".alt"));
        for (kept, named) in [
            (&tree, scene.join(&root)),
            (&linked, scene.join(&root)),
            (&tree, link.join(&root)),
            (&linked, link.join(&root)),
        ] {
            std::fs::write(&meta, text(kept)).unwrap();
            std::fs::write(&marker, format!("{}\nwt\n", text(&named))).unwrap();
            for from in [&scene, &link] {
                let from = from.join(&root);
                std::fs::write(tree.join("s"), "changed\n").unwrap();
                assert_eq!(ok(run(&from, &in_wt(&["status", "-s"]))), " M s\n");
                assert_eq!(
                    ok(run(&from, &in_wt(&["log", "-n", "1", "--format=%s"]))),
                    "feat: lane work\n"
                );
                ok(run(&from, &in_wt(&["reset", "--hard"])));
                assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"s\n");
            }
        }
    }
}

/// The tree is replaced after the command found it to be its own, while
/// it waits for the lock of the workspace: it is looked at once more
/// under the lock.
#[test]
#[cfg(debug_assertions)]
fn a_tree_replaced_while_the_lock_is_waited_for_is_not_written() {
    for direct in [true, false] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let hold = pair.alt.with_file_name("hold");
        let mut reset = crate::alt_command();
        reset
            .current_dir(&pair.alt)
            .env(
                "ALT_HOLD_AT",
                format!("workspace-locked:{}", hold.display()),
            )
            .args(in_wt(&["reset", "--hard"]))
            .stdout(alt_os::process::Stdio::piped())
            .stderr(alt_os::process::Stdio::piped());
        match direct {
            true => reset.env("ALT_NO_DAEMON", "1"),
            false => reset.env("ALT_DAEMON_IDLE_MS", "1500"),
        };
        let mut reset = reset.spawn().unwrap();
        while !hold.exists() {
            let ended = reset.try_wait().unwrap();
            assert!(
                ended.is_none(),
                "it ended before it had the lock: {ended:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let lock = std::fs::File::open(pair.alt.join(".alt/workspaces/wt/write.lock")).unwrap();
        let free = alt_os::lock::try_acquire(&lock, alt_os::lock::Mode::Exclusive).unwrap();
        assert!(!free, "it is not locked yet");
        drop(lock);
        given_to_another(&pair, &tree, "wt");
        std::fs::write(tree.join("a"), "not committed\n").unwrap();
        let tree = std::fs::canonicalize(tree).unwrap();
        let before = bytes(&tree);
        std::fs::remove_file(&hold).unwrap();
        let said = fails(reset.wait_with_output().unwrap(), 128);
        let other = tree.with_file_name("other");
        assert_eq!(
            told(&said),
            refusal(&tree, "wt", &other, LEAVES),
            "{direct}"
        );
        assert_eq!(bytes(&tree), before);
    }
}
