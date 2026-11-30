//! A commit that changed more than one answer holds is told a page of files at
//! a time, and a file with more lines than one answer holds a part at a time.
use super::pages::{
    hex, import, imported_changes, imported_commit, init, reading, reading_long, unhex, write,
};
use super::*;
use crate::database::git::{ok, text};

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn the_changes_past_what_an_answer_holds_are_asked_for_page_after_page() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let commit = |message: &str| {
        ok(work, &f.token, &["add", "-A"]);
        ok(work, &f.token, &["commit", "-qm", message]);
        text(ok(work, &f.token, &["rev-parse", "HEAD"]))
    };
    // two hundred and fifty small files
    for n in 0..250 {
        write(
            work,
            format!("many/f{n:03}").as_bytes(),
            format!("{n}\n").as_bytes(),
        );
    }
    let many = commit("many");
    // twenty-four files of four thousand long lines each
    let long = |n: usize| -> String {
        (0..4000)
            .map(|line| format!("file {n} line {line} {}\n", "x".repeat(40)))
            .collect()
    };
    for n in 0..24 {
        write(work, format!("long/f{n:02}").as_bytes(), long(n).as_bytes());
    }
    let longs = commit("long");
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let changes = |commit: &str, query: &str| {
        let path = format!("/web/repositories/repository/commits/{commit}/changes{query}");
        let (status, page) = get(&server, &path, &reader);
        assert_eq!(status, 200, "{page}");
        page
    };
    let names = |page: &Value| -> Vec<String> {
        (page["changes"].as_array().unwrap().iter())
            .map(|change| String::from_utf8(unhex(change["path"].as_str().unwrap())).unwrap())
            .collect()
    };

    // a hundred files to a page, each file once and in the order of the tree
    let first = changes(&many, "");
    assert_eq!(
        (&first["files"], &first["next"]),
        (&json!(250), &json!("100"))
    );
    assert_eq!(changes(&many, "?after=0"), first);
    let second = changes(&many, "?after=100");
    assert_eq!(second["next"], "200");
    let third = changes(&many, "?after=200");
    assert_eq!((names(&third).len(), &third["next"]), (50, &Value::Null));
    let all: Vec<String> = (0..250).map(|n| format!("many/f{n:03}")).collect();
    assert_eq!([names(&first), names(&second), names(&third)].concat(), all);
    let end = changes(&many, "?after=250");
    assert_eq!(
        (&end["changes"], &end["next"], &end["files"]),
        (&json!([]), &Value::Null, &json!(250))
    );

    // Twenty-four files of which each is told two thousand lines: a page ends
    // before the file that takes what is written of it past what a page holds,
    // and the next begins with that file.
    let (mut after, mut pages, mut seen) = (String::new(), 0, Vec::new());
    loop {
        let page = changes(&longs, &after);
        let written = alt_json::to_vec(&page["changes"]).unwrap().len();
        assert!(
            written <= 2 * 1024 * 1024 && !names(&page).is_empty(),
            "{written}"
        );
        for change in page["changes"].as_array().unwrap() {
            let compared = &change["compared"];
            assert_eq!(
                (&compared["additions"], &compared["hunks_next"]),
                (&json!(4000), &json!("2000"))
            );
            assert_eq!(
                compared["hunks"][0]["lines"].as_array().unwrap().len(),
                2000
            );
        }
        seen.extend(names(&page));
        pages += 1;
        match page["next"].as_str() {
            Some(next) => after = format!("?after={next}"),
            None => break,
        }
    }
    assert!(pages > 1, "{pages} pages");
    assert_eq!(
        seen,
        (0..24).map(|n| format!("long/f{n:02}")).collect::<Vec<_>>()
    );

    // the rest of one file is asked for by its path, from the line an answer
    // says: the parts together are the file, each beginning where the last ended
    let (mut given, mut lines, mut starts) = (0, Vec::new(), Vec::new());
    loop {
        let query = format!("?path={}&after={given}", hex(b"long/f03"));
        let page = changes(&longs, &query);
        let compared = &page["changes"][0]["compared"];
        assert_eq!(compared["additions"], 4000);
        let hunks = compared["hunks"].as_array().unwrap();
        assert_eq!(hunks.len(), 1);
        starts.push(hunks[0]["new_start"].as_u64().unwrap());
        assert_eq!(hunks[0]["old_start"], 1);
        for line in hunks[0]["lines"].as_array().unwrap() {
            lines.push(line.as_str().unwrap().strip_prefix('+').unwrap().to_owned() + "\n");
        }
        match compared["hunks_next"].as_str() {
            Some(next) => given = next.parse().unwrap(),
            None => break,
        }
    }
    assert_eq!(lines.concat(), long(3));
    assert_eq!(starts, [1, 2001]);
    // past the last line there is nothing more of it
    let query = format!("?path={}&after=4000", hex(b"long/f03"));
    let past = changes(&longs, &query);
    assert_eq!(past["changes"][0]["compared"]["hunks"], json!([]));
    assert_eq!(past["changes"][0]["compared"]["hunks_next"], Value::Null);
}

/// Two hundred and fifty files moved to another directory are more pairs than
/// are searched for a file that was renamed and changed: each is found by its
/// very content all the same, and the page says the search was not made. A
/// commit of more files than are found says so, and tells those found.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_commit_past_what_is_searched_and_found_says_what_was_left_out() {
    let mut f = Fixture::new();
    let (server, _, _) = reading_long(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let (email, at) = ("importer@example.test", 1_700_000_000);
    let wide: Vec<String> = (0..50_001).map(|n| format!("wide/f{n:05}")).collect();
    let files: Vec<(&str, &str)> = wide.iter().map(|path| (path.as_str(), "x")).collect();
    let mut stream = imported_commit(1, email, at + 1, &files);
    let many: String = (0..250)
        .map(|n| format!("M 100644 inline many/f{n:03}\ndata 3\n{n:03}\n"))
        .collect();
    stream += &imported_changes(2, email, at + 2, &format!("D wide\n{many}"));
    stream += &imported_changes(3, email, at + 3, "R many moved\n");
    import(work, stream.as_bytes());
    let rev = |name: &str| text(ok(work, &f.token, &["rev-parse", name]));
    let (found_past, moved) = (rev("main~2"), rev("main"));
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    // a session lasts a minute, and the push of fifty thousand files may take one
    let reader = login(&server, "reader").0;
    let changes = |commit: &str, query: &str| {
        let path = format!("/web/repositories/repository/commits/{commit}/changes{query}");
        get(&server, &path, &reader)
    };

    let (status, page) = changes(&moved, "");
    assert_eq!(status, 200, "{page}");
    assert_eq!(
        (&page["files"], &page["similar_renames"]),
        (&json!(250), &json!(false))
    );
    for (n, change) in page["changes"].as_array().unwrap().iter().enumerate() {
        let told = (
            &change["kind"],
            &change["similarity"],
            &change["uncompared"],
        );
        assert_eq!(told, (&json!("renamed"), &json!(100), &json!("identical")));
        let paths = (&change["display_path"], &change["previous_display_path"]);
        assert_eq!(
            paths,
            (
                &json!(format!("moved/f{n:03}")),
                &json!(format!("many/f{n:03}"))
            )
        );
    }

    // fifty thousand and one files in one commit: fifty thousand are found
    let (status, page) = changes(&found_past, "");
    assert_eq!(status, 200, "{page}");
    assert_eq!(
        (&page["files"], &page["files_truncated"]),
        (&json!(50_000), &json!(true))
    );
    assert_eq!(
        (&page["next"], &page["changes"][99]["display_path"]),
        (&json!("100"), &json!("wide/f00099"))
    );
    let (_, last) = changes(&found_past, "?after=49950");
    assert_eq!(last["changes"].as_array().unwrap().len(), 50);
    assert_eq!(
        (&last["next"], &last["changes"][49]["display_path"]),
        (&Value::Null, &json!("wide/f49999"))
    );
    assert_eq!(changes(&found_past, "?after=50000").1["changes"], json!([]));
    assert_eq!(changes(&found_past, "?after=50001").0, 409);
    // a file past those found is not one of the commit to ask for by its path
    assert_eq!(
        changes(&found_past, &format!("?path={}", hex(b"wide/f49999"))).0,
        200
    );
    assert_eq!(
        changes(&found_past, &format!("?path={}", hex(b"wide/f50000"))).0,
        409
    );
}

/// Asked for without what changed in them, the files of a commit are the same
/// files, each with its sizes and none compared.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn the_files_a_commit_changed_are_told_alone_where_no_more_is_asked() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    init(work, &f.token);
    for name in ["a.txt", "b.txt", "c.bin"] {
        write(work, name.as_bytes(), format!("{name}\0\n").as_bytes());
    }
    ok(work, &f.token, &["add", "-A"]);
    ok(work, &f.token, &["commit", "-qm", "three"]);
    let url = format!("{}/git/repository", server.url);
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let commit = text(ok(work, &f.token, &["rev-parse", "HEAD"]));
    let base = format!("/web/repositories/repository/commits/{commit}/changes");
    let (status, whole) = get(&server, &base, &reader);
    let (brief_status, brief) = get(&server, &format!("{base}?brief=1"), &reader);
    assert_eq!((status, brief_status), (200, 200), "{whole} {brief}");
    let told = |page: &Value, field: &str| -> Vec<Value> {
        let changes = page["changes"].as_array().unwrap().iter();
        changes.map(|change| change[field].clone()).collect()
    };
    for field in ["path", "kind", "after", "after_bytes", "after_mode"] {
        assert_eq!(told(&brief, field), told(&whole, field), "{field}");
    }
    assert_eq!(told(&whole, "uncompared"), vec![json!("binary"); 3]);
    assert_eq!(told(&brief, "uncompared"), vec![json!("unasked"); 3]);
    assert_eq!(get(&server, &format!("{base}?brief=0"), &reader).0, 409);
    assert_eq!(
        get(&server, &format!("{base}?brief=1&path=61"), &reader).0,
        409
    );
}
