//! The lines a commit and a tag are signed with are refused where real
//! `git fsck` refuses them, and for what it says.

use alt_git_fsck::signed_fault;
use alt_testutil::{asked, commit_signed, git, ident_lines, tag_signed, written};
use std::collections::BTreeMap;

#[test]
fn a_signed_line_of_every_make_is_refused_as_git_fsck_refuses_it() {
    let tmp = alt_os::temp::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "."]);
    let lines = ident_lines();
    let commits: Vec<Vec<u8>> = lines.iter().map(|line| commit_signed(line)).collect();
    let tags: Vec<Vec<u8>> = lines.iter().map(|line| tag_signed(line)).collect();
    let commit_ids = written(tmp.path(), "commit", &commits);
    let tag_ids = written(tmp.path(), "tag", &tags);
    let said = asked(tmp.path(), &["fsck", "--no-dangling"], b"");
    let said = String::from_utf8_lossy(&said).into_owned();
    // an error is what a server that checks what it receives refuses
    let mut refused: BTreeMap<&str, &str> = BTreeMap::new();
    for line in said.lines() {
        let Some(rest) =
            (line.strip_prefix("error in commit ")).or(line.strip_prefix("error in tag "))
        else {
            assert!(!line.starts_with("warning in"), "{line}");
            continue;
        };
        let mut parts = rest.split(": ");
        let (id, why) = (parts.next().unwrap(), parts.next().unwrap());
        refused.entry(id).or_insert(why);
    }
    assert!(refused.len() > 20_000, "{}", refused.len());
    let (mut fine, mut apart) = (0, Vec::new());
    let objects = (commit_ids.iter().zip(&commits).map(|pair| (false, pair)))
        .chain(tag_ids.iter().zip(&tags).map(|pair| (true, pair)));
    for (tag, (id, object)) in objects {
        let ours = signed_fault(tag, object).map(|why| why.split(':').next().unwrap());
        let theirs = refused.get(id.as_str()).copied();
        fine += usize::from(theirs.is_none() && ours.is_none());
        if ours != theirs {
            apart.push((tag, ours, theirs));
        }
    }
    assert!(fine > 100, "{fine}");
    // A second line of a committer or of a tagger is refused here and taken
    // by Git. A line between the author and the committer makes Git miss the
    // committer where it looks for it: that is no fault of a line that says who.
    let both = [
        (false, Some("multipleCommitters"), None),
        (false, None, Some("missingCommitter")),
        (false, None, Some("missingCommitter")),
        (true, Some("multipleTaggers"), None),
    ];
    assert_eq!(apart, both);
}
