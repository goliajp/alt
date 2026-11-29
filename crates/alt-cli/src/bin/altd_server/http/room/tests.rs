//! The arithmetic of the room.

use super::served_of;

/// With the files a shell gives by default on macOS and on Linux, and
/// with as many as a service is given: twenty-three open at rest, the
/// server's own and one repository, and four workers.
#[test]
fn the_connections_served_are_what_the_files_leave_room_for() {
    let (others, kept) = (23, 4 * super::A_REQUEST);
    assert_eq!(served_of(256, others, kept, 256), 54);
    assert_eq!(served_of(1024, others, kept, 256), 246);
    assert_eq!(served_of(65536, others, kept, 256), 256);
    assert_eq!(served_of(65536, others, kept, 100_000), 16374);
    // sixteen repositories kept open leave less
    assert_eq!(served_of(1024, 5 + 16 * 18, kept, 256), 178);
    // and where they leave nothing, one connection is served all the same
    assert_eq!(served_of(256, 5 + 16 * 18, kept, 256), 1);
    assert_eq!(served_of(48, others, kept, 256), 2);
}
