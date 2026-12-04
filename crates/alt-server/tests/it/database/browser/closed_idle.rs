//! A request of these tests goes on a connection of its own. The server
//! closes a connection that waits longer than its time for the next request;
//! a client that takes up a kept connection just as that happens has its
//! request answered with a reset, which macOS reports as `EINVAL` where a
//! timeout is set on the socket after it.
use super::*;

/// Requests sent at gaps that go across the time the server waits for a
/// request on a connection, a twentieth of a millisecond apart, are answered:
/// where a kept connection were taken up, one of them would be taken up as
/// the server closes it.
#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn requests_at_gaps_across_the_time_a_connection_waits_are_answered() {
    let mut f = Fixture::new();
    let browser = browser(&mut f);
    let (factory, mut options) = Running::parts(&f, None, vec![]);
    options.header_timeout = Duration::from_millis(100);
    let server = Running::serve(factory, options, Some(browser), false);
    for step in 0..400 {
        let asked = send(&server, "GET", "/web/session", None, None, None, None);
        assert_eq!(asked.status(), 401, "at {step}");
        // read to its end, as an answer on a connection kept for another is
        asked.into_string().unwrap();
        std::thread::sleep(Duration::from_micros(90_000 + step * 50));
    }
}
