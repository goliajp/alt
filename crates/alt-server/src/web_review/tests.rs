//! What the page of a review tells of its changes, and how many are verified at once.
use super::*;

fn room() -> Room {
    Room {
        versions: 2 * 1024 * 1024,
        hunks: 2 * 1024 * 1024,
        truncated: false,
        hunks_cut: false,
        work: crate::compared::ANSWER_LINES,
    }
}

#[test]
fn hunks_that_are_cut_or_left_out_are_told_by_a_word_of_their_own() {
    // twenty-two thousand lines of two letters, all changed: a line is
    // written in more among the hunks than among the two whole versions
    let version = |letters: &str| {
        Some(Version {
            oid: "0".repeat(40),
            mode: 0o100644,
            utf8: Some(format!("{letters}\n").repeat(22_000)),
            bytes_hex: None,
        })
    };
    let change = Change {
        path: "many".into(),
        before: version("ab"),
        after: version("cd"),
    };
    let mut room = room();
    for _ in 0..7 {
        let told = shown(&change, &mut room).unwrap();
        assert!(told["patch"].is_string());
        assert_eq!(told["compared"]["hunks_next"], Value::Null);
        assert_eq!(told["uncompared"], Value::Null);
        assert_eq!(told["compared"]["additions"], 22_000);
    }
    assert_eq!((room.truncated, room.hunks_cut), (false, false));
    // The eighth is given whole, and its hunks are not all told: what says
    // that versions were left out does not say so for the hunks.
    let told = shown(&change, &mut room).unwrap();
    assert!(told["patch"].is_string() && told["compared"]["hunks_next"].is_string());
    assert_eq!((room.truncated, room.hunks_cut), (false, true));
    // one past the lines a review compares still is given whole, and not compared
    (room.hunks_cut, room.work) = (false, 44_001);
    let told = shown(&change, &mut room).unwrap();
    assert!(told["patch"].is_string() && told["compared"].is_null());
    assert_eq!(told["uncompared"], "lines");
    assert_eq!((room.truncated, room.hunks_cut), (false, true));
    // a change the versions of which have no room is told so, as before
    room.versions = 1000;
    let again = shown(&change, &mut room).unwrap();
    assert!(again["patch"].is_null() && again["compared"].is_null());
    assert_eq!(again["uncompared"], "size");
    assert!(room.truncated);
}

#[test]
fn a_version_is_no_text_on_the_page_of_a_review_as_on_that_of_a_commit() {
    let version = |utf8: Option<&str>, bytes: &[u8]| {
        Some(Version {
            oid: "0".repeat(40),
            mode: 0o100644,
            utf8: utf8.map(str::to_owned),
            bytes_hex: Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
        })
    };
    let told = |before: Option<Version>, after: Option<Version>| {
        let (path, mut room) = ("file".to_owned(), room());
        let change = Change {
            path,
            before,
            after,
        };
        shown(&change, &mut room).unwrap()
    };
    // no UTF-8 and no NUL in it: text, given whole and compared
    let latin = told(None, version(None, b"caf\xe9\n"));
    assert_eq!(latin["uncompared"], Value::Null);
    assert_eq!(latin["compared"]["hunks"][0]["lines"][0], "+caf\u{fffd}");
    assert!(
        latin["patch"]
            .as_str()
            .unwrap()
            .ends_with("+caf\u{fffd}\n+\n")
    );
    // UTF-8 with a NUL in it: no text, and neither given nor compared
    let nul = told(version(Some("a\n"), b"a\n"), version(Some("a\0b"), b"a\0b"));
    assert_eq!(nul["uncompared"], "binary");
    assert!(nul["patch"].is_null() && nul["compared"].is_null());
    let image = told(None, version(None, b"\x89PNG\0\0"));
    assert_eq!(image["uncompared"], "binary");
    assert!(image["patch"].is_null() && image["compared"].is_null());
    // whatever is told, a change with its versions given is not said to be no text
    for change in [&latin, &nul, &image] {
        assert!(change["patch"].is_null() || change["uncompared"] != "binary");
    }
    // a version that is no UTF-8 and has no bytes is not what a review holds
    let none = Some(Version {
        bytes_hex: None,
        ..version(None, b"").unwrap()
    });
    let change = Change {
        path: "file".into(),
        before: None,
        after: none,
    };
    assert!(matches!(
        shown(&change, &mut room()),
        Err(Error::Integrity(_))
    ));
}

#[test]
fn bytes_that_are_no_utf8_are_told_apart_and_counted_as_they_are_written() {
    let version = |bytes: &[u8]| {
        Some(Version {
            oid: "0".repeat(40),
            mode: 0o100644,
            utf8: None,
            bytes_hex: Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
        })
    };
    let change = |before: &[u8], after: &[u8]| Change {
        path: "file".into(),
        before: version(before),
        after: version(after),
    };
    // two lines that differ in a byte that is no UTF-8 alone are told otherwise
    let told = shown(&change(b"caf\xe8\n", b"caf\xe9\n"), &mut room()).unwrap();
    let patch = told["patch"].as_str().unwrap();
    assert!(
        patch.ends_with("-caf\u{fffd}\n-\n+caf\u{fffd}\n+\n"),
        "{patch}"
    );
    // each by the line of the text it is in and where in that line
    let marks = alt_json::to_string(&told["byte_marks"]).unwrap();
    assert_eq!(marks, "[[2,4,232],[4,4,233]]");
    let lines: Vec<&str> = patch.split('\n').collect();
    assert_eq!((lines[2], lines[4]), ("-caf\u{fffd}", "+caf\u{fffd}"));
    let hunk = &told["compared"]["hunks"][0];
    assert_eq!(hunk["lines"][0], "-caf\u{fffd}");
    assert_eq!(hunk["lines"][1], "+caf\u{fffd}");
    let marks = alt_json::to_string(&hunk["byte_marks"]).unwrap();
    assert_eq!(marks, "[[0,4,232],[1,4,233]]");
    // a text that holds the characters such bytes are and were written as has none
    let text = Change {
        path: "file".into(),
        before: None,
        after: Some(Version {
            utf8: Some("caf\u{e9}\u{f7e9}\u{fffd}\n".into()),
            ..version(b"").unwrap()
        }),
    };
    let told = shown(&text, &mut room()).unwrap();
    assert_eq!(alt_json::to_string(&told["byte_marks"]).unwrap(), "[]");
    // Such a byte is written in three and told beside the text in more:
    // sixty thousand of them are given, and take of the room no less than
    // they and what is told of them are written in.
    let mut left = room();
    let told = shown(&change(b"", &[0xe9; 60_000]), &mut left).unwrap();
    let written = told["patch"].as_str().unwrap().len()
        + alt_json::to_vec(&told["byte_marks"]).unwrap().len();
    assert!(written > 900_000);
    let took = room().versions - left.versions;
    assert!(took >= written && left.versions < room().versions);
    // seventy thousand are written in more than there is room for
    let mut left = room();
    let told = shown(&change(b"", &[0xe9; 70_000]), &mut left).unwrap();
    assert!(told["patch"].is_null());
    assert_eq!(told["uncompared"], "size");
    assert!(left.truncated);
}

#[test]
fn versions_as_large_as_the_room_left_take_all_of_it_and_a_byte_more_is_not_given() {
    let change = |len: usize| Change {
        path: "file".into(),
        before: None,
        after: Some(Version {
            oid: "0".repeat(40),
            mode: 0o100644,
            utf8: Some("a".repeat(len)),
            bytes_hex: None,
        }),
    };
    // what a text of one line without a byte that is marked is written in
    let told = shown(&change(1000), &mut room()).unwrap();
    let marks = alt_json::to_vec(&told["byte_marks"]).unwrap();
    let written = told["patch"].as_str().unwrap().len() + marks.len();
    assert_eq!(marks, b"[]");
    for (versions, given) in [(written, true), (written + 1, true), (written - 1, false)] {
        let mut left = Room { versions, ..room() };
        let told = shown(&change(1000), &mut left).unwrap();
        assert_eq!(told["patch"].is_string(), given, "{versions}");
        assert_eq!(left.truncated, !given, "{versions}");
        // given, it takes what it is written in; not given, nothing
        let after = if given { versions - written } else { versions };
        assert_eq!(left.versions, after, "{versions}");
        // and what follows it is held to what is left
        let next = shown(&change(1000), &mut left).unwrap();
        assert!(next["patch"].is_null() && left.versions == after);
    }
}

#[test]
fn half_of_the_workers_verify_reviews_at_once_and_one_more_is_told_to_come_again() {
    let reviews = Reviews::of(3);
    let (first, second) = (reviews.begin().unwrap(), reviews.begin().unwrap());
    assert!(matches!(reviews.begin(), Err(Error::Busy(_))));
    assert!(matches!(reviews.begin(), Err(Error::Busy(_))));
    drop(first);
    let third = reviews.begin().unwrap();
    assert!(reviews.begin().is_err());
    drop((second, third));
    assert_eq!(reviews.under_way.load(Ordering::Acquire), 0);
    // one worker has its one review
    let alone = Reviews::of(1);
    let _place = alone.begin().unwrap();
    assert!(alone.begin().is_err());
}
