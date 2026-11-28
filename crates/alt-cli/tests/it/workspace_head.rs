//! `HEAD` in a workspace is the head of that workspace: every command
//! that takes a commit is run in a second tree with `HEAD`, `HEAD~1`,
//! `HEAD^{commit}` and `@`, beside git in a worktree of the same history.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok};
use crate::twin::{history, placed, second_tree};

const SPELLINGS: [&str; 4] = ["HEAD", "HEAD~1", "HEAD^{commit}", "@"];

/// `words` with `spelling` for each `{}` and `n` for each `{n}`.
fn filled(words: &[&str], spelling: &str, n: usize) -> Vec<String> {
    let fill = |word: &&str| word.replace("{}", spelling).replace("{n}", &n.to_string());
    words.iter().map(fill).collect()
}

fn run(program: fn(&Path, &[&str]) -> Output, tree: &Path, words: &[String]) -> Output {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    program(tree, &words)
}

/// The status and the standard output of `o`, the names of the pair made one.
fn said(pair: &Pair, o: &Output) -> (Option<i32>, String) {
    let out = String::from_utf8_lossy(&o.stdout);
    (o.status.code(), placed(pair, &out))
}

/// One row to a command and a spelling: `same`, or what each said.
struct Table(Vec<String>, usize);

impl Table {
    fn row(&mut self, words: &[String], same: bool, told: String) {
        let line = words.join(" ");
        println!("{} | {line}", if same { "same" } else { "DIFFERS" });
        self.1 += 1;
        if !same {
            self.0.push(format!("{line}\n{told}"));
        }
    }

    fn end(self, least: usize) {
        let Table(different, rows) = self;
        assert!(
            different.is_empty(),
            "{} of {rows} differ:\n{}",
            different.len(),
            different.join("\n")
        );
        assert!(rows >= least, "{rows}");
    }
}

#[test]
fn a_reading_command_in_a_second_tree_means_the_head_of_that_tree() {
    let pair = history();
    let (alt_tree, git_tree) = second_tree(&pair);
    let commands: [&[&str]; 37] = [
        &["rev-parse", "{}"],
        &["rev-parse", "--short", "{}"],
        &["rev-parse", "--verify", "--quiet", "{}"],
        &["rev-parse", "{}:s"],
        &["rev-parse", "--abbrev-ref", "{}"],
        &["rev-parse", "--symbolic-full-name", "{}"],
        &["rev-list", "-n", "2", "{}"],
        &["rev-list", "main~3..{}"],
        &["rev-list", "--count", "{}"],
        &["rev-list", "{}", "^main~3"],
        &["rev-list", "--first-parent", "--parents", "{}"],
        &["merge-base", "{}", "main~3"],
        &["merge-base", "--is-ancestor", "{}", "main~1"],
        &["merge-base", "--is-ancestor", "main", "{}"],
        &["cat-file", "-e", "{}"],
        &["cat-file", "-t", "{}"],
        &["cat-file", "-p", "{}"],
        &["cat-file", "-p", "{}:s"],
        &["log", "-1", "--format=%H", "{}"],
        &["log", "--format=%H %s", "main~3..{}"],
        &["log", "--oneline", "-n", "2", "{}"],
        &["log", "--name-only", "--format=%h", "-1", "{}"],
        &["log", "--first-parent", "--format=%h", "{}"],
        &["show", "-s", "--format=%H", "{}"],
        &["show", "--format=", "--name-only", "{}"],
        &["show", "--format=", "--name-status", "{}"],
        &["show", "{}:s"],
        &["diff", "--name-only", "{}", "main"],
        &["diff", "--name-status", "main", "{}"],
        &["diff", "--name-only", "{}"],
        &["diff", "--cached", "--name-only", "{}"],
        &["diff", "{}", "main~3", "--", "a"],
        &["for-each-ref", "--format=%(HEAD) %(refname)", "refs/heads"],
        &["symbolic-ref", "HEAD"],
        &["symbolic-ref", "--short", "-q", "HEAD"],
        &["status", "--porcelain"],
        &["log", "-1", "--format=%H"],
    ];
    std::fs::write(alt_tree.join("s"), "changed\n").unwrap();
    std::fs::write(git_tree.join("s"), "changed\n").unwrap();
    let mut table = Table(Vec::new(), 0);
    for words in commands {
        let asked = words.iter().any(|word| word.contains("{}"));
        for spelling in &SPELLINGS[..if asked { 4 } else { 1 }] {
            let words = filled(words, spelling, 0);
            let (a, g) = (run(alt, &alt_tree, &words), run(git, &git_tree, &words));
            let (a, g) = (said(&pair, &a), said(&pair, &g));
            table.row(&words, a == g, format!("  alt {a:?}\n  git {g:?}"));
        }
    }
    table.end(133);
}

/// A command that changes the tree it runs in: `run`, then what is read
/// to tell where that left the tree, then what puts the tree back.
struct Change {
    run: &'static [&'static str],
    read: &'static [&'static [&'static str]],
    back: &'static [&'static [&'static str]],
}

const AT: &[&[&str]] = &[
    &["rev-parse", "HEAD"],
    &["status", "--porcelain"],
    &["symbolic-ref", "--short", "HEAD"],
];
const BACK: &[&[&str]] = &[&["reset", "-q", "--hard", "v1"]];
const TO_SIDE: &[&[&str]] = &[&["switch", "side"]];

const CHANGES: [Change; 17] = [
    Change {
        run: &["tag", "t{n}", "{}"],
        read: &[&["rev-parse", "t{n}"]],
        back: &[],
    },
    Change {
        run: &["tag", "-a", "-m", "said", "ta{n}", "{}"],
        read: &[&["rev-parse", "ta{n}^{commit}"]],
        back: &[],
    },
    Change {
        run: &["branch", "b{n}", "{}"],
        read: &[&["rev-parse", "b{n}"]],
        back: &[],
    },
    Change {
        run: &["branch", "-f", "moved", "{}"],
        read: &[&["rev-parse", "moved"]],
        back: &[],
    },
    Change {
        run: &["switch", "-c", "sw{n}", "{}"],
        read: AT,
        back: TO_SIDE,
    },
    Change {
        run: &["checkout", "-b", "co{n}", "{}"],
        read: AT,
        back: TO_SIDE,
    },
    Change {
        run: &["reset", "-q", "--soft", "{}"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["reset", "-q", "--mixed", "{}"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["reset", "-q", "--hard", "{}"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["reset", "-q", "{}", "--", "t"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["restore", "--source", "{}", "--", "a"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["restore", "--source", "{}", "--staged", "--", "a"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["checkout", "{}", "--", "a"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["revert", "--no-edit", "{}"],
        read: &[
            &["log", "-1", "--format=%s %T %P"],
            &["status", "--porcelain"],
        ],
        back: &[&["revert", "--abort"], &["reset", "-q", "--hard", "v1"]],
    },
    Change {
        run: &["rebase", "{}"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["merge", "{}"],
        read: AT,
        back: BACK,
    },
    Change {
        run: &["merge", "--ff-only", "{}"],
        read: AT,
        back: BACK,
    },
];

#[test]
fn a_changing_command_in_a_second_tree_means_the_head_of_that_tree() {
    let pair = history();
    let (alt_tree, git_tree) = second_tree(&pair);
    let mut table = Table(Vec::new(), 0);
    let mut n = 0;
    for change in &CHANGES {
        for spelling in SPELLINGS {
            n += 1;
            let words = filled(change.run, spelling, n);
            let (a, g) = (run(alt, &alt_tree, &words), run(git, &git_tree, &words));
            let mut same = a.status.code() == g.status.code();
            let mut told = format!("  alt {:?}\n  git {:?}", a.status.code(), g.status.code());
            for read in change.read {
                let read = filled(read, spelling, n);
                let (a, g) = (run(alt, &alt_tree, &read), run(git, &git_tree, &read));
                let (a, g) = (said(&pair, &a), said(&pair, &g));
                same &= a == g;
                told += &format!("\n  {}\n    alt {a:?}\n    git {g:?}", read.join(" "));
            }
            table.row(&words, same, told);
            for back in change.back {
                let back = filled(back, spelling, n);
                run(alt, &alt_tree, &back);
                run(git, &git_tree, &back);
            }
            let heads = ["rev-parse", "HEAD", "main"];
            assert_eq!(ok(alt(&alt_tree, &heads)), ok(git(&git_tree, &heads)));
        }
    }
    table.end(68);
}

/// The commands git has no like of, or prints otherwise: with a spelling
/// of the head they do what they do with the commit itself.
#[test]
fn a_command_of_alt_alone_in_a_second_tree_means_the_head_of_that_tree() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let mut table = Table(Vec::new(), 0);
    for (spelling, rev) in SPELLINGS
        .into_iter()
        .zip(["side", "side~1", "side", "side"])
    {
        let commit = ok(alt(&pair.alt, &["rev-parse", rev])).trim().to_owned();
        let text = |o: Output| {
            (
                o.status.code(),
                String::from_utf8_lossy(&o.stdout).into_owned(),
            )
        };
        // `after` puts back what the command changed, each time it ran
        let mut both = |words: &[&str], after: &[&[&str]]| {
            let by_name = filled(words, spelling, 0);
            let by_id = filled(words, &commit, 0);
            let a = text(run(alt, &tree, &by_name));
            after.iter().for_each(|back| drop(alt(&tree, back)));
            let b = text(run(alt, &tree, &by_id));
            after.iter().for_each(|back| drop(alt(&tree, back)));
            let told = format!("  as written {a:?}\n  by its id {b:?}");
            table.row(&by_name, a == b, told);
        };
        both(&["blame", "a", "{}"], &[]);
        both(&["meta", "show", "{}"], &[]);
        ok(alt(&tree, &["meta", "set", "-m", "said again", spelling]));
        both(&["meta", "show", "{}"], &[]);
        both(
            &["bisect", "start", "{}", "main~4"],
            &[&["bisect", "reset"]],
        );
        // a pick of what the branch has changes nothing, where git stops
        // on a commit that would be empty
        let back: [&[&str]; 2] = [
            &["cherry-pick", "--abort"],
            &["reset", "-q", "--hard", "v1"],
        ];
        both(&["cherry-pick", "{}"], &back);
    }
    table.end(20);
}
