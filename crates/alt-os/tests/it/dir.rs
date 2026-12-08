use alt_os::dir::{Dir, Kind};
use alt_os::temp;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

/// Makes `link` a link to the directory `to`: a symbolic link, and on
/// Windows a junction, which every account may make there.
pub fn link_to_directory(to: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    {
        let made = alt_os::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

fn listed(directory: &Dir) -> Vec<(OsString, Kind)> {
    let mut entries = Vec::new();
    let each =
        |entry: alt_os::dir::Entry<'_>| entries.push((entry.name().to_owned(), entry.kind()));
    directory.each(each).unwrap();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn tree() -> temp::TempDir {
    let root = temp::tempdir().unwrap();
    std::fs::write(root.path().join("file"), b"x").unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();
    std::fs::write(root.path().join("sub").join("inner"), b"y").unwrap();
    std::fs::create_dir(root.path().join("sub").join("deeper")).unwrap();
    link_to_directory(&root.path().join("sub"), &root.path().join("to-sub"));
    root
}

fn a_directory_lists_what_is_in_it_and_what_each_is() {
    let root = tree();
    let directory = Dir::open(root.path()).unwrap();
    let expected = [
        ("file", Kind::File),
        ("sub", Kind::Dir),
        ("to-sub", Kind::Link),
    ];
    let expected = expected.map(|(name, kind)| (OsString::from(name), kind));
    assert_eq!(listed(&directory), expected);
    // every walk begins with the first entry
    assert_eq!(listed(&directory), expected);

    let empty = Dir::open(&root.path().join("sub").join("deeper")).unwrap();
    assert_eq!(listed(&empty), []);
}

fn a_directory_of_many_entries_is_listed_to_its_end() {
    let root = temp::tempdir().unwrap();
    let names: Vec<String> = (0..3000)
        .map(|n| format!("entry-{n:04}-{}", "x".repeat(60)))
        .collect();
    for name in &names {
        std::fs::write(root.path().join(name), b"").unwrap();
    }
    let found = listed(&Dir::open(root.path()).unwrap());
    assert_eq!(found.len(), names.len());
    for ((name, kind), expected) in found.iter().zip(&names) {
        assert_eq!((name.to_str(), *kind), (Some(&expected[..]), Kind::File));
    }
}

fn a_directory_under_one_is_opened_by_its_name_and_a_link_is_not_followed() {
    let root = tree();
    let directory = Dir::open(root.path()).unwrap();
    let sub = directory.open_child(OsStr::new("sub")).unwrap().unwrap();
    let expected = [("deeper", Kind::Dir), ("inner", Kind::File)];
    assert_eq!(
        listed(&sub),
        expected.map(|(name, kind)| (OsString::from(name), kind))
    );
    let deeper = sub.open_child(OsStr::new("deeper")).unwrap().unwrap();
    assert_eq!(listed(&deeper), []);

    for none in ["file", "to-sub", "missing"] {
        assert!(
            directory.open_child(OsStr::new(none)).unwrap().is_none(),
            "{none}"
        );
    }
    for not_one in ["", ".", "..", "sub/deeper"] {
        let error = directory.open_child(OsStr::new(not_one)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{not_one}");
    }
    // by its path a link is followed
    let through = Dir::open(&root.path().join("to-sub")).unwrap();
    assert_eq!(listed(&through).len(), 2);
}

fn an_entry_tells_what_the_file_system_keeps_of_it() {
    let root = temp::tempdir().unwrap();
    let written = UNIX_EPOCH + Duration::new(1_000_000_000, 123_456_700);
    let file = std::fs::File::create(root.path().join("file")).unwrap();
    (&file).write_all(b"five!").unwrap();
    file.set_modified(written).unwrap();
    drop(file);
    std::fs::hard_link(root.path().join("file"), root.path().join("same")).unwrap();
    std::fs::write(root.path().join("other"), b"").unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();

    let mut found = Vec::new();
    let each = |entry: alt_os::dir::Entry<'_>| {
        found.push((entry.name().to_owned(), entry.stat().unwrap()));
    };
    Dir::open(root.path()).unwrap().each(each).unwrap();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let [file, other, same, sub] = &found[..] else {
        panic!("{found:?}")
    };
    assert_eq!((file.1.size, other.1.size), (5, 0));
    assert_eq!(file.1.modified, Some(written));
    let told = std::fs::metadata(root.path().join("sub")).unwrap();
    assert_eq!(sub.1.modified, Some(told.modified().unwrap()));
    // made after the content was written and dated back
    assert!(file.1.changed.unwrap() > written);
    // a file has one number under all its names, and no two have one
    assert!(file.1.file.is_some());
    assert_eq!(file.1.file, same.1.file);
    assert_ne!(file.1.file, other.1.file);
    assert_ne!(file.1.file, sub.1.file);
    assert_eq!((file.1.kind, sub.1.kind), (Kind::File, Kind::Dir));
    // what the index of a working tree holds of a file: on Linux and
    // macOS the device and the bits the file was made with
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let path = root.path().join("other");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();
        let mut asked = None;
        let each = |entry: alt_os::dir::Entry<'_>| {
            if entry.name() == "other" {
                asked = Some(entry.stat().unwrap());
            }
        };
        Dir::open(root.path()).unwrap().each(each).unwrap();
        let asked = asked.unwrap();
        let told = std::fs::metadata(&path).unwrap();
        assert_eq!(asked.permissions, Some(0o750));
        assert_eq!(asked.device, Some(told.dev()));
        assert_eq!(asked.file, Some(told.ino()));
        assert_eq!(file.1.device, asked.device);
        assert_eq!(file.1.permissions.map(|bits| bits & 0o111), Some(0));
    }
    #[cfg(windows)]
    assert_eq!((file.1.device, file.1.permissions), (None, None));
}

/// On Linux and macOS an entry is asked about when it is asked for, and
/// tells what has its name by then.
#[cfg(unix)]
fn an_entry_swapped_since_it_was_listed_tells_what_it_is_now() {
    let root = temp::tempdir().unwrap();
    std::fs::write(root.path().join("swapped"), b"x").unwrap();
    let path = root.path().join("swapped");
    let mut seen = None;
    let each = |entry: alt_os::dir::Entry<'_>| {
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("elsewhere", &path).unwrap();
        seen = Some((entry.kind(), entry.stat().unwrap().kind));
    };
    Dir::open(root.path()).unwrap().each(each).unwrap();
    assert_eq!(seen, Some((Kind::File, Kind::Link)));
}

fn a_directory_stays_open_while_its_path_changes() {
    let root = tree();
    let sub = Dir::open(&root.path().join("sub")).unwrap();
    std::fs::rename(root.path().join("sub"), root.path().join("moved")).unwrap();
    assert_eq!(listed(&sub).len(), 2);
    assert!(sub.open_child(OsStr::new("deeper")).unwrap().is_some());
}

fn what_is_no_directory_is_not_opened_as_one() {
    let root = tree();
    let error = Dir::open(&root.path().join("file")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
    let error = Dir::open(&root.path().join("missing")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

tests![
    a_directory_lists_what_is_in_it_and_what_each_is,
    a_directory_of_many_entries_is_listed_to_its_end,
    a_directory_under_one_is_opened_by_its_name_and_a_link_is_not_followed,
    an_entry_tells_what_the_file_system_keeps_of_it,
    #[cfg(unix)]
    an_entry_swapped_since_it_was_listed_tells_what_it_is_now,
    a_directory_stays_open_while_its_path_changes,
    what_is_no_directory_is_not_opened_as_one,
];
