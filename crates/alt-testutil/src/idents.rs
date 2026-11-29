//! Lines a commit or a tag may be signed with, well made and not, and the
//! objects real Git is asked about them with.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// `author` lines of every make: each name with each address, each blank
/// before the date, each date and each zone, and some no product of them has.
pub fn ident_lines() -> Vec<Vec<u8>> {
    let names: [&[u8]; 7] = [b"A U Thor ", b"", b" ", b"A", b"A <B ", b"A >B ", b" A \t "];
    let emails: [&[u8]; 8] = [
        b"<a@example.com>",
        b"<>",
        b"< a@example.com >",
        b"<a>b@example.com>",
        b"<a<b@example.com>",
        b"<first@example.com> <a@example.com>",
        b"a@example.com>",
        b"<a@example.com",
    ];
    let blanks: [&[u8]; 5] = [b" ", b"", b"  ", b" \t", b"\r"];
    let dates: [&[u8]; 8] = [
        b"1700000000",
        b"",
        b"0",
        b"0123",
        b"-5",
        b"17x",
        b"9223372036854775807",
        b"9223372036854775808",
    ];
    let zones: [&[u8]; 8] = [
        b" +0900",
        b"",
        b" 0000",
        b" +9",
        b"\t-0930",
        b"  +0000",
        b" +0000 junk",
        b" +0a00",
    ];
    let mut lines = Vec::new();
    for name in names {
        for email in emails {
            for blank in blanks {
                for date in dates {
                    for zone in zones {
                        lines.push([name, email, blank, date, zone].concat());
                    }
                }
            }
        }
    }
    let more: [&[u8]; 13] = [
        b"A <a@example.com> 7 +0000\nauthor B <b@example.com> 5 +0100",
        b"A <a@example.com> 7 +0000\ncommitter B <b@example.com> 5 +0100",
        b"A <a@example.com> 7 +0000\ntagger B <b@example.com> 5 +0100",
        b"A <a@example.com> 7 +0000\0\nauthor B <b@example.com> 5 +0100",
        b"A U Thor 1700000000 +0000",
        b"A <a@example.com> 7 +0000 <b@example.com> 5 +0100",
        b"A <a@example.com> 7 +0000 >",
        b"A\0B <a@example.com> 7 +0000",
        b"A <a\0b@example.com> 7 +0000",
        b"A <a@example.com>\0 <b@example.com> 7 +0000",
        b"A <a@example.com> 7 +0000\n <b@example.com> 5 +0000",
        b"A <a@example.com> \x0b7 +0000",
        b"J\xc3\xbcrgen <j\xc3\xbc@example.com> 7 +0000\r",
    ];
    lines.extend(more.iter().map(|line| line.to_vec()));
    lines
}

/// a commit of the empty tree whose author and committer are `line`
pub fn commit_signed(line: &[u8]) -> Vec<u8> {
    let mut commit = b"tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nauthor ".to_vec();
    commit.extend_from_slice(line);
    commit.extend_from_slice(b"\ncommitter ");
    commit.extend_from_slice(line);
    commit.extend_from_slice(b"\n\nsigned\n");
    commit
}

/// a tag of the empty tree whose tagger is `line`
pub fn tag_signed(line: &[u8]) -> Vec<u8> {
    let mut tag =
        b"object 4b825dc642cb6eb9a060e54bf8d69288fbee4904\ntype tree\ntag t\ntagger ".to_vec();
    tag.extend_from_slice(line);
    tag.extend_from_slice(b"\n\nsigned\n");
    tag
}

/// Writes `objects` of `kind` into the repository `repo` as they are, whatever
/// Git thinks of them, with one process; their ids, in order.
pub fn written(repo: &Path, kind: &str, objects: &[Vec<u8>]) -> Vec<String> {
    let files = repo.join(format!("written-{kind}"));
    std::fs::create_dir_all(&files).unwrap();
    let mut paths = String::new();
    for (index, object) in objects.iter().enumerate() {
        let path = files.join(index.to_string());
        std::fs::write(&path, object).unwrap();
        paths += &format!("{}\n", path.display());
    }
    let ids = asked(
        repo,
        &[
            "hash-object",
            "-t",
            kind,
            "-w",
            "--literally",
            "--stdin-paths",
        ],
        paths.as_bytes(),
    );
    let ids: Vec<String> = (ids.split(|byte| *byte == b'\n'))
        .filter(|id| !id.is_empty())
        .map(|id| String::from_utf8(id.to_vec()).unwrap())
        .collect();
    assert_eq!(ids.len(), objects.len());
    ids
}

/// what `git` with `args` in `repo` writes when it reads `input`, whatever it exits with
pub fn asked(repo: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut git = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git must be runnable");
    let mut stdin = git.stdin.take().unwrap();
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = git.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    [out.stdout, out.stderr].concat()
}
