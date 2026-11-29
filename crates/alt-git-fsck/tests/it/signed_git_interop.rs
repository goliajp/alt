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
    // a second line of a committer or of a tagger is refused here and taken by Git
    let both = [
        (false, Some("multipleCommitters"), None),
        (true, Some("multipleTaggers"), None),
    ];
    assert_eq!(apart, both);
}

/// A commit without its author or its committer where Git looks for it, and
/// headers that do not end, are refused for what `git fsck` says. A tag
/// without its object, its type or its name is one Git does not read at all:
/// it is refused here too. A tag without a tagger is taken, as Git takes it.
#[test]
fn a_commit_or_a_tag_without_a_line_git_requires_is_refused_as_git_refuses_it() {
    let tmp = alt_os::temp::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "."]);
    let fine = "A <a@example.com> 7 +0000";
    let tree = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    let base = written(tmp.path(), "commit", &[commit_signed(fine.as_bytes())]);
    let (base, author, committer) = (
        &base[0],
        format!("author {fine}"),
        format!("committer {fine}"),
    );
    let commits: Vec<String> = [
        format!("{tree}\n{author}\n{committer}\n\nm\n"),
        format!("{tree}\n{committer}\n\nm\n"),
        format!("{tree}\n{author}\n\nm\n"),
        format!("{tree}\n\nm\n"),
        format!("{tree}\n{committer}\n{author}\n\nm\n"),
        format!("{tree}\nencoding UTF-8\n{author}\n{committer}\n\nm\n"),
        format!("{tree}\n{author}\nencoding UTF-8\n{committer}\n\nm\n"),
        format!("{tree}\n{author}\nparent {base}\n{committer}\n\nm\n"),
        format!("{tree}\nparent {base}\n{author}\n{committer}\nencoding UTF-8\n\nm\n"),
        format!("{tree}\n\n{author}\n{committer}\n"),
        format!("{tree}\n{author}\n{committer}\n"),
        format!("{tree}\n{author}\n{committer}"),
        format!("{tree}\n{author}\n"),
        format!("{tree}\nauthor\n{committer}\n\nm\n"),
        format!("{tree}\n{author}\ncommitter\n\nm\n"),
    ]
    .into();
    let (object, tagger) = (format!("object {base}"), format!("tagger {fine}"));
    let tags: Vec<String> = [
        format!("{object}\ntype commit\ntag t\n{tagger}\n\nm\n"),
        format!("{object}\ntype commit\ntag t\n\nm\n"),
        format!("{object}\ntype commit\ntag t\n"),
        format!("{object}\ntype commit\ntag t\nencoding x\n{tagger}\n\nm\n"),
        format!("{object}\ntype commit\ntag t\ntagger\n\nm\n"),
        format!("type commit\ntag t\n{tagger}\n\nm\n"),
        format!("{object}\ntag t\n{tagger}\n\nm\n"),
        format!("{object}\ntype commit\n{tagger}\n\nm\n"),
        format!("type commit\n{object}\ntag t\n{tagger}\n\nm\n"),
        format!("{object}\ntag t\ntype commit\n{tagger}\n\nm\n"),
        format!("{object}\ntype commit\ntag t"),
        format!("{object}\ntype commit\n"),
    ]
    .into();
    let bytes = |objects: &[String]| -> Vec<Vec<u8>> {
        objects
            .iter()
            .map(|object| object.clone().into_bytes())
            .collect()
    };
    let commit_ids = written(tmp.path(), "commit", &bytes(&commits));
    let tag_ids = written(tmp.path(), "tag", &bytes(&tags));
    let said = asked(tmp.path(), &["fsck", "--no-dangling"], b"");
    let said = String::from_utf8_lossy(&said).into_owned();
    // what Git says of an object it reads, and that it does not read another
    let theirs = |kind: &str, id: &str| {
        let fault = format!("error in {kind} {id}: ");
        // Git 2.56 says "object corrupt or missing", Git 2.47 "object could not be parsed"
        let unread = format!("error: {id}: object c");
        said.lines()
            .find_map(|line| match line.strip_prefix(&fault) {
                Some(why) => Some(why.split(':').next().unwrap().to_owned()),
                None => line.starts_with(&unread).then(|| "unread".to_owned()),
            })
    };
    let ours = |tag, object: &String| {
        signed_fault(tag, object.as_bytes()).map(|why| why.split(':').next().unwrap())
    };
    let expected = [
        None,
        Some("missingAuthor"),
        Some("missingCommitter"),
        Some("missingAuthor"),
        Some("missingAuthor"),
        Some("missingAuthor"),
        Some("missingCommitter"),
        Some("missingCommitter"),
        None,
        Some("missingAuthor"),
        None,
        Some("unterminatedHeader"),
        Some("missingCommitter"),
        Some("missingAuthor"),
        Some("missingCommitter"),
    ];
    for ((id, commit), expected) in commit_ids.iter().zip(&commits).zip(expected) {
        assert_eq!(
            theirs("commit", id).as_deref(),
            expected,
            "{commit:?}\n{said}"
        );
        assert_eq!(ours(false, commit), expected, "{commit:?}");
    }
    let expected = [
        (None, None),
        (None, None),
        (None, None),
        (None, None),
        (None, None),
        (Some("unread"), Some("missingObject")),
        (Some("unread"), Some("missingTypeEntry")),
        (Some("unread"), Some("missingTagEntry")),
        (Some("unread"), Some("missingObject")),
        (Some("unread"), Some("missingTypeEntry")),
        (Some("unread"), Some("unterminatedHeader")),
        (Some("unread"), Some("missingTagEntry")),
    ];
    for ((id, tag), (git_says, here)) in tag_ids.iter().zip(&tags).zip(expected) {
        assert_eq!(theirs("tag", id).as_deref(), git_says, "{tag:?}\n{said}");
        assert_eq!(ours(true, tag), here, "{tag:?}");
    }
}
