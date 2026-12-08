use alt_os::process::Command;
use alt_os::zone::{Zone, days_from_civil};

tests![
    an_instant_has_one_offset_on_every_system,
    a_name_is_the_zone_of_the_system_where_it_has_one_and_else_the_one_carried,
    a_name_no_release_has_is_no_zone_on_any_system,
    the_directory_tzdir_names_stands_before_the_zones_of_the_system,
    the_database_is_the_file_its_sums_name_of_the_sources_the_script_names,
];

/// Noon UTC of a day in a zone, and the seconds the zone was, is or by
/// its rule will be east of UTC then: offsets to the second, years with
/// summer time kept twice, years before 1970 and after 2037.
const OFFSETS: &[(&str, (i64, i64, i64), i32)] = &[
    ("Africa/Monrovia", (1900, 1, 1), -2588),
    ("Africa/Monrovia", (1971, 6, 1), -2670),
    ("Africa/Monrovia", (1972, 6, 1), 0),
    ("Africa/Casablanca", (2013, 6, 1), 3600),
    ("Africa/Casablanca", (2013, 7, 20), 0),
    ("Africa/Casablanca", (2013, 8, 20), 3600),
    ("Africa/Casablanca", (2013, 12, 1), 0),
    ("Africa/Casablanca", (2020, 5, 1), 0),
    ("Africa/Casablanca", (2020, 7, 1), 3600),
    ("America/New_York", (1883, 1, 1), -17762),
    ("America/New_York", (1943, 1, 15), -14400),
    ("America/New_York", (1960, 1, 15), -18000),
    ("America/New_York", (1974, 1, 15), -14400),
    ("America/New_York", (2005, 4, 7), -14400),
    ("America/New_York", (2040, 7, 1), -14400),
    ("America/New_York", (2040, 1, 1), -18000),
    ("America/New_York", (2500, 7, 1), -14400),
    ("Asia/Tokyo", (1950, 7, 1), 36000),
    ("Asia/Tokyo", (1950, 12, 1), 32400),
    ("Asia/Tokyo", (2024, 7, 1), 32400),
    ("Europe/London", (1970, 1, 1), 3600),
    ("Europe/London", (1941, 7, 1), 7200),
    ("Europe/London", (2050, 7, 1), 3600),
    ("Europe/London", (2050, 1, 1), 0),
    ("Europe/Dublin", (1971, 1, 15), 3600),
    ("Europe/Dublin", (2050, 1, 15), 0),
    ("Europe/Dublin", (2050, 7, 15), 3600),
    ("Australia/Lord_Howe", (2045, 1, 1), 39600),
    ("Australia/Lord_Howe", (2045, 7, 1), 37800),
    ("Australia/Lord_Howe", (1980, 1, 1), 36000),
    ("America/Sao_Paulo", (2005, 1, 7), -7200),
    ("America/Sao_Paulo", (2030, 1, 1), -10800),
    ("Asia/Kathmandu", (1980, 1, 1), 19800),
    ("Asia/Kathmandu", (1990, 1, 1), 20700),
    ("Pacific/Apia", (2011, 12, 29), -36000),
    ("Pacific/Apia", (2012, 1, 1), 50400),
    ("America/Caracas", (2010, 1, 1), -16200),
    ("America/Caracas", (2017, 1, 1), -14400),
    ("Asia/Kolkata", (1943, 1, 1), 23400),
    ("Asia/Kolkata", (2038, 1, 20), 19800),
    ("Antarctica/Troll", (2030, 1, 1), 0),
    ("Antarctica/Troll", (2030, 7, 1), 7200),
    ("EST", (2026, 7, 1), -18000),
    ("EST5EDT", (2026, 7, 1), -14400),
    ("EST5EDT", (2026, 1, 1), -18000),
    ("UTC", (2026, 1, 1), 0),
    ("Japan", (1950, 7, 1), 36000),
    ("Etc/GMT+12", (2026, 1, 1), -43200),
];

fn noon((year, month, day): (i64, i64, i64)) -> i64 {
    days_from_civil(year, month, day) * 86_400 + 12 * 3600
}

/// The offsets are those of the release carried, whatever release the
/// system has files of and however they were compiled.
fn an_instant_has_one_offset_on_every_system() {
    for (name, day, offset) in OFFSETS {
        let carried = Zone::carried(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(carried.offset_at(noon(*day)), *offset, "{name} {day:?}");
        assert!(!carried.approximate());
    }
}

/// Where the system keeps the zone database, on the systems that keep
/// one.
const KEPT: &str = "/usr/share/zoneinfo";

fn a_name_is_the_zone_of_the_system_where_it_has_one_and_else_the_one_carried() {
    // a directory `TZDIR` names that has nothing in it changes nothing
    let nothing = alt_os::temp::tempdir().unwrap();
    let mut of_the_system = 0;
    let mut names: Vec<&str> = OFFSETS.iter().map(|(name, ..)| *name).collect();
    names.dedup();
    for name in names {
        let found = Zone::within(Some(name), None);
        assert_eq!(found, Zone::within(Some(name), Some(nothing.path())));
        let kept = std::path::Path::new(KEPT).join(name);
        let expected = if cfg!(unix) && kept.is_file() {
            of_the_system += 1;
            // a whole path names the file at it
            Zone::within(kept.to_str(), None)
        } else {
            Zone::carried(name).unwrap()
        };
        assert_eq!(found, expected, "{name}");
    }
    println!("     {of_the_system} of the names are files of the system");
}

fn a_name_no_release_has_is_no_zone_on_any_system() {
    for nothing in ["Nowhere/Zone", "Asia/", "PST", "JST", "IST", "ACT"] {
        assert!(Zone::carried(nothing).is_none(), "{nothing}");
        assert_eq!(Zone::within(Some(nothing), None), Zone::utc(), "{nothing}");
    }
    // what spells a rule is one, by which the number is hours west
    assert_eq!(Zone::within(Some("GMT+3"), None).offset_at(0), -3 * 3600);
    assert_eq!(Zone::within(Some("JST-9"), None).offset_at(0), 9 * 3600);
}

/// What the child says of Tokyo with `TZDIR` naming `directory`.
fn said_with(directory: Option<&std::path::Path>) -> String {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.env(crate::CHILD, "zone").env_remove("TZDIR");
    if let Some(directory) = directory {
        child.env("TZDIR", directory);
    }
    let output = child.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The child of the test below.
pub fn child() -> ! {
    let tokyo = Zone::of(Some("Asia/Tokyo"));
    let paris = Zone::of(Some("Europe/Paris"));
    let at = noon((2024, 7, 1));
    print!("{} {}", tokyo.offset_at(at), paris.offset_at(at));
    std::process::exit(0)
}

fn the_directory_tzdir_names_stands_before_the_zones_of_the_system() {
    let directory = alt_os::temp::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("Asia")).unwrap();
    // New York under the name of Tokyo, written as the zone it is by
    // the rule alone: a file of the second version with empty tables
    let mut file = Vec::new();
    for _ in 0..2 {
        file.extend(b"TZif2");
        file.extend([0; 15]);
        for count in [0u32, 0, 0, 0, 1, 1] {
            file.extend(count.to_be_bytes());
        }
        file.extend((-18_000i32).to_be_bytes());
        file.extend([0, 0, b'X']);
    }
    file.extend(b"\nEST5EDT,M3.2.0,M11.1.0\n");
    std::fs::write(directory.path().join("Asia/Tokyo"), file).unwrap();
    assert_eq!(said_with(None), "32400 7200");
    // and what the directory does not have is found as without it
    assert_eq!(said_with(Some(directory.path())), "-14400 7200");
    let within = Zone::within(Some("Asia/Tokyo"), Some(directory.path()));
    assert_eq!(within.offset_at(noon((2024, 7, 1))), -14_400);
    assert_eq!(within.offset_at(noon((2024, 1, 1))), -18_000);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn the_database_is_the_file_its_sums_name_of_the_sources_the_script_names() {
    let database = include_bytes!("../../src/zone/database.bin");
    let sums = include_str!("../../src/zone/database.sums");
    let lines: Vec<Vec<&str>> = sums.lines().map(|line| line.split(' ').collect()).collect();
    let [sources @ .., last] = lines.as_slice() else {
        panic!("{sums}");
    };
    let digest = hex(&alt_hash::sha256(database));
    assert_eq!(last[..], ["sha256", &digest, "", "database.bin"]);
    // the script spells a digest as two strings on two lines
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/zone-database.py"
    );
    let mut script = std::fs::read_to_string(script).unwrap();
    script.retain(|character| !character.is_whitespace() && character != '"');
    let release = alt_os::zone::CARRIED;
    let named = [
        format!("tzcode{release}.tar.gz"),
        format!("tzdata{release}.tar.gz"),
        format!("windowsZones-{}.xml", alt_os::zone::CLDR),
    ];
    assert_eq!(sources.len(), named.len());
    for (source, name) in sources.iter().zip(named) {
        let [kind, digest, "", file] = source[..] else {
            panic!("{source:?}");
        };
        assert_eq!((kind, file, digest.len()), ("sha512", name.as_str(), 128));
        assert!(script.contains(digest), "{name}");
    }
}
