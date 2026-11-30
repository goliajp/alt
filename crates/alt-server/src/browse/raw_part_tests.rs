use super::*;

#[test]
fn a_part_is_given_of_the_file_it_was_asked_of_wherever_in_it_the_part_is() {
    let files = Files::new();
    let (len, tag) = (3 * BEGINNING + 5, files.tag(b"long"));
    let all = bytes(len);
    let b = BEGINNING;
    for (first, last) in [
        (0, 0),
        (2, 4),
        (0, b - 1),
        (b - 2, b + 2),
        (b, b),
        (b + 7, 2 * b + 9),
        (len - 1, len - 1),
        (0, len - 1),
    ] {
        let asked = conditions(|asked| {
            asked.range = Some(format!("bytes={first}-{last}"));
            asked.if_range = Some(tag.clone());
        });
        let part = files.at(b"long", &asked).unwrap();
        assert_eq!(part.status, 206, "{first}-{last}");
        let range = format!("bytes {first}-{last}/{len}");
        assert_eq!(header(&part, "Content-Range").unwrap(), range);
        assert_eq!(part.content_type, Some("text/plain; charset=utf-8"));
        assert_eq!(part.body.len as usize, last - first + 1);
        assert_eq!(sent(part), all[first..=last], "{first}-{last}");
    }
    // a part asked of another file than this is answered with this file
    let other = conditions(|asked| {
        asked.range = Some("bytes=2-4".into());
        asked.if_range = Some("\"another\"".into());
    });
    let whole = files.at(b"long", &other).unwrap();
    assert_eq!((whole.status, whole.body.len as usize), (200, len));
    assert_eq!(header(&whole, "Content-Range"), None);
    assert_eq!(sent(whole), all);
}

#[test]
fn a_file_is_held_by_its_beginning_and_read_no_further_than_what_is_sent_of_it() {
    let files = Files::new();
    let read = || files.made.read.swap(0, Relaxed) as usize;
    files.at(b"empty", &Conditions::default()).unwrap();
    read();
    // all of it: the beginning is read for the answer, the rest as it is sent
    let whole = files.at(b"large", &Conditions::default()).unwrap();
    assert_eq!(whole.body.head.len(), BEGINNING);
    assert!(read() - BEGINNING < 3 * 1024);
    assert_eq!(sent(whole).len(), LARGE as usize);
    assert_eq!(read(), LARGE as usize - BEGINNING);
    // a part of it: read up to where the part begins, and to its end once sent
    let (first, last) = (5 * BEGINNING + 3, 5 * BEGINNING + 12);
    let asked = conditions(|asked| asked.range = Some(format!("bytes={first}-{last}")));
    let part = files.at(b"large", &asked).unwrap();
    assert!(part.body.head.is_empty());
    assert!(read() - first < 3 * 1024);
    assert_eq!(sent(part), bytes(LARGE as usize)[first..=last]);
    assert_eq!(read(), last - first + 1);
    // a part within the beginning has nothing more read for it
    let asked = conditions(|asked| asked.range = Some("bytes=1-3".into()));
    let part = files.at(b"large", &asked).unwrap();
    assert!(part.body.rest.is_none());
    assert_eq!(sent(part), b"bcd");
}

#[test]
fn a_large_file_takes_a_place_until_it_is_sent_and_a_smaller_one_and_one_not_read_take_none() {
    let files = Files::new();
    let none = Conditions::default();
    let part = conditions(|asked| asked.range = Some("bytes=0-0".into()));
    let (first, second) = (
        files.at(b"large", &none).unwrap(),
        files.at(b"large", &part).unwrap(),
    );
    assert!(first.place.is_some() && second.place.is_some());
    // an account has two given at once, whatever part of them is asked for
    for asked in [&none, &part] {
        assert!(matches!(files.at(b"large", asked), Err(Error::Busy(_))));
    }
    // a file under that size, and a large one nothing is read of, are given beside them
    let under = files.at(b"under", &none).unwrap();
    assert!(under.place.is_none() && under.status == 200);
    let tag = header(&first, "ETag").unwrap();
    let has = conditions(|asked| asked.none_match = Some(tag));
    assert_eq!(files.at(b"large", &has).unwrap().status, 304);
    let beyond = conditions(|asked| asked.range = Some("bytes=99999999-".into()));
    assert_eq!(files.at(b"large", &beyond).unwrap().status, 416);
    // the pages that take work have places of their own
    let pages = Arc::new(Costly::of(6));
    let _page = (
        pages.begin("account").unwrap(),
        pages.begin("account").unwrap(),
    );
    // sent or given up, the place is another's
    drop(first);
    let third = files.at(b"large", &none).unwrap();
    assert!(third.place.is_some());
}

#[test]
fn a_place_is_held_for_what_a_slow_line_takes_to_be_sent_the_bytes_and_a_minute_at_the_least() {
    let minute = Duration::from_secs(60);
    assert_eq!(allowed(1), minute);
    assert_eq!(allowed(LARGE), minute);
    assert_eq!(allowed(60 * 64 * 1024), minute);
    assert_eq!(allowed(60 * 64 * 1024 + 1), Duration::from_secs(61));
    assert_eq!(allowed(RAW), Duration::from_secs(256));
    // an answer says how long by what it sends, and one without a place says nothing
    let files = Files::new();
    let whole = files.at(b"large", &Conditions::default()).unwrap();
    assert_eq!(whole.place.unwrap().1, allowed(LARGE));
    let part = conditions(|asked| asked.range = Some("bytes=0-0".into()));
    assert_eq!(files.at(b"large", &part).unwrap().place.unwrap().1, minute);
    assert!(files.at(b"under", &part).unwrap().place.is_none());
}

#[test]
fn a_file_stored_as_a_delta_is_taken_out_of_where_it_was_restored_before_it_is_sent() {
    let made = Made::default();
    let (plain, delta) = (made.blob(&bytes(LARGE as usize)), made.blob(&bytes(70_000)));
    made.delta(delta);
    let tree = made.tree(&[(FILE, b"delta", delta), (FILE, b"plain", plain)]);
    let commit = made.commit(tree, &[], b"two\n");
    let places = Arc::new(Costly::of(6));
    let at = |path: &[u8], asked: &Conditions| {
        of(&made, (commit, None), path, asked, (&places, "account"))
    };
    // one stored whole is open for as long as it is sent
    let whole = at(b"plain", &Conditions::default()).unwrap();
    assert_eq!(made.open.load(Relaxed), 1);
    drop(whole);
    assert_eq!(made.open.load(Relaxed), 0);
    // one that was restored is read out and closed with the answer not sent yet
    made.read.store(0, Relaxed);
    let whole = at(b"delta", &Conditions::default()).unwrap();
    assert_eq!(made.open.load(Relaxed), 0);
    // all of it, beside the commit and its tree
    let read = made.read.load(Relaxed);
    assert!((70_000..70_000 + 3 * 1024).contains(&read), "{read}");
    assert_eq!(sent(whole), bytes(70_000));
    let asked = conditions(|asked| asked.range = Some("bytes=65530-65545".into()));
    let part = at(b"delta", &asked).unwrap();
    assert_eq!(made.open.load(Relaxed), 0);
    assert_eq!(sent(part), bytes(70_000)[65530..=65545]);
}
