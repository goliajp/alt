use super::*;

#[test]
fn days_and_dates_turn_into_each_other() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    assert_eq!(days_from_civil(2005, 4, 7), 12_880);
    assert_eq!(days_from_civil(2024, 2, 29), 19_782);
    for days in [
        -719_468, -1, 0, 58, 59, 60, 12_880, 19_782, 47_481, 2_932_896,
    ] {
        let (year, month, day) = civil_from_days(days);
        assert_eq!(days_from_civil(year, month, day), days, "{days}");
    }
    assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    assert_eq!(days_in_month(2024, 2), 29);
    assert_eq!(days_in_month(2100, 2), 28);
    assert_eq!(days_in_month(2000, 2), 29);
}

fn zone(changes: &[(i64, i32)], first: i32) -> Zone {
    Zone {
        changes: changes.to_vec(),
        ..Zone::fixed(first)
    }
}

#[test]
fn the_offset_at_an_instant_is_that_of_the_last_change_before_it() {
    let zone = zone(&[(100, 3600), (200, 0)], -60);
    assert_eq!(zone.offset_at(99), -60);
    assert_eq!(zone.offset_at(100), 3600);
    assert_eq!(zone.offset_at(199), 3600);
    assert_eq!(zone.offset_at(200), 0);
    assert_eq!(Zone::utc().offset_at(5), 0);
}

#[test]
fn a_local_time_had_twice_or_never_is_read_by_the_offset_before_the_change() {
    let hour = 3600;
    let change = 1_000_000;
    // the clock is put forward at `change`: the hour after it is skipped
    let forward = zone(&[(change, hour)], 0);
    assert_eq!(forward.offset_of_local(change - 1), 0);
    assert_eq!(forward.offset_of_local(change + 1800), 0);
    assert_eq!(forward.offset_of_local(change + 3600), hour);
    // and put back: the hour before it comes twice
    let back = zone(&[(change, 0)], hour);
    assert_eq!(back.offset_of_local(change - 1), hour);
    assert_eq!(back.offset_of_local(change + 1800), hour);
    assert_eq!(back.offset_of_local(change + 3600), 0);
}

/// Files of the zone database, as tzdata 2026f compiles them with
/// every change listed to 2037 and the rule for the years after in
/// the last line.
const TOKYO: &[u8] = include_bytes!("testdata/Asia_Tokyo");
const NEW_YORK: &[u8] = include_bytes!("testdata/America_New_York");
const SAO_PAULO: &[u8] = include_bytes!("testdata/America_Sao_Paulo");
const DUBLIN: &[u8] = include_bytes!("testdata/Europe_Dublin");
const KATHMANDU: &[u8] = include_bytes!("testdata/Asia_Kathmandu");
const LORD_HOWE: &[u8] = include_bytes!("testdata/Australia_Lord_Howe");
const MONROVIA: &[u8] = include_bytes!("testdata/Africa_Monrovia");

/// A zone database with the one file `Asia/Tokyo`, and beside it the
/// file of a system in New York.
fn database() -> (crate::temp::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = crate::temp::tempdir().unwrap();
    let (system, zones) = (dir.path().join("localtime"), dir.path().join("zones"));
    std::fs::create_dir_all(zones.join("Asia")).unwrap();
    std::fs::write(zones.join("Asia/Tokyo"), TOKYO).unwrap();
    std::fs::write(&system, NEW_YORK).unwrap();
    (dir, system, zones)
}

/// [`Zone::found`] on a system that keeps its zone in the file `system`
/// and the zone database under `zones`.
fn found_on(tz: Option<&str>, system: &Path, zones: &Path) -> Zone {
    let places = Places {
        given: None,
        kept: Some(zones),
        system: Some(system),
    };
    Zone::found(tz, &places)
}

fn carried(name: &str) -> Zone {
    Zone::carried(name).unwrap()
}

#[test]
fn tz_names_a_file_or_spells_a_rule_and_anything_else_is_utc() {
    let (dir, system, zones) = database();
    let found = |tz: Option<&str>| found_on(tz, &system, &zones);
    let tokyo = tzif::parse(TOKYO).unwrap();
    let by_path = zones.join("Asia/Tokyo").to_str().unwrap().to_owned();
    let after_a_colon = format!(":{by_path}");
    for named in ["Asia/Tokyo", ":Asia/Tokyo", &by_path, &after_a_colon] {
        assert_eq!(found(Some(named)), tokyo, "{named}");
    }
    for nothing in ["", ":", "Nowhere/Zone", ":Nowhere/Zone", "Asia", "Asia/"] {
        assert_eq!(found(Some(nothing)), Zone::utc(), "{nothing}");
    }
    assert_eq!(found(Some("JST-9")).offset_at(0), 9 * 3600);
    assert_eq!(found(Some(":<+0330>-3:30")).offset_at(0), 12_600);
    // a file stands before a rule of its name
    std::fs::write(zones.join("JST-9"), NEW_YORK).unwrap();
    assert_eq!(found(Some("JST-9")), tzif::parse(NEW_YORK).unwrap());
    drop(dir);
}

#[test]
fn the_zone_of_the_system_is_read_where_tz_is_not_set() {
    let (dir, system, zones) = database();
    let new_york = tzif::parse(NEW_YORK).unwrap();
    assert_eq!(found_on(None, &system, &zones), new_york);
    // one that has no such file, or one that is no zone, is in UTC
    std::fs::write(&system, b"not a zone").unwrap();
    assert_eq!(found_on(None, &system, &zones), Zone::utc());
    std::fs::remove_file(&system).unwrap();
    assert_eq!(found_on(None, &system, &zones), Zone::utc());
    drop(dir);
}

#[test]
fn a_zone_is_looked_for_where_tzdir_says_then_where_the_system_keeps_it_then_here() {
    let (dir, system, zones) = database();
    let given = dir.path().join("given");
    std::fs::create_dir_all(given.join("Asia")).unwrap();
    std::fs::write(given.join("Asia/Tokyo"), NEW_YORK).unwrap();
    std::fs::write(given.join("Asia/Kathmandu"), b"not a zone").unwrap();
    std::fs::create_dir_all(zones.join("Europe")).unwrap();
    std::fs::write(zones.join("Europe/Dublin"), KATHMANDU).unwrap();
    let places = |given| Places {
        given,
        kept: Some(&zones),
        system: Some(&system),
    };
    let found = |tz: &str, given| Zone::found(Some(tz), &places(given));
    let (new_york, tokyo) = (tzif::parse(NEW_YORK).unwrap(), tzif::parse(TOKYO).unwrap());
    // what the directory given has stands before the system's
    assert_eq!(found("Asia/Tokyo", Some(&given)), new_york);
    assert_eq!(found(":Asia/Tokyo", Some(&given)), new_york);
    assert_eq!(found("Asia/Tokyo", None), tokyo);
    // what it does not have is the system's
    let kathmandu = tzif::parse(KATHMANDU).unwrap();
    assert_eq!(found("Europe/Dublin", Some(&given)), kathmandu);
    assert_eq!(found("Europe/Dublin", None), kathmandu);
    // and what neither has, or has no zone under, is the one carried
    for given in [Some(given.as_path()), None] {
        assert_eq!(found("Asia/Kathmandu", given), carried("Asia/Kathmandu"));
        assert_eq!(found("Europe/Paris", given), carried("Europe/Paris"));
        assert_eq!(found("Nowhere/Zone", given), Zone::utc());
    }
    // a system that keeps no zones knows those carried
    let bare = Places {
        given: None,
        kept: None,
        system: None,
    };
    assert_eq!(
        Zone::found(Some("Asia/Tokyo"), &bare),
        carried("Asia/Tokyo")
    );
    assert_eq!(Zone::found(Some("JST-9"), &bare).offset_at(0), 9 * 3600);
    assert_eq!(Zone::found(Some("Nowhere/Zone"), &bare), Zone::utc());
    assert!(!carried("Asia/Tokyo").approximate());
    drop(dir);
}

/// What git wrote under glibc with `TZ` naming each zone, for a date
/// without a zone in each season.
#[test]
fn the_files_of_the_zone_database_are_read() {
    let april = days_from_civil(2005, 4, 7) * DAY + 22 * 3600;
    let january = days_from_civil(2005, 1, 7) * DAY + 22 * 3600;
    for (name, file, in_april, in_january) in [
        ("Asia/Tokyo", TOKYO, 9 * 3600, 9 * 3600),
        ("America/New_York", NEW_YORK, -4 * 3600, -5 * 3600),
        ("America/Sao_Paulo", SAO_PAULO, -3 * 3600, -2 * 3600),
        ("Europe/Dublin", DUBLIN, 3600, 0),
        ("Asia/Kathmandu", KATHMANDU, 20_700, 20_700),
        ("Australia/Lord_Howe", LORD_HOWE, 37_800, 39_600),
    ] {
        let zone = tzif::parse(file).expect(name);
        assert_eq!(zone.offset_of_local(april), in_april, "{name}");
        assert_eq!(zone.offset_of_local(january), in_january, "{name}");
    }
    // past the last change a file lists, by the rule that ends it
    let new_york = tzif::parse(NEW_YORK).unwrap();
    let summer = days_from_civil(2090, 7, 1) * DAY + 12 * 3600;
    let winter = days_from_civil(2090, 1, 1) * DAY + 12 * 3600;
    assert_eq!(new_york.offset_of_local(summer), -4 * 3600);
    assert_eq!(new_york.offset_of_local(winter), -5 * 3600);
    // and before the zone kept whole minutes
    let monrovia = tzif::parse(MONROVIA).unwrap();
    let noon = days_from_civil(1971, 6, 1) * DAY + 12 * 3600;
    assert_eq!(monrovia.offset_of_local(noon), -2670);
}

/// A file of the first version with one kind of local time, an hour
/// east, and `length` bytes in all: what follows the table is not
/// looked at.
#[cfg(unix)]
fn padded(length: usize) -> Vec<u8> {
    let mut bytes = b"TZif".to_vec();
    bytes.extend([0; 16]);
    for count in [0u32, 0, 0, 0, 1, 1] {
        bytes.extend(count.to_be_bytes());
    }
    bytes.extend(3600i32.to_be_bytes());
    bytes.extend([0, 0, b'X']);
    assert!(bytes.len() <= length);
    bytes.resize(length, 0);
    bytes
}

#[cfg(unix)]
#[test]
fn what_tz_names_is_read_only_where_it_is_a_file_of_a_length_a_zone_has() {
    let dir = crate::temp::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let longest = LONGEST as usize;
    std::fs::write(at("short"), padded(64)).unwrap();
    std::fs::write(at("longest"), padded(longest)).unwrap();
    std::fs::write(at("longer"), padded(longest + 1)).unwrap();
    std::fs::write(at("huge"), padded(64)).unwrap();
    let huge = std::fs::File::options().write(true).open(at("huge"));
    huge.unwrap().set_len(1 << 40).unwrap();
    let pipe = std::ffi::CString::new(at("pipe")).unwrap();
    // SAFETY: the path is NUL-terminated and outlives the call
    assert_eq!(unsafe { crate::sys::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    std::os::unix::fs::symlink(at("pipe"), at("to-the-pipe")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", at("to-zero")).unwrap();

    for read in ["short", "longest"] {
        let zone = Zone::of(Some(&at(read)));
        assert_eq!(zone.offset_at(0), 3600, "{read}");
        assert_eq!(Zone::of(Some(&format!(":{}", at(read)))), zone, "{read}");
    }
    let began = std::time::Instant::now();
    let unread = [
        "longer",
        "huge",
        "pipe",
        "to-the-pipe",
        "to-zero",
        "",
        "none",
    ];
    let unread = unread.map(at).into_iter();
    let elsewhere = ["/dev/zero", "/dev/null", "/dev/urandom", "/"];
    for named in unread.chain(elsewhere.map(str::to_owned)) {
        assert_eq!(Zone::of(Some(&named)), Zone::utc(), "{named}");
        assert_eq!(Zone::of(Some(&format!(":{named}"))), Zone::utc(), "{named}");
    }
    // nothing was read to its end or waited on
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
}
