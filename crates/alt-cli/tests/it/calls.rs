//! The calls a script written for git makes, each run on a git repository
//! and with `alt` in place of `git` on an alt repository of the same
//! history: the same status, and the same output.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok};
use crate::twin::{history, placed, second_tree};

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

#[test]
fn every_call_ends_and_prints_as_it_does_for_git() {
    let pair = scene();
    let (alt_tree, git_tree) = second_tree(&pair);
    pair.write("d/y", "x\nchanged\n");
    pair.write("loose", "l\n");
    std::fs::write(alt_tree.join("loose"), "l\n").unwrap();
    std::fs::write(git_tree.join("loose"), "l\n").unwrap();
    let outside = pair.alt.parent().unwrap().to_owned();
    let rev = |spec: &str| ok(git(&pair.git, &["rev-parse", spec])).trim().to_owned();
    let named = [
        ("{first}", rev("main~4")),
        ("{short_first}", rev("main~4")[..9].to_owned()),
        ("{third}", rev("main~3")),
        ("{merge}", rev("main~2")),
        ("{worker}", rev("side~1")),
        ("<sp>", " ".to_owned()),
    ];
    let calls = include_str!("../fixtures/plumbing/calls.txt");
    let mut different = Vec::new();
    let mut run = 0;
    for line in calls.lines().filter(|line| !line.starts_with('#')) {
        let mut parts = line.splitn(3, '|');
        let (compared, place, words) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let args: Vec<String> = words
            .split(' ')
            .map(|word| {
                named.iter().fold(word.to_owned(), |word, (name, value)| {
                    word.replace(name, value)
                })
            })
            .collect();
        let there = |root: &Path, tree: &Path| match place {
            "top" => root.to_owned(),
            "sub" => root.join("d"),
            "tree" => tree.to_owned(),
            "outside" => outside.clone(),
            other => panic!("{other}"),
        };
        let call = |run: fn(&Path, &[&str]) -> Output, dir: &Path, first: &str| {
            let rest = args[1..].iter().map(String::as_str);
            let words: Vec<&str> = ["-C", dir.to_str().unwrap(), first]
                .into_iter()
                .chain(rest)
                .collect();
            run(&outside, &words)
        };
        // the one difference in what is asked: git's working trees are alt's workspaces
        let trees = args[0] == "worktree";
        let said = call(
            alt,
            &there(&pair.alt, &alt_tree),
            if trees { "workspace" } else { &args[0] },
        );
        let git_said = call(git, &there(&pair.git, &git_tree), &args[0]);
        let out = |o: &Output| placed(&pair, &String::from_utf8_lossy(&o.stdout));
        let same = said.status.code() == git_said.status.code()
            && (compared == "code" || out(&said) == out(&git_said));
        if !same {
            different.push(format!(
                "{line}\n  alt {:?} {:?}\n  git {:?} {:?}\n  alt said: {}",
                said.status.code(),
                out(&said),
                git_said.status.code(),
                out(&git_said),
                String::from_utf8_lossy(&said.stderr)
            ));
        }
        run += 1;
    }
    assert!(
        different.is_empty(),
        "{} of {run} differ:\n{}",
        different.len(),
        different.join("\n")
    );
    assert_eq!(run, 81);
}
