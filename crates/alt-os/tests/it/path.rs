use alt_os::path;
use std::path::Path;

fn a_path_and_its_bytes_turn_into_each_other() {
    for text in ["plain", "dir/file", "\u{540d}\u{524d}/\u{1f600}.txt", ""] {
        let made = path::from_bytes(text.as_bytes()).unwrap();
        assert_eq!(made, Path::new(text));
        assert_eq!(path::bytes(made), Some(text.as_bytes()));
    }
}

fn bytes_that_are_not_utf8_are_a_path_where_a_path_is_bytes() {
    let bytes = b"caf\xe9/\xff";
    let made = path::from_bytes(bytes);
    #[cfg(unix)]
    assert_eq!(path::bytes(made.unwrap()), Some(&bytes[..]));
    #[cfg(windows)]
    assert_eq!(made.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
}

tests![
    a_path_and_its_bytes_turn_into_each_other,
    bytes_that_are_not_utf8_are_a_path_where_a_path_is_bytes,
];
