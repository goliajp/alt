//! What a request says to go on from is held to what an answer could have
//! said within reading of its own.
use super::bounds_tests::{DIRECTORY, FILE};
use super::cursor_tests::found;
use super::last;
use super::made::Made;
use alt_git_codec::ObjectId;

/// A tree with fourteen files eight directories down, each of those `names`
/// files of a name of a thousand bytes beside the one below: half a megabyte
/// of tree for five hundred, and like no tree of another `salt`. A file is
/// as every such tree has it where `shared` says so, and else as this alone.
fn far_down(made: &Made, salt: usize, shared: impl Fn(usize) -> bool, names: usize) -> ObjectId {
    let blobs = (0..14).map(|n| match shared(n) {
        true => made.blob(format!("{n}\n").as_bytes()),
        false => made.blob(format!("{n} of {salt}\n").as_bytes()),
    });
    let files: Vec<(String, ObjectId)> = blobs
        .enumerate()
        .map(|(n, oid)| (format!("f{n:02}"), oid))
        .collect();
    let files: Vec<(&str, &[u8], ObjectId)> = (files.iter())
        .map(|(name, oid)| (FILE, name.as_bytes(), *oid))
        .collect();
    let blob = made.blob(b"x\n");
    (0..8).fold(made.tree(&files), |below, level| {
        let names: Vec<Vec<u8>> = (0..names)
            .map(|n| format!("n{salt:02}-{level}-{n:04}-{}", "p".repeat(1000)).into_bytes())
            .collect();
        let mut entries = vec![(DIRECTORY, &b"d"[..], below)];
        entries.extend(names.iter().map(|name| (FILE, name.as_slice(), blob)));
        made.tree(&entries)
    })
}

#[test]
fn what_an_answer_says_to_go_on_from_is_read_apart_from_what_the_search_reads() {
    let made = Made::default();
    // Fourteen files in a directory eight down, under four megabytes of
    // trees that every commit has otherwise. A merge of fourteen commits has
    // each file as one of them has it, and each of those has it otherwise
    // than the one commit below them all, the trees of which are twelve
    // megabytes.
    let below = made.commit(far_down(&made, 99, |_| false, 1500), &[], b"below\n");
    let aside: Vec<ObjectId> = (0..14)
        .map(|own| far_down(&made, own, |n| n == own, 500))
        .map(|tree| made.commit(tree, &[below], b"aside\n"))
        .collect();
    let tip = made.commit(far_down(&made, 50, |_| true, 500), &aside, b"merge\n");
    let path = "642f".repeat(8)[..30].to_owned();
    // the first answer reads the trees of the fifteen and ends there: every
    // file is sought at the commit that has it the same
    let first = last::of(&made, (tip, None), (&path, 0), "").unwrap();
    assert_eq!((first.entries.len(), first.pending), (0, 14));
    let mut more = first.more.unwrap();
    assert_eq!(more.split(',').count(), 14);
    // Going on from that reads the trees of the fourteen again to hold it to
    // them, and then those of the commit below: more together than one
    // answer reads, and no answer is refused for it.
    let mut told = Vec::new();
    loop {
        let page = last::of(&made, (tip, None), (&path, 0), &more).unwrap();
        told.extend(found(&page));
        match page.more {
            Some(next) => more = next,
            None => break,
        }
    }
    told.sort();
    let all: Vec<(String, String)> = (aside.iter().enumerate())
        .map(|(n, commit)| (format!("f{n:02}"), commit.to_string()))
        .collect();
    assert_eq!(told, all);
}
