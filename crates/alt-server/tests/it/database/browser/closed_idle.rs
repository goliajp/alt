//! A request of these tests goes on a connection of its own: one the server
//! closed as idle is not taken up again for it. A client that sends a body on
//! such a connection is answered with a reset, which no client can tell from
//! a request lost on its way, and which macOS reports as `EINVAL` where a
//! timeout is set on the socket after it.
use super::*;
use std::io::Read as _;

/// The server closes a connection idle for longer than its time, and a
/// request with a body sent after that is answered.
#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn a_request_after_the_server_closed_an_idle_connection_is_answered() {
    let mut f = Fixture::new();
    user(&mut f, "browser", true);
    let browser = browser(&mut f);
    let (factory, mut options) = Running::parts(&f, None, vec![]);
    options.connection_timeout = Duration::from_millis(300);
    let server = Running::serve(factory, options, Some(browser), false);
    let asked = send(&server, "GET", "/web/session", None, None, None, None);
    assert_eq!(asked.status(), 401);
    // read to its end, as an answer on a connection kept for another request is
    asked.into_string().unwrap();
    // a connection opened after that one was last used is closed after it:
    // once the server has closed this one, it has closed that one
    let address = server.url.trim_start_matches("http://");
    let mut later = std::net::TcpStream::connect(address).unwrap();
    later
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    assert_eq!(later.read(&mut [0; 1]).unwrap(), 0);
    let (cookie, _) = login(&server, "browser");
    assert!(cookie.starts_with("__Host-alt_session="));
}
