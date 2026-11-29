//! The lines a commit and a tag are signed with are read as real Git reads
//! them: the same line of the object, the same name, address and time.

use alt_git_codec::Ident;
use alt_testutil::{asked, commit_signed, git, ident_lines, tag_signed, written};
use std::collections::BTreeMap;

/// name, address and seconds as Git prints them, each empty where it has none
type Shown = (Vec<u8>, Vec<u8>, Vec<u8>);

fn read(object: &[u8], header: &str) -> Shown {
    match Ident::line(object, header.as_bytes()).and_then(Ident::parse) {
        Some(ident) => (
            ident.name.to_vec(),
            ident.email.to_vec(),
            (ident.seconds).map_or(Vec::new(), |seconds| seconds.to_string().into_bytes()),
        ),
        None => Shown::default(),
    }
}

#[test]
fn author_and_committer_lines_of_every_make_are_read_as_git_log_reads_them() {
    let tmp = alt_os::temp::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "."]);
    let commits: Vec<Vec<u8>> = ident_lines()
        .iter()
        .map(|line| commit_signed(line))
        .collect();
    let ids = written(tmp.path(), "commit", &commits);
    let format = "--format=%H%x01%an%x01%ae%x01%ad%x01%cn%x01%ce%x01%cd%x02";
    let said = asked(
        tmp.path(),
        &[
            "log",
            "--no-walk=unsorted",
            "--stdin",
            "--date=unix",
            format,
        ],
        ids.join("\n").as_bytes(),
    );
    let mut by_git: BTreeMap<String, (Shown, Shown)> = BTreeMap::new();
    for record in said.split(|byte| *byte == 2) {
        let record = record.strip_prefix(b"\n").unwrap_or(record);
        let fields: Vec<Vec<u8>> = record
            .split(|byte| *byte == 1)
            .map(<[u8]>::to_vec)
            .collect();
        if let [id, an, ae, ad, cn, ce, cd] = &fields[..] {
            let id = String::from_utf8(id.clone()).unwrap();
            let author = (an.clone(), ae.clone(), ad.clone());
            by_git.insert(id, (author, (cn.clone(), ce.clone(), cd.clone())));
        }
    }
    let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
    assert_eq!(by_git.len(), distinct.len(), "git log told of every commit");
    assert!(distinct.len() > 15_000, "{}", distinct.len());
    for (id, commit) in ids.iter().zip(&commits) {
        let ours = (read(commit, "author"), read(commit, "committer"));
        let shown = String::from_utf8_lossy(commit);
        assert_eq!(by_git.get(id), Some(&ours), "{shown:?}");
    }
}

#[test]
fn a_tagger_line_is_named_and_addressed_as_git_show_does() {
    let tmp = alt_os::temp::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "."]);
    let lines: [&[u8]; 7] = [
        b"T <t@example.com> 1700000000 +0000",
        b"T <first@example.com> <t@example.com> 1700000000 +0000",
        b"T <B <t@example.com> 1700000000 +0000",
        b"T <t>b@example.com> 1700000000 +0000",
        b" T  < t@example.com > 1700000000 +0000",
        b"T <t@example.com>",
        b"T t@example.com 1700000000 +0000",
    ];
    let tags: Vec<Vec<u8>> = lines.iter().map(|line| tag_signed(line)).collect();
    let ids = written(tmp.path(), "tag", &tags);
    for (id, tag) in ids.iter().zip(&tags) {
        let said = git(tmp.path(), &["show", "-s", "--format=", id]);
        let said = said.lines().find(|line| line.starts_with("Tagger: "));
        let ours = Ident::line(tag, b"tagger")
            .and_then(Ident::parse)
            .map(|ident| {
                let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
                format!("Tagger: {} <{}>", text(ident.name), text(ident.email))
            });
        assert_eq!(said, ours.as_deref(), "{:?}", String::from_utf8_lossy(tag));
    }
}
