//! A process its parent asks about while another reads what the system
//! tells of it.

use std::io::Read;
use std::time::{Duration, Instant};

#[test]
fn a_process_taken_between_the_open_and_the_read_of_its_stat_has_ended() {
    let mut child = super::Command::new("true").spawn().unwrap();
    let id = child.id();
    let until = Instant::now() + Duration::from_secs(10);
    while !super::ended(id) {
        assert!(Instant::now() < until, "it never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut stat = std::fs::File::open(format!("/proc/{id}/stat")).unwrap();
    child.wait().unwrap();
    let mut read = Vec::new();
    let came = stat.read_to_end(&mut read);
    assert_eq!(came.as_ref().unwrap_err().raw_os_error(), Some(3));
    assert!(super::over::told_ended(came.map(|_| read)));
}
