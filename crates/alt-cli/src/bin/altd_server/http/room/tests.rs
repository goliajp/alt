//! The arithmetic of the room.

use super::{Room, counted_from, served_of};

/// With the files a shell gives by default on macOS and on Linux, and
/// with as many as a service is given: twenty-three open at rest, the
/// server's own and one repository, and four workers.
#[test]
fn the_connections_served_are_what_the_files_leave_room_for() {
    let (others, kept) = (23, 4 * super::A_REQUEST);
    assert_eq!(served_of(256, others, kept, 256), 43);
    assert_eq!(served_of(1024, others, kept, 256), 197);
    assert_eq!(served_of(65536, others, kept, 256), 256);
    assert_eq!(served_of(65536, others, kept, 100_000), 13099);
    // sixteen repositories kept open leave less
    assert_eq!(served_of(1024, 5 + 16 * 18, kept, 256), 143);
    // and where they leave nothing, one connection is served all the same
    assert_eq!(served_of(256, 5 + 16 * 18, kept, 256), 1);
    assert_eq!(served_of(48, others, kept, 256), 1);
}

/// A process that cannot list its files has none left to open: it is
/// taken to have room for the one connection it always serves, and
/// for what the files leave once they are listed again. One that never
/// could list them counts from the files it may have.
#[test]
fn files_that_cannot_be_listed_leave_room_for_one_or_are_taken_for_those_of_a_server() {
    let room = |listed: bool| Room {
        files: 1024,
        kept: 4 * super::A_REQUEST,
        most: 256,
        others: None,
        listed,
    };
    assert_eq!(room(true).with(&|| 0, &|| None), 1);
    assert_eq!(room(true).with(&|| 0, &|| Some(23)), 197);
    // the files of the connections are none of the others
    assert_eq!(room(true).with(&|| 100, &|| Some(123)), 197);
    assert_eq!(room(false).with(&|| 0, &|| None), (1024 - 128 - 16) / 5);
    assert_eq!(room(false).with(&|| 0, &|| Some(23)), 197);
}

#[test]
fn a_limit_of_files_that_is_none_is_not_said_as_a_number() {
    let said = counted_from(1024);
    assert_eq!(
        said,
        "the room is what 1024 files leave with 128 taken to be open"
    );
    let said = counted_from(usize::MAX);
    assert!(said.starts_with("the room is what files without a limit leave with 128"));
}
