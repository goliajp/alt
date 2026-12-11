//! The calls a script written for git makes, each run on a git repository
//! and with `alt` in place of `git` on an alt repository of the same
//! history: the same status, and the same output.

use std::path::{Path, PathBuf};
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok};
use crate::twin::{history, placed, second_tree, second_tree_on};

/// The pair on a branch `lane` with something to merge cleanly, something
/// to merge in conflict, a file changed and a file nothing tracks.
fn scene() -> Pair {
    let pair = history();
    pair.both(&["switch", "-c", "fresh", "main~3"]);
    pair.write("fresh", "fresh\n");
    pair.commit_all_at("feat: fresh", 1_700_000_010);
    pair.both(&["switch", "-c", "clash", "main"]);
    pair.write("a", "clash\n");
    pair.commit_all_at("feat: clash", 1_700_000_011);
    pair.both(&["switch", "-c", "lane", "main"]);
    pair.write("a", "lane\n");
    pair.commit_all_at("feat: lane", 1_700_000_012);
    pair
}

/// Where the calls run: the roots of the pair, the second tree of each,
/// and whether a call written for the first tree runs in the second.
struct Places<'a> {
    pair: &'a Pair,
    trees: (PathBuf, PathBuf),
    in_second: bool,
}

impl Places<'_> {
    /// The directory `place` names in the repository of one kind.
    fn there(&self, place: &str, root: &Path, tree: &Path) -> PathBuf {
        let (first, second) = match self.in_second {
            true => (tree, root),
            false => (root, tree),
        };
        match place {
            "top" => first.to_owned(),
            "sub" => first.join("d"),
            "tree" => second.to_owned(),
            "outside" => self.pair.alt.parent().unwrap().to_owned(),
            other => panic!("{other}"),
        }
    }

    /// Runs one line of the calls on both; what differed, where
    /// anything did.
    fn call(&self, line: &str, named: &[(&str, String)]) -> Option<String> {
        let mut parts = line.splitn(3, '|');
        let mut part = || parts.next().unwrap();
        let (compared, place, words) = (part(), part(), part());
        let fill = |word: &str| {
            let filled = |word: String, (name, value): &(&str, String)| word.replace(name, value);
            named.iter().fold(word.to_owned(), filled)
        };
        let args: Vec<String> = words.split(' ').map(fill).collect();
        let outside = self.pair.alt.parent().unwrap();
        let call = |run: fn(&Path, &[&str]) -> Output, dir: &Path, first: &str| {
            let rest = args[1..].iter().map(String::as_str);
            let at = ["-C", dir.to_str().unwrap(), first];
            run(outside, &at.into_iter().chain(rest).collect::<Vec<_>>())
        };
        // the one difference in what is asked: git's working trees are alt's workspaces
        let first = match args[0].as_str() {
            "worktree" => "workspace",
            other => other,
        };
        let (alt_tree, git_tree) = &self.trees;
        let said = call(alt, &self.there(place, &self.pair.alt, alt_tree), first);
        let git_said = call(git, &self.there(place, &self.pair.git, git_tree), &args[0]);
        let out = |o: &Output| placed(self.pair, &String::from_utf8_lossy(&o.stdout));
        // a workspace's lines name it, a line git has no counterpart of
        let alt_out = |o: &Output| {
            let unnamed = out(o)
                .split_inclusive('\n')
                .filter(|l| !l.starts_with("name "))
                .collect();
            match first {
                "workspace" => unnamed,
                _ => out(o),
            }
        };
        let same = said.status.code() == git_said.status.code()
            && (compared == "code" || alt_out(&said) == out(&git_said));
        (!same).then(|| {
            format!(
                "{line}\n  alt {:?} {:?}\n  git {:?} {:?}\n  alt said: {}",
                said.status.code(),
                out(&said),
                git_said.status.code(),
                out(&git_said),
                String::from_utf8_lossy(&said.stderr)
            )
        })
    }

    /// Runs every call; all of them must end and print as for git.
    fn run(&self) {
        let rev = |spec: &str| {
            let said = ok(git(&self.pair.git, &["rev-parse", spec]));
            said.trim().to_owned()
        };
        let named = [
            ("{first}", rev("main~4")),
            ("{short_first}", rev("main~4")[..9].to_owned()),
            ("{third}", rev("main~3")),
            ("{merge}", rev("main~2")),
            ("{worker}", rev("side~1")),
            ("<sp>", " ".to_owned()),
        ];
        let calls = include_str!("../fixtures/plumbing/calls.txt");
        let lines = calls.lines().filter(|line| !line.starts_with('#'));
        let results: Vec<Option<String>> = lines.map(|line| self.call(line, &named)).collect();
        let different: Vec<String> = results.iter().flatten().cloned().collect();
        assert!(
            different.is_empty(),
            "{} of {} differ:\n{}",
            different.len(),
            results.len(),
            different.join("\n")
        );
        assert_eq!(results.len(), 81);
    }
}

/// A file changed and a file nothing tracks in the tree at `root` of
/// each kind.
fn touched(alt_root: &Path, git_root: &Path) {
    for root in [alt_root, git_root] {
        std::fs::write(root.join("d/y"), "x\nchanged\n").unwrap();
        std::fs::write(root.join("loose"), "l\n").unwrap();
    }
}

#[test]
fn every_call_ends_and_prints_as_it_does_for_git() {
    let pair = scene();
    let trees = second_tree(&pair);
    touched(&pair.alt, &pair.git);
    for tree in [&trees.0, &trees.1] {
        std::fs::write(tree.join("loose"), "l\n").unwrap();
    }
    let in_second = false;
    let places = Places {
        pair: &pair,
        trees,
        in_second,
    };
    places.run();
}

/// The same calls with the two trees in each other's place: what a
/// script does in the first tree it does in a second one as for git.
#[test]
fn every_call_in_a_second_tree_ends_and_prints_as_it_does_for_git() {
    let pair = scene();
    pair.both(&["switch", "side"]);
    let trees = second_tree_on(&pair, "lane");
    touched(&trees.0, &trees.1);
    pair.write("loose", "l\n");
    let in_second = true;
    let places = Places {
        pair: &pair,
        trees,
        in_second,
    };
    places.run();
}
