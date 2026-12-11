//! A detached HEAD beside git's: how it is read and moved.

use crate::like_git::{Pair, told};

/// What each read of HEAD gives in both, where the two differ.
fn reads_differ(pair: &Pair, state: &str) -> Vec<String> {
    let reads: [(&[&str], usize); 5] = [
        (&["rev-parse", "--abbrev-ref", "HEAD"], 0),
        (&["symbolic-ref", "HEAD"], 0),
        (&["symbolic-ref", "-q", "HEAD"], 0),
        (&["status"], 3),
        (&["branch"], 1),
    ];
    let mut differ = Vec::new();
    for (args, lines) in reads {
        let (a, g) = pair.run(args);
        let shown = |o: &std::process::Output| {
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            let err = String::from_utf8_lossy(&o.stderr).into_owned();
            let out = match lines {
                0 => out,
                n => out.lines().take(n).map(|l| format!("{l}\n")).collect(),
            };
            (o.status.code(), out, told(&err).to_owned())
        };
        let (alt_read, git_read) = (shown(&a), shown(&g));
        if alt_read != git_read {
            differ.push(format!(
                "{state} {args:?}\n  alt {alt_read:?}\n  git {git_read:?}"
            ));
        }
    }
    differ
}

#[test]
#[ignore = "rebase and bisect in progress read as detached only after the d6 change"]
fn in_progress_reads() {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    for i in 2..=4 {
        pair.write("a", &format!("{i}\n"));
        pair.commit_all(&format!("c{i}"));
    }
    pair.both(&["switch", "side"]);
    pair.write("a", "side\n");
    pair.commit_all("s1");

    let (a, g) = pair.run(&["rebase", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    let mut differ = reads_differ(&pair, "rebase stopped on a conflict");
    pair.both(&["rebase", "--abort"]);

    pair.both(&["switch", "main"]);
    pair.both(&["bisect", "start"]);
    pair.both(&["bisect", "bad"]);
    pair.both(&["bisect", "good", "HEAD~3"]);
    differ.extend(reads_differ(&pair, "bisect in progress"));
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
