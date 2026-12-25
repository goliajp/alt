//! `bisect` beside git: which commit it tests, what it says at each step
//! and where it ends, and the code it exits with.

use crate::like_git::{Pair, told};

/// What alt adds of a write that ends with a code other than 0, before
/// the line naming its request.
const REPORTED: &str = "fatal: command reported a conflict or failed validation\n";

/// How a command ended: its code, what it printed and what it said, but
/// for what alt adds of a write that ends so.
fn ended(o: &std::process::Output) -> (Option<i32>, String, String) {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let said = text(&o.stderr);
    let said = told(&said);
    let said = said.strip_suffix(REPORTED).unwrap_or(said);
    (o.status.code(), text(&o.stdout), said.to_owned())
}

/// The command ends alike in both.
fn alike(pair: &Pair, args: &[&str]) {
    let (a, g) = pair.run(args);
    assert_eq!(ended(&a), ended(&g), "{args:?}");
}

/// `n` commits on `main`, each changing `a`, dated a second apart where
/// `apart`, all at one moment where not.
fn line(n: u64, apart: bool) -> Pair {
    let pair = Pair::new();
    for i in 1..=n {
        pair.write("a", &format!("{i}\n"));
        let time = 1_700_000_000 + if apart { i } else { 0 };
        pair.commit_all_at(&format!("c{i}"), time);
    }
    pair
}

/// Marks `verdicts` in turn, each alike in both.
fn marked(pair: &Pair, verdicts: &[&str]) {
    for verdict in verdicts {
        alike(pair, &["bisect", verdict]);
    }
}

#[test]
fn a_line_is_cut_where_git_cuts_it_whatever_its_length() {
    for apart in [false, true] {
        for n in 3..=8 {
            let pair = line(n, apart);
            let good = format!("main~{}", n - 1);
            alike(&pair, &["bisect", "start", "main", &good]);
            // the bad commit is the third: what is tested above it is bad
            for _ in 0..4 {
                let (a, g) = pair.run(&["bisect", "bad"]);
                assert_eq!(ended(&a), ended(&g), "{n} commits, apart: {apart}");
                if !String::from_utf8_lossy(&g.stdout).starts_with("Bisecting") {
                    break;
                }
            }
        }
    }
}

#[test]
fn a_range_with_a_merge_is_cut_where_git_cuts_it() {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "b"]);
    for i in 2..=3 {
        pair.write("a", &format!("{i}\n"));
        pair.commit_all(&format!("c{i}"));
    }
    pair.both(&["switch", "b"]);
    for i in 1..=2 {
        pair.write("b", &format!("{i}\n"));
        pair.commit_all(&format!("b{i}"));
    }
    pair.both(&["switch", "main"]);
    pair.merge_at("b", 1_700_000_000);
    pair.write("a", "4\n");
    pair.commit_all("c4");
    alike(&pair, &["bisect", "start", "main", "main~2~1"]);
    // the first bad commit is the merge, which git shows as one
    marked(&pair, &["good", "bad", "good"]);
}

#[test]
fn what_it_waits_for_and_where_it_ends_is_said_as_by_git() {
    let pair = line(5, false);
    alike(&pair, &["bisect", "start"]);
    alike(&pair, &["bisect", "bad"]);
    alike(&pair, &["bisect", "good", "main~4"]);
    marked(&pair, &["good", "bad"]);
    // the first bad commit is marked good after all
    alike(&pair, &["bisect", "good"]);
    alike(&pair, &["bisect", "reset"]);

    alike(&pair, &["bisect", "start"]);
    alike(&pair, &["bisect", "good", "main~4"]);
    alike(&pair, &["bisect", "good", "main~3"]);
    alike(&pair, &["bisect", "bad"]);
    alike(&pair, &["bisect", "reset"]);

    // found as it starts
    alike(&pair, &["bisect", "start", "main", "main~1"]);
    alike(&pair, &["bisect", "reset"]);
}

#[test]
fn commits_skipped_are_stepped_over_as_by_git_until_only_they_are_left() {
    let pair = line(5, false);
    alike(&pair, &["bisect", "start", "main", "main~4"]);
    marked(&pair, &["skip", "skip", "skip"]);
    alike(&pair, &["bisect", "reset"]);
}

#[test]
fn a_skipped_commit_is_stepped_away_from_as_by_git() {
    // six candidates, the middle one skipped: git takes the second of the
    // five left, by its fixed sequence of numbers
    for apart in [false, true] {
        let pair = line(7, apart);
        alike(&pair, &["bisect", "start", "main", "main~6"]);
        marked(&pair, &["skip", "skip"]);
        alike(&pair, &["bisect", "reset"]);
    }
}
