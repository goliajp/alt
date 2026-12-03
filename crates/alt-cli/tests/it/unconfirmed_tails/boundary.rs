use super::*;

#[test]
fn what_the_check_says_goes_is_what_the_next_writer_says_it_cut_and_what_it_cut() {
    for (n, log) in LOGS.iter().enumerate() {
        let tmp = crate::scene::Scene::new();
        let dir = tmp.path();
        let (first, markers) = repo(dir);
        lag(dir, &markers);
        damage(dir, n, first[n]);
        let before = lens(dir);

        let (code, said, told) = fsck(dir);
        assert_eq!(code, Some(3), "{log}: {said}");
        let tail = format!(
            "unconfirmed tail: {log} reads up to byte {}; the {} byte(s) after it were never \
             confirmed as synced, the record at byte {} does not read, and a whole record begins",
            first[n],
            before[n] - first[n],
            first[n]
        );
        assert!(said.contains(&tail), "{log}: {said}");
        assert!(said.contains("fatal: fsck: unconfirmed tail: "), "{said}");
        assert!(said.contains("copy the .alt directory"), "{log}: {said}");
        assert!(told.0[*log] >= before[n] - first[n], "{log}: {said}");
        assert!(told.1 > 0 && !told.2.is_empty(), "{log}: {said}");
        let json = alt(dir, &["fsck", "--json"]);
        assert_eq!(json.status.code(), Some(3), "{log}");
        assert!(stderr(&json).contains("\"kind\":\"unconfirmed_tail\""));

        // a command that writes a ref and nothing else: the files end
        // where it cut them, the log one operation after
        let wrote = alt(dir, &["tag", "after"]);
        assert!(wrote.status.success(), "{log}: {}", stderr(&wrote));
        assert_eq!(warned(&wrote), told, "{log}: {}", stderr(&wrote));
        assert_eq!(went(dir, before), told.0, "{log}");

        let (code, said, told) = fsck_once_staged_again(dir);
        assert_eq!((code, told), (Some(0), Told::default()), "{log}: {said}");
        assert!(said.ends_with("every record verified\n"), "{log}: {said}");
        assert!(!said.contains("never"), "{log}: {said}");
    }
}

#[test]
fn the_same_record_before_the_boundary_is_damage_and_nothing_is_cut() {
    for (n, log) in LOGS.iter().enumerate() {
        let tmp = crate::scene::Scene::new();
        let dir = tmp.path();
        let (first, _) = repo(dir);
        // the markers record everything as synced
        damage(dir, n, first[n]);
        let before = LOGS.map(|log| fs::read(dir.join(".alt").join(log)).unwrap());

        let (code, said, told) = fsck(dir);
        assert_eq!(code, Some(128), "{log}: {said}");
        assert!(!said.contains("unconfirmed tail"), "{log}: {said}");
        assert_eq!(told, Told::default(), "{log}");
        fs::write(dir.join("new.txt"), "new\n").unwrap();
        let wrote = alt(dir, &["add", "new.txt"]);
        assert!(!stderr(&wrote).contains("discarded"), "{log}: {wrote:?}");
        for (file, before) in LOGS.iter().zip(&before) {
            let now = fs::read(dir.join(".alt").join(file)).unwrap();
            assert!(now.starts_with(before), "{log}: {file} was cut");
        }
        assert_eq!(fsck(dir).0, Some(128), "{log}");
    }
}

fn relaxed(dir: &Path, args: &[&str]) -> Output {
    let mut command = alt_command(dir, args);
    command.env("ALT_RELAXED_DURABILITY", "1").output().unwrap()
}

#[test]
fn without_a_boundary_that_holds_the_same_record_is_damage_and_nothing_is_cut() {
    // the markers gone, and the markers of a store whose last writes were
    // not synced
    for gone in [true, false] {
        for (n, log) in LOGS.iter().enumerate() {
            let tmp = crate::scene::Scene::new();
            let dir = tmp.path();
            let (first, _) = repo(dir);
            if gone {
                for marker in MARKERS {
                    fs::remove_file(dir.join(".alt").join(marker)).unwrap();
                }
            } else {
                fs::write(dir.join("r.txt"), "relaxed\n").unwrap();
                ok(relaxed(dir, &["add", "r.txt"]));
                ok(relaxed(dir, &["commit", "-m", "not synced"]));
            }
            damage(dir, n, first[n]);
            let before = LOGS.map(|log| fs::read(dir.join(".alt").join(log)).unwrap());

            let (code, said, told) = fsck(dir);
            assert_eq!(code, Some(128), "{gone} {log}: {said}");
            assert!(!said.contains("unconfirmed tail"), "{gone} {log}: {said}");
            assert_eq!(told, Told::default(), "{gone} {log}");
            fs::write(dir.join("new.txt"), "new\n").unwrap();
            let wrote = alt(dir, &["add", "new.txt"]);
            assert!(!stderr(&wrote).contains("discarded"), "{log}: {wrote:?}");
            for (file, before) in LOGS.iter().zip(&before) {
                let now = fs::read(dir.join(".alt").join(file)).unwrap();
                assert!(now.starts_with(before), "{gone} {log}: {file} was cut");
            }
            assert_eq!(fsck(dir).0, Some(128), "{gone} {log}");
        }
    }
}

#[test]
fn a_command_the_daemon_runs_says_what_it_cut() {
    let tmp = crate::scene::Scene::new();
    let dir = tmp.path();
    let (first, markers) = repo(dir);
    lag(dir, &markers);
    damage(dir, 0, first[0]);
    let (code, said, told) = fsck(dir);
    assert_eq!(code, Some(3), "{said}");

    fs::write(dir.join("new.txt"), "new\n").unwrap();
    let mut command = alt_command(dir, &["add", "new.txt"]);
    command.env_remove("ALT_NO_DAEMON");
    // the daemon the command starts goes away by itself
    let wrote = command.env("ALT_DAEMON_IDLE_MS", "1500").output().unwrap();
    assert!(wrote.status.success(), "{}", stderr(&wrote));
    let socket = dir.join(".alt/daemon.sock");
    assert!(
        alt_os::socket::connect_at_once(&socket).is_ok(),
        "the command did not go through a daemon"
    );
    assert_eq!(warned(&wrote), told, "{}", stderr(&wrote));
    // the index still names what went with the cut (the daemon's socket
    // is in the directory: no file is read back here)
    assert_eq!(alt(dir, &["fsck"]).status.code(), Some(128));
    ok(alt(dir, &["add", "."]));
    assert_eq!(alt(dir, &["fsck"]).status.code(), Some(0));
}
