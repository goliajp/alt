//! Leaving a detached HEAD: the commits no branch reaches that are left
//! behind, as git warns of them, or where HEAD was.

use super::{ended, last_logged};
use crate::like_git::{Pair, alt, git, ok};

/// c1, c2 and c3 on `main`, HEAD detached at c2 and `made` commits on
/// it, each made later than the one before.
fn detached_with(made: usize) -> Pair {
    let pair = Pair::new();
    let mut time = 1_700_000_000;
    for i in 1..=3 {
        pair.write("a", &format!("{i}\n"));
        pair.commit_all_at(&format!("c{i}"), time);
        time += 10;
    }
    pair.both(&["checkout", "-q", "HEAD~1"]);
    for i in 1..=made {
        pair.write("a", &format!("d{i}\n"));
        pair.commit_all_at(&format!("d{i}"), time);
        time += 10;
    }
    pair
}

/// `args` in both, git with the advice on a detached HEAD on or off as
/// alt has it: what each ended with, git's line of the switch, which alt
/// writes on stdout, moved there.
fn left(pair: &Pair, args: &[&str], advised: bool) -> [(Option<i32>, String, String); 2] {
    ok(alt(
        &pair.alt,
        &["config", "advice.detachedHead", &advised.to_string()],
    ));
    let advice = format!("advice.detachedHead={advised}");
    let given: Vec<&str> = ["-c", advice.as_str()]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    let a = ended(&alt(&pair.alt, args));
    let (code, out, mut said) = ended(&git(&pair.git, &given));
    let switched = said.rfind("Switched to").unwrap_or(said.len());
    let line = said.split_off(switched);
    [a, (code, out + &line, said)]
}

#[test]
fn the_commits_left_behind_are_counted_and_named_as_by_git() {
    for made in [0, 1, 2, 5, 6] {
        for advised in [true, false] {
            let pair = detached_with(made);
            let [a, g] = left(&pair, &["checkout", "main"], advised);
            assert_eq!(a, g, "{made} commits, advised {advised}");
            assert_eq!(last_logged(&pair.alt), last_logged(&pair.git));
        }
    }
}

#[test]
fn a_commit_a_branch_reaches_is_not_left_behind() {
    let pair = detached_with(3);
    pair.both(&["branch", "keep", "HEAD~1"]);
    let [a, g] = left(&pair, &["switch", "main"], true);
    assert_eq!(a, g);
    assert!(a.2.contains("leaving 1 commit behind"), "{}", a.2);
    // a tag reaches the rest
    let pair = detached_with(2);
    pair.both(&["tag", "-a", "-m", "kept", "kept"]);
    let [a, g] = left(&pair, &["checkout", "--detach", "main"], true);
    assert_eq!(a, g);
    assert!(a.2.starts_with("Previous HEAD position was"), "{}", a.2);
}

#[test]
fn nothing_is_said_where_the_commit_stays_quiet_or_json() {
    // a branch made where HEAD is: the commit does not change
    let pair = detached_with(2);
    let [a, g] = left(&pair, &["switch", "-c", "nb"], true);
    assert_eq!(a, g);
    assert_eq!(a.2, "");
    let pair = detached_with(2);
    let [a, g] = left(&pair, &["checkout", "-q", "main"], true);
    assert_eq!(a, g);
    assert_eq!(a.2, "");
    let pair = detached_with(2);
    let said = alt(&pair.alt, &["switch", "main", "--json"]);
    assert_eq!(ended(&said).2, "");
    ok(git(&pair.git, &["switch", "-q", "main"]));
    assert_eq!(last_logged(&pair.alt), last_logged(&pair.git));
}
