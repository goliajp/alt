use super::*;

fn directory(entries: usize) -> Tree {
    let mut raw = Vec::new();
    for n in 0..entries {
        raw.extend_from_slice(format!("100644 file-{n:05}\0").as_bytes());
        raw.extend_from_slice(&[7; 20]);
    }
    Tree::parse(&raw, HashAlgo::Sha1).unwrap()
}

#[test]
fn a_directory_is_listed_a_page_at_a_time_within_what_a_page_is_written_in() {
    let written = |entries: &[TreeEntry]| alt_json::to_vec(&entries).unwrap().len();
    let names = |entries: &[TreeEntry]| -> Vec<String> {
        entries.iter().map(|entry| entry.name.clone()).collect()
    };
    let none = |_| Ok(7);
    // as long a path as is taken: all of it in one page is past a hundred times the bound
    let deep = [b'd'; 4000];
    let (all, next, _) =
        listed(&deep, directory(10_000), 0, (usize::MAX, usize::MAX), none).unwrap();
    assert!(written(&all) > 100 << 20, "{} bytes", written(&all));
    assert_eq!((all.len(), next), (10_000, None));
    let all = names(&all);

    // with no other end to a page than the bound, page after page is within it,
    // and they give every entry once and in order
    let (mut seen, mut after, mut pages) = (Vec::new(), 0, 0);
    loop {
        let (page, next, _) = listed(
            &deep,
            directory(10_000),
            after,
            (usize::MAX, STRUCTURED),
            none,
        )
        .unwrap();
        assert!(!page.is_empty() && written(&page) <= STRUCTURED);
        seen.extend(names(&page));
        pages += 1;
        match next {
            Some(next) => {
                assert_eq!(next, after + page.len());
                after = next;
            }
            None => break,
        }
    }
    assert_eq!(seen, all);
    assert!(pages > 10, "{pages} pages");

    // near the root the pages are as long as a page is, and more than ten thousand entries are listed
    let (page, next, _) =
        listed(b"src", directory(12_345), 0, (ENTRIES, STRUCTURED), none).unwrap();
    assert_eq!((page.len(), next), (ENTRIES, Some(ENTRIES)));
    let (page, next, _) = listed(
        b"src",
        directory(12_345),
        12_000,
        (ENTRIES, STRUCTURED),
        none,
    )
    .unwrap();
    assert_eq!((page.len(), next), (345, None));
    assert_eq!(page[0].name, "file-12000");
    // the page after the last is empty, and there is none after that
    let (page, next, _) = listed(
        b"src",
        directory(12_345),
        12_345,
        (ENTRIES, STRUCTURED),
        none,
    )
    .unwrap();
    assert_eq!((page.len(), next), (0, None));
    let past = listed(
        b"src",
        directory(12_345),
        12_346,
        (ENTRIES, STRUCTURED),
        none,
    );
    assert!(matches!(past, Err(Error::Precondition("tree page"))));
    // an entry that is past the bound by itself is a page
    let (page, next, _) = listed(&deep, directory(3), 0, (ENTRIES, 100), none).unwrap();
    assert_eq!((page.len(), next), (1, Some(1)));
    // an entry of a path longer than is told is left out, and the page says so
    let long = [b'd'; 4090];
    let (page, next, left_out) =
        listed(&long, directory(3), 0, (ENTRIES, STRUCTURED), none).unwrap();
    assert_eq!((page.len(), next, left_out), (0, None, true));
    let (page, _, left_out) =
        listed(&long[..4085], directory(3), 0, (ENTRIES, STRUCTURED), none).unwrap();
    assert_eq!((page.len(), left_out), (3, false));
    // a file is listed with its size
    assert_eq!(page[0].bytes, Some(7));
}

#[test]
fn a_page_goes_through_no_more_entries_than_it_is_bounded_to_listed_or_left_out() {
    let none = |_| Ok(7);
    // under a path of this length every entry is left out for its own
    let long = [b'd'; 4095];
    let page = |after| listed(&long, directory(50_000), after, (ENTRIES, STRUCTURED), none);
    let (entries, next, left_out) = page(0).unwrap();
    assert_eq!(
        (entries.len(), next, left_out),
        (0, Some(GONE_THROUGH), true)
    );
    let (entries, next, _) = page(GONE_THROUGH).unwrap();
    assert_eq!((entries.len(), next), (0, Some(2 * GONE_THROUGH)));
    let (entries, next, left_out) = page(2 * GONE_THROUGH).unwrap();
    assert_eq!((entries.len(), next, left_out), (0, None, true));
    // entries that are listed end a page before that many are gone through
    let (entries, next, _) =
        listed(b"src", directory(50_000), 0, (usize::MAX, STRUCTURED), none).unwrap();
    assert_eq!(next, Some(entries.len()));
    assert!(entries.len() <= GONE_THROUGH);
}

#[test]
fn the_files_a_commit_changed_are_told_without_what_changed_in_them_where_that_is_not_asked() {
    let made = made::Made::default();
    // what commits changed is kept: the tests that count what is kept run apart
    let _told = changed::TOLD.lock().unwrap();
    let names: Vec<String> = (0..150).map(|n| format!("f{n:03}")).collect();
    let tree = |salt: u8| {
        let blobs = (0..150).map(|n| made.blob(format!("{n} {salt}\n").as_bytes()));
        let entries: Vec<(&str, &[u8], ObjectId)> = (names.iter().zip(blobs))
            .map(|(name, oid)| ("100644", name.as_bytes(), oid))
            .collect();
        made.tree(&entries)
    };
    let first = made.commit(tree(1), &[], b"first\n");
    let commit = made.commit(tree(2), &[first], b"second\n");
    let whole = changes::of((&made, "brief"), (commit, None), (None, false), 0).unwrap();
    assert!(whole.changes.iter().all(|change| change.compared.is_some()));
    let opened = made.opened.get().0;
    let page = changes::of((&made, "brief"), (commit, None), (None, true), 0).unwrap();
    assert_eq!((page.files, page.next.as_deref()), (150, Some("100")));
    assert_eq!(page.changes.len(), 100);
    let brief = |change: &changes::FileChange| {
        change.uncompared == Some("unasked") && change.compared.is_none()
    };
    assert!(page.changes.iter().all(brief));
    let sizes: Vec<_> = (page.changes.iter().map(|change| change.after_bytes)).collect();
    assert_eq!(
        (sizes[0], sizes[10], sizes[99]),
        (Some(4), Some(5), Some(5))
    );
    // the commit asked for is read, and no file
    assert_eq!(made.opened.get().0 - opened, 1);

    let asked = |query: &str| {
        let path = format!("/web/repositories/r/commits/{commit}/changes");
        crate::web_route::parse("GET", &path, Some(query), "installation")
    };
    let told = |query: &str| match asked(query) {
        Ok(crate::web_route::WebRoute::Changes(_, _, told, after)) => Some((told, after)),
        _ => None,
    };
    assert_eq!(told("brief=1&after=100"), Some((Told::Brief, 100)));
    assert_eq!(told("after=3"), Some((Told::Compared, 3)));
    assert_eq!(told("path=61"), Some((Told::File("61".into()), 0)));
    assert!(asked("brief=2").is_err() && asked("brief=1&path=61").is_err());
}
