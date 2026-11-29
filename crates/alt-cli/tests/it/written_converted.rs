//! A file a command writes is converted as the tree it leaves asks, the
//! way git writes it, and its stat is recorded only where a scan finds
//! in it the blob the index names: `status` says of the files what a
//! scan that knows nothing of them says. Where the command changes an
//! attribute file, git leaves a file it had no cause to write as the
//! attribute file before had it; alt writes it again.

use crate::like_git::git;
use crate::scan_daemon::{run, write};
use crate::written_unstaged::listed;

/// The same commands for git and for alt, each in a tree of its own.
pub(crate) struct Both {
    _dir: alt_os::temp::TempDir,
    pub(crate) git: std::path::PathBuf,
    pub(crate) alt: std::path::PathBuf,
}

impl Both {
    pub(crate) fn new() -> Both {
        // what a checkout records does not depend on how fast it wrote
        crate::scan_daemon::ticks_apart();
        let dir = alt_os::temp::tempdir().unwrap();
        let (by_git, by_alt) = (dir.path().join("git"), dir.path().join("alt"));
        for tree in [&by_git, &by_alt] {
            std::fs::create_dir(tree).unwrap();
        }
        assert!(
            git(&by_git, &["init", "-q", "-b", "main", "."])
                .status
                .success()
        );
        run(&by_alt, &["init"], false);
        Both {
            _dir: dir,
            git: by_git,
            alt: by_alt,
        }
    }

    pub(crate) fn write(&self, path: &str, body: &str) {
        write(&self.git, path, body);
        write(&self.alt, path, body);
    }

    pub(crate) fn remove(&self, path: &str) {
        std::fs::remove_file(self.git.join(path)).unwrap();
        std::fs::remove_file(self.alt.join(path)).unwrap();
    }

    pub(crate) fn run(&self, args: &[&str]) {
        let by_git = git(&self.git, args);
        assert!(
            by_git.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&by_git.stderr)
        );
        let plain: Vec<&str> = args.iter().copied().filter(|arg| *arg != "-q").collect();
        run(&self.alt, &plain, false);
    }

    pub(crate) fn commit(&self, message: &str) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "-m", message]);
    }

    /// Has both hold `path` as alt holds it, byte for byte as git does.
    fn same_file(&self, path: &str, at: &str) -> Vec<u8> {
        let by_git = std::fs::read(self.git.join(path)).ok();
        let by_alt = std::fs::read(self.alt.join(path)).ok();
        assert_eq!(by_alt, by_git, "{path} {at}");
        by_alt.unwrap_or_default()
    }

    /// What git holds at `path`, and what alt holds there.
    pub(crate) fn file_of_each(&self, path: &str) -> (Vec<u8>, Vec<u8>) {
        let of = |tree: &std::path::Path| std::fs::read(tree.join(path)).unwrap();
        (of(&self.git), of(&self.alt))
    }

    /// What git lists as changed and not staged once it has forgotten
    /// every stat, which is what alt is to list whatever it recorded.
    fn same_unstaged(&self, at: &str) -> Vec<String> {
        let (by_git, by_alt) = self.unstaged_of_each(at);
        assert_eq!(by_alt, by_git, "{at}");
        by_alt
    }

    /// What git lists as changed and not staged once it has forgotten
    /// every stat, and what alt lists, by what it recorded and without.
    pub(crate) fn unstaged_of_each(&self, at: &str) -> (Vec<String>, Vec<String>) {
        let refreshed = git(&self.git, &["rm", "-r", "-q", "--cached", "."]);
        assert!(refreshed.status.success());
        assert!(git(&self.git, &["reset", "-q"]).status.success());
        let by_git = git(&self.git, &["diff", "--name-only"]);
        let by_git = String::from_utf8(by_git.stdout).unwrap();
        let mut by_git: Vec<String> = by_git.lines().map(str::to_owned).collect();
        by_git.sort();
        let by_alt = listed(&run(&self.alt, &["status", "--json"], false), "unstaged");
        let reread = run(&self.alt, &["status", "--no-stat", "--json"], false);
        assert_eq!(listed(&reread, "unstaged"), by_alt, "read again {at}");
        (by_git, by_alt)
    }
}

/// A tree whose files are written with CRLF by the attribute file its
/// second commit adds, checked out afresh so that they are.
fn crlf_since_the_second_commit() -> Both {
    let both = Both::new();
    both.write("plain.txt", "p\n");
    both.write("kept.txt", "k\n");
    both.write("sub/deep.txt", "d\n");
    both.commit("first");
    both.write(".gitattributes", "* text eol=crlf\n");
    both.write("plain.txt", "p\nsecond\n");
    both.write("sub/deep.txt", "d\nsecond\n");
    both.commit("second");
    for path in ["plain.txt", "kept.txt", "sub/deep.txt"] {
        both.remove(path);
    }
    both.run(&["reset", "-q", "--hard"]);
    assert_eq!(both.same_file("plain.txt", "afresh"), b"p\r\nsecond\r\n");
    assert_eq!(both.same_file("kept.txt", "afresh"), b"k\r\n");
    assert!(both.same_unstaged("afresh").is_empty());
    both
}

const ALL: [&str; 4] = [".gitattributes", "plain.txt", "kept.txt", "sub/deep.txt"];

fn same_files(both: &Both, paths: &[&str], at: &str) {
    for path in paths {
        both.same_file(path, at);
    }
}

/// A file whose entry the command left while it changed the attribute
/// file above: git has it end its lines as before, alt as a checkout of
/// the tree the command leaves does.
fn left_by_git_written_by_alt(both: &Both, path: &str, by_git: &str, by_alt: &str) {
    let (git, alt) = both.file_of_each(path);
    assert_eq!(git, by_git.as_bytes(), "{path} as git leaves it");
    assert_eq!(alt, by_alt.as_bytes(), "{path} as alt writes it");
}

#[test]
fn a_reset_to_a_commit_without_the_attribute_file_writes_as_that_commit_asks() {
    let both = crlf_since_the_second_commit();
    both.run(&["reset", "-q", "--hard", "HEAD~1"]);
    let written = [".gitattributes", "plain.txt", "sub/deep.txt"];
    same_files(&both, &written, "after the reset");
    assert_eq!(both.same_file("plain.txt", "after the reset"), b"p\n");
    assert_eq!(both.same_file(".gitattributes", "after the reset"), b"");
    // what the reset had no cause to write: git leaves it ending its
    // lines as the attribute file that is gone had it, and lists it
    // once it reads it; alt writes it as the commit asks and lists none
    left_by_git_written_by_alt(&both, "kept.txt", "k\r\n", "k\n");
    let (by_git, by_alt) = both.unstaged_of_each("after the reset");
    assert_eq!(by_git, ["kept.txt"]);
    assert_eq!(by_alt, [""; 0]);
}

#[test]
fn files_restored_from_a_commit_are_written_as_the_tree_left_asks() {
    let both = crlf_since_the_second_commit();
    // the attribute file stays: what comes from the first commit ends
    // its lines as it asks
    both.run(&["restore", "--source", "HEAD~1", "--", "plain.txt", "sub"]);
    same_files(&both, &ALL, "files of the first commit");
    assert_eq!(both.same_file("plain.txt", "restored"), b"p\r\n");
    let changed = ["plain.txt", "sub/deep.txt"];
    assert_eq!(both.same_unstaged("files of the first commit"), changed);
    // with the attribute file of the first commit, which is none
    // the attribute file leaves the tree and stays in the index, by
    // which the files that come with it are written still
    both.run(&["restore", "--source", "HEAD~1", "--", "."]);
    // by which a file that stays ends its lines as it did
    same_files(&both, &ALL, "all of the first commit");
    assert_eq!(both.same_file("plain.txt", "all restored"), b"p\r\n");
    assert_eq!(both.same_file(".gitattributes", "all restored"), b"");
    let listed = run(&both.alt, &["status", "--json"], false);
    let reread = run(&both.alt, &["status", "--no-stat", "--json"], false);
    assert_eq!(listed, reread);
}

#[test]
fn a_switch_between_branches_that_differ_in_the_attribute_file_is_as_gits() {
    let both = crlf_since_the_second_commit();
    both.run(&["switch", "-q", "-c", "lf"]);
    both.write(".gitattributes", "* text eol=lf\n");
    both.write("plain.txt", "p\nthird\n");
    both.commit("third");
    both.same_unstaged("on the branch that ends lines with LF");
    both.run(&["switch", "-q", "main"]);
    same_files(&both, &ALL, "back on main");
    assert_eq!(both.same_file("plain.txt", "back"), b"p\r\nsecond\r\n");
    both.same_unstaged("back on main");
    both.run(&["switch", "-q", "lf"]);
    same_files(&both, &[".gitattributes", "plain.txt"], "on lf again");
    assert_eq!(both.same_file("plain.txt", "on lf again"), b"p\nthird\n");
    // the same blob on both branches: neither lists it, git as it was
    // written for main and alt as lf asks
    left_by_git_written_by_alt(&both, "kept.txt", "k\r\n", "k\n");
    left_by_git_written_by_alt(&both, "sub/deep.txt", "d\r\nsecond\r\n", "d\nsecond\n");
    assert_eq!(both.same_unstaged("on lf again"), [""; 0]);
}

#[test]
fn a_blob_stored_with_crlf_at_a_text_path_is_listed_after_it_is_written() {
    let both = Both::new();
    both.write(".gitattributes", "* -text\n");
    both.write("crlf.txt", "a\r\nb\r\n");
    both.write("other.txt", "o\n");
    both.commit("stored with CRLF");
    both.write(".gitattributes", "* text\n");
    both.run(&["add", ".gitattributes"]);
    both.run(&["commit", "-q", "-m", "text"]);
    // what was recorded of the file went by the attribute file before
    run(&both.alt, &["status", "--no-stat"], false);
    assert_eq!(both.same_unstaged("committed"), ["crlf.txt"]);
    both.remove("crlf.txt");
    both.run(&["restore", "--", "crlf.txt"]);
    assert_eq!(both.same_file("crlf.txt", "restored"), b"a\r\nb\r\n");
    // git and alt write what is stored, which is not what either stores
    // of such a file: it is listed, by its stat or without
    assert_eq!(both.same_unstaged("restored"), ["crlf.txt"]);
}

#[test]
fn a_stash_that_changes_the_attribute_file_brings_its_files_back_under_it() {
    let both = crlf_since_the_second_commit();
    both.write(".gitattributes", "* text eol=lf\n");
    both.write("plain.txt", "p\nsecond\nmore\n");
    both.run(&["stash"]);
    same_files(&both, &ALL, "stashed");
    both.same_unstaged("stashed");
    both.run(&["stash", "pop"]);
    same_files(&both, &[".gitattributes", "plain.txt"], "brought back");
    // a file the stash does not hold, beneath the attribute file it does
    left_by_git_written_by_alt(&both, "kept.txt", "k\r\n", "k\n");
    both.same_unstaged("brought back");
}
