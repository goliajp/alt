//! The commits and tags tips come to reach that bases did not reach, held
//! against what `git rev-list` says of the same tips and bases.

use super::super::{git, git_in, oid, segment, text};
use alt_pack_segment::{Error, SegmentSet};
use std::collections::BTreeSet;
use std::fs;

#[test]
fn what_tips_reach_and_bases_do_not_is_what_git_rev_list_says() {
    let work = alt_os::temp::tempdir().unwrap();
    let source = work.path().join("source");
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q", "--initial-branch=main"]);
    let commit = |message: &str| {
        let file = message.split(' ').next().unwrap();
        fs::write(source.join(file), message).unwrap();
        git(&source, &["add", "-A"]);
        git(&source, &["commit", "-q", "-m", message]);
        text(git(&source, &["rev-parse", "HEAD"]))
    };
    let mut named: Vec<String> = (0..4).map(|n| commit(&format!("main {n}"))).collect();
    git(&source, &["checkout", "-q", "-b", "side", &named[1]]);
    named.extend((0..3).map(|n| commit(&format!("side {n}"))));
    git(&source, &["checkout", "-q", "main"]);
    named.extend((4..6).map(|n| commit(&format!("main {n}"))));
    git(&source, &["merge", "-q", "--no-ff", "-m", "merged", "side"]);
    named.push(text(git(&source, &["rev-parse", "HEAD"])));
    named.push(commit("main 7"));
    // a history of its own, lower than all of the other
    git(&source, &["checkout", "-q", "--orphan", "apart"]);
    named.push(commit("apart 0"));
    // a tag of a commit, and a tag of that tag
    git(&source, &["tag", "-a", "-m", "t", "first", &named[5]]);
    git(&source, &["tag", "-a", "-m", "t", "second", "first"]);
    let first = text(git(&source, &["rev-parse", "first"]));
    let second = text(git(&source, &["rev-parse", "second"]));
    let pack = git_in(
        &source,
        &["pack-objects", "--stdout", "-q", "--revs"],
        b"main\nside\napart\nfirst\nsecond\n",
    );
    let seg = segment(work.path(), "all.seg", &pack, &SegmentSet::default());
    let set = SegmentSet::new(vec![seg]);
    let anew = |tips: &[&String], bases: &[&String], steps: usize| {
        let tips: Vec<_> = tips.iter().map(|tip| oid(tip)).collect();
        let bases: Vec<_> = bases.iter().map(|base| oid(base)).collect();
        let reached = set.reached_anew(&tips, &bases, &mut { steps })?;
        Ok::<_, Error>(
            reached
                .iter()
                .map(alt_pack_segment::hex)
                .collect::<Vec<_>>(),
        )
    };
    let by_git = |tips: &[&String], bases: &[&String]| {
        let mut args = vec!["rev-list".to_owned()];
        args.extend(tips.iter().map(|tip| tip.to_string()));
        args.push("--not".to_owned());
        args.extend(bases.iter().map(|base| base.to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let said = text(git(&source, &args));
        said.lines()
            .map(str::to_owned)
            .collect::<BTreeSet<String>>()
    };
    // every pair of a tip and a base, and every tip beside every two bases
    let mut asked = 0;
    for tip in &named {
        assert_eq!(
            BTreeSet::from_iter(anew(&[tip], &[], usize::MAX).unwrap()),
            by_git(&[tip], &[])
        );
        for base in &named {
            let ours = anew(&[tip], &[base], usize::MAX).unwrap();
            assert_eq!(ours.len(), BTreeSet::from_iter(ours.iter()).len());
            assert_eq!(
                BTreeSet::from_iter(ours),
                by_git(&[tip], &[base]),
                "{tip} {base}"
            );
            for other in &named {
                let ours = anew(&[tip, other], &[base, &named[2]], usize::MAX).unwrap();
                let theirs = by_git(&[tip, other], &[base, &named[2]]);
                assert_eq!(BTreeSet::from_iter(ours), theirs, "{tip} {other} {base}");
                asked += 1;
            }
        }
    }
    assert!(asked > 1000, "{asked}");
    // a commit is told after every commit that reaches it
    let whole = anew(&[&named[10]], &[], usize::MAX).unwrap();
    let place = |name: &String| whole.iter().position(|told| told == name).unwrap();
    assert!(place(&named[10]) < place(&named[9]) && place(&named[9]) < place(&named[6]));
    assert!(place(&named[6]) < place(&named[1]) && place(&named[1]) < place(&named[0]));
    // tags gone through are told before the commits, and not where a base goes through them
    assert_eq!(anew(&[&second], &[&named[4]], usize::MAX).unwrap(), {
        let mut tags = vec![first.clone(), second.clone()];
        tags.sort();
        tags.push(named[5].clone());
        tags
    });
    let only = |one: &String| vec![one.clone()];
    assert_eq!(
        anew(&[&second], &[&first], usize::MAX).unwrap(),
        only(&second)
    );
    assert_eq!(anew(&[&second], &[&named[5]], usize::MAX).unwrap().len(), 2);
    assert_eq!(anew(&[&first], &[&second], usize::MAX).unwrap(), [""; 0]);
    // What the bases reach is gone through no lower than the lowest commit
    // the tips alone reach: one commit on top of the rest takes one step, and
    // a history of its own beside the rest takes the ten commits of the rest
    // that are higher than it, and one or two more.
    let (top, under, apart) = (&named[10], &named[9], &named[11]);
    assert_eq!(anew(&[top], &[under], 1).unwrap(), only(top));
    assert_eq!(anew(&[under], &[top], 1).unwrap(), [""; 0]);
    assert_eq!(anew(&[apart], &[top], 12).unwrap(), only(apart));
    assert!(matches!(
        anew(&[apart], &[top], 10),
        Err(Error::Limit("commits a ref comes to reach"))
    ));
}
