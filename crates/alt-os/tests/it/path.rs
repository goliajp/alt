use alt_os::path;
#[cfg(windows)]
use alt_os::path::Unfit;
use std::path::Path;

fn a_path_and_its_bytes_turn_into_each_other() {
    for text in ["plain", "dir/file", "\u{540d}\u{524d}/\u{1f600}.txt", ""] {
        let made = path::from_bytes(text.as_bytes()).unwrap();
        assert_eq!(made, Path::new(text));
        assert_eq!(path::bytes(made), Some(text.as_bytes()));
    }
    // what separates the names of a path of the system is left as it is
    let native = Path::new("dir").join("file");
    let bytes = path::bytes(&native).unwrap();
    let separator = if cfg!(windows) { '\\' } else { '/' };
    assert_eq!(bytes, format!("dir{separator}file").as_bytes());
    assert_eq!(path::from_bytes(bytes).unwrap(), native);
}

fn bytes_that_are_not_utf8_are_a_path_where_a_path_is_bytes() {
    let bytes = b"caf\xe9/\xff";
    let made = path::from_bytes(bytes);
    #[cfg(unix)]
    assert_eq!(path::bytes(made.unwrap()), Some(&bytes[..]));
    #[cfg(windows)]
    assert_eq!(made.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
}

fn a_path_of_a_repository_is_one_of_the_system_and_back() {
    for kept in ["file", "dir/file", "a/b/c/\u{540d}.txt", "with space/x.y.z"] {
        let native = path::from_repo(kept.as_bytes()).unwrap();
        let expected: std::path::PathBuf = kept.split('/').collect();
        assert_eq!(native, expected, "{kept}");
        // the system reads it as the same names
        let names: Vec<_> = native.components().collect();
        assert_eq!(names.len(), kept.split('/').count(), "{kept}");
        assert_eq!(path::to_repo(&native).unwrap(), kept.as_bytes(), "{kept}");
    }
    let joined = Path::new("dir").join("sub").join("file");
    assert_eq!(path::to_repo(&joined).unwrap(), &b"dir/sub/file"[..]);
    #[cfg(windows)]
    {
        let native = path::from_repo(b"dir/file").unwrap();
        assert_eq!(native.to_str(), Some(r"dir\file"));
        // both separators of Windows are the one of a repository
        assert_eq!(
            path::to_repo(Path::new(r"dir\sub/file")).unwrap(),
            &b"dir/sub/file"[..]
        );
    }
}

/// Names a repository made elsewhere may hold: on the systems where a
/// path is bytes each is a file like another.
const ELSEWHERE: [&[u8]; 12] = [
    b"back\\slash",
    b"dir/C:",
    b"file:stream",
    b"dir/ends. ",
    b"dot./file",
    b"nul",
    b"dir/AUX.txt",
    b"com1 .log/x",
    b"lpt\xc2\xb9",
    b"what?",
    b"a/tab\there",
    b"caf\xe9",
];

#[cfg(unix)]
fn every_path_of_a_repository_is_a_path_where_a_path_is_bytes() {
    for kept in ELSEWHERE {
        let native = path::from_repo(kept).unwrap();
        assert_eq!(path::bytes(&native), Some(kept));
        assert_eq!(path::to_repo(&native).unwrap(), kept);
    }
}

#[cfg(windows)]
fn a_path_of_a_repository_windows_cannot_hold_is_refused_with_the_reason() {
    let reasons = [
        Unfit::Character('\\'),
        Unfit::Character(':'),
        Unfit::Character(':'),
        Unfit::EndsInDotOrSpace,
        Unfit::EndsInDotOrSpace,
        Unfit::Device,
        Unfit::Device,
        Unfit::Device,
        Unfit::Device,
        Unfit::Character('?'),
        Unfit::Character('\t'),
        Unfit::NotUtf8,
    ];
    for (kept, reason) in ELSEWHERE.into_iter().zip(reasons) {
        let shown = String::from_utf8_lossy(kept);
        assert_eq!(path::from_repo(kept), Err(reason), "{shown}");
    }
    for device in [
        "CON",
        "prn.txt",
        "Aux",
        "COM9",
        "LPT1.x.y",
        "conin$",
        "CONOUT$",
        "com\u{b2}",
        "Lpt\u{b3}.txt",
    ] {
        assert_eq!(path::from_repo(device.as_bytes()), Err(Unfit::Device));
    }
    // names that only begin like one of these are names like any other
    for fits in [
        "null",
        "con1",
        "com",
        "com10",
        "comx",
        "lpt",
        "auxiliary.txt",
        "a.nul",
        ".nul",
        "nul_",
        "..",
        ".",
        ".git",
        "a..b",
        "a b",
        "a\u{7f}b",
        "\u{7f}",
        "COM0",
        "lpt0",
        "com0.txt",
        "LPT0.x.y",
    ] {
        assert!(path::from_repo(fits.as_bytes()).is_ok(), "{fits}");
    }
}

/// What is refused is what Windows would not have kept under its name.
#[cfg(windows)]
fn what_is_refused_is_what_windows_does_not_keep_under_its_name() {
    let root = alt_os::temp::tempdir().unwrap();
    for name in ["ends.", "ends ", "nul", "what?", "file:stream"] {
        assert!(path::from_repo(name.as_bytes()).is_err());
        let _ = std::fs::write(root.path().join(name), b"x");
        let kept: Vec<_> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(!kept.iter().any(|kept| kept == name), "{name}: {kept:?}");
        for kept in kept {
            std::fs::remove_file(root.path().join(kept)).unwrap();
        }
    }
}

/// What is taken is what Windows keeps under its name.
#[cfg(windows)]
fn what_is_taken_is_what_windows_keeps_under_its_name() {
    let root = alt_os::temp::tempdir().unwrap();
    let taken = [
        "a\u{7f}b", "\u{7f}", "com10", "null", ".nul", "a b", "a..b", "COM0", "lpt0", "com0.txt",
    ];
    for name in taken {
        let native = path::from_repo(name.as_bytes()).unwrap();
        std::fs::write(root.path().join(&native), name).unwrap();
        let kept: Vec<_> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(kept, [name], "{name:?}");
        std::fs::remove_file(root.path().join(&native)).unwrap();
    }
}

tests![
    a_path_and_its_bytes_turn_into_each_other,
    bytes_that_are_not_utf8_are_a_path_where_a_path_is_bytes,
    a_path_of_a_repository_is_one_of_the_system_and_back,
    #[cfg(unix)]
    every_path_of_a_repository_is_a_path_where_a_path_is_bytes,
    #[cfg(windows)]
    a_path_of_a_repository_windows_cannot_hold_is_refused_with_the_reason,
    #[cfg(windows)]
    what_is_refused_is_what_windows_does_not_keep_under_its_name,
    #[cfg(windows)]
    what_is_taken_is_what_windows_keeps_under_its_name,
];
