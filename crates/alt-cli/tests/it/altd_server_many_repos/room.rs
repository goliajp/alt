//! How many connections a server serves at once for the files it may
//! have open, with as many as a shell gives on macOS and on Linux and as
//! many as a service is given; what one too many is told, and when.

use alt_os::process::Stdio;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use super::{listed, repository};

mod tasks;

/// How long the head of a request may take to come, and a connection
/// may wait for room.
const GRACE: Duration = Duration::from_millis(2500);

/// A server started under a limit of open files, ended when the test
/// lets go of it; where it listens, and the room it said it has.
struct Started {
    child: alt_os::process::Child,
    address: String,
    room: usize,
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn started(files: u32, repo: &Path, told: &[(&str, &str)]) -> Started {
    started_as(&format!("ulimit -n {files} && exec"), repo, told)
}

/// The server started by a shell that says `how` before its name.
fn started_as(how: &str, repo: &Path, told: &[(&str, &str)]) -> Started {
    let start = format!("{how} \"$0\" --bind 127.0.0.1:0");
    let mut child = crate::apart_command("sh")
        .args(["-c", &start, env!("CARGO_BIN_EXE_altd-server")])
        .env("ALT_SERVER_REPO", repo)
        // killed, it leaves what it wrote for a time beside the repository
        .env("ALT_SERVER_TEMP_DIR", repo.parent().unwrap())
        .env("ALT_SERVER_IO_TIMEOUT_MS", GRACE.as_millis().to_string())
        .envs(told.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(child.stderr.take().unwrap());
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        while said.read_line(&mut line).is_ok_and(|read| read > 0) {
            for begins in ["listening on ", "room for "] {
                if let Some(at) = line.find(begins) {
                    let word = line[at + begins.len()..].split_whitespace().next();
                    let _ = tell.send(word.unwrap().to_owned());
                }
            }
            line.clear();
        }
    });
    let next = || told.recv_timeout(Duration::from_secs(60));
    let address = next().expect("the server did not say where it listens");
    let room = next().expect("the server did not say what room it has");
    Started {
        child,
        address,
        room: room.parse().unwrap(),
    }
}

impl Started {
    /// The files the server has open: the sockets, the files bodies are
    /// received into, and the rest.
    fn files(&self) -> (usize, usize, usize) {
        let open = fs::read_dir(format!("/proc/{}/fd", self.child.id())).unwrap();
        let (mut sockets, mut bodies, mut rest) = (0, 0, 0);
        // one closed between the listing and the look at it is no file
        for to in open.filter_map(|entry| fs::read_link(entry.unwrap().path()).ok()) {
            let to = to.to_string_lossy().into_owned();
            match (to.starts_with("socket:"), to.ends_with("/body")) {
                (true, _) => sockets += 1,
                (false, true) => bodies += 1,
                (false, false) => rest += 1,
            }
        }
        (sockets, bodies, rest)
    }

    /// Waits until the server has `sockets` open, the one it listens at
    /// among them.
    fn settles_at(&self, sockets: usize) {
        let until = Instant::now() + Duration::from_secs(30);
        while self.files().0 != sockets {
            assert!(
                Instant::now() < until,
                "{} sockets, and not {sockets}",
                self.files().0
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A connection that sends the head of a push and the beginning of
    /// its body, and goes on with neither: it is served for as long as a
    /// body may take.
    fn occupant(&self) -> TcpStream {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let head = "POST /git-receive-pack HTTP/1.1\r\nHost: h\r\nContent-Type: \
                    application/x-git-receive-pack-request\r\nContent-Length: 100000\r\n\r\n0000";
        stream.write_all(head.as_bytes()).unwrap();
        stream
    }
}

/// What `stream` is answered, read to its end.
fn answered(mut stream: TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

/// The room the server said it has is what its files leave: those it may
/// have open, less those open at rest, less four for each of its four
/// workers, a fifth of the rest. That many connections are served; the
/// next wait in line and are told after the grace that there is no room;
/// once the others are gone the server answers.
fn served_within(files: u32) -> usize {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let server = started(files, &origin, &[]);
    let (sockets, bodies, rest) = server.files();
    assert_eq!((sockets, bodies), (1, 0));
    let left = (files as usize).saturating_sub(sockets + rest + 4 * 4);
    assert_eq!(server.room, (left / 5).clamp(1, 256), "{files} files");

    let room = server.room;
    let occupants: Vec<TcpStream> = (0..room).map(|_| server.occupant()).collect();
    server.settles_at(1 + 2 * room);
    let began = Instant::now();
    let late: Vec<TcpStream> = (0..3).map(|_| server.occupant()).collect();
    // each of them is a socket and no more while it waits
    server.settles_at(1 + 2 * room + 3);
    let (_, bodies, rest) = server.files();
    assert!(1 + 2 * room + 3 + bodies + rest <= files as usize);
    for stream in late {
        let answer = answered(stream);
        assert!(answer.starts_with("HTTP/1.1 503 "), "{answer}");
        assert!(answer.ends_with("the server has no room for another connection\n"));
    }
    let waited = began.elapsed();
    assert!(waited >= GRACE && waited < GRACE * 4, "{waited:?}");
    drop(occupants);
    let answered = listed(&format!("http://{}/", server.address));
    assert!(answered.contains("refs/heads/main"), "{answered}");
    room
}

#[test]
fn the_files_a_shell_gives_on_macos_leave_room_for_so_many_connections() {
    let room = served_within(256);
    assert!((40..60).contains(&room), "{room}");
}

#[test]
fn the_files_a_shell_gives_on_linux_leave_room_for_so_many_connections() {
    let room = served_within(1024);
    assert!((185..200).contains(&room), "{room}");
}

#[test]
fn the_files_a_service_is_given_leave_room_for_all_the_server_is_told_to_serve() {
    assert_eq!(served_within(65536), 256);
}

/// An address that is not of this host has a quarter of the room there
/// is, not of what the server was told: with the files a shell gives on
/// macOS that is fewer than the sixty-four it is told. One more from that
/// address is refused at once, and takes no place in the line.
#[test]
fn an_address_has_a_quarter_of_the_room_there_is() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let elsewhere = [
        ("ALT_SERVER_LOCAL_PEERS", "192.0.2.1"),
        ("ALT_SERVER_TRUSTED_PROXIES", "192.0.2.1"),
    ];
    let server = started(256, &origin, &elsewhere);
    let part = server.room / 4;
    assert!((10..15).contains(&part), "{part}");
    let occupants: Vec<TcpStream> = (0..part).map(|_| server.occupant()).collect();
    server.settles_at(1 + 2 * part);
    // one that took a place in the line would wait there for all of the grace
    for _ in 0..5 {
        assert!(crate::does_not_wait(GRACE, || {
            let began = Instant::now();
            let answer = answered(server.occupant());
            assert!(answer.starts_with("HTTP/1.1 503 "), "{answer}");
            began.elapsed()
        }));
    }
    server.settles_at(1 + 2 * part);
    drop(occupants);
}

/// The processor time, in ticks, the process `pid` has used.
fn ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let fields: Vec<&str> = stat
        .rsplit(')')
        .next()
        .unwrap()
        .split_whitespace()
        .collect();
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

/// The connections the server of the next test is to have room for.
const ROOM: usize = 2;

/// A server that may have few files open, those it has open as it starts,
/// the sixteen it keeps for itself and enough for [`ROOM`] connections,
/// is sent many more connections than that. It serves the few it has
/// files for, has as many wait and lets go of the rest; it never has more
/// files open than it may, and spends no time finding again and again
/// that it cannot take one; once they are gone it answers.
#[test]
fn a_server_with_few_files_is_not_filled_by_connections() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    // what the server has open as it starts, under a limit near the one
    // it is given
    let measured = started(48, &origin, &[]);
    let (sockets, _, rest) = measured.files();
    drop(measured);
    let few = sockets + rest + 4 * 4 + 5 * ROOM;
    let server = started(few as u32, &origin, &[]);
    let (sockets, _, rest) = server.files();
    let room = (few - sockets - rest - 4 * 4) / 5;
    assert_eq!(server.room, room);
    let open = format!("{sockets} sockets and {rest} other files open of {few}");
    assert!((1..=ROOM).contains(&room), "room {room}: {open}");
    let held = (0..120).filter_map(|_| TcpStream::connect(&server.address).ok());
    let held: Vec<TcpStream> = held.collect();
    // as many wait as are served; none is being refused any more
    server.settles_at(1 + 2 * room + room);
    let (sockets, bodies, rest) = server.files();
    assert!(
        sockets + bodies + rest <= few - 4 * 4,
        "{sockets} {bodies} {rest}"
    );
    let before = ticks(server.child.id());
    std::thread::sleep(Duration::from_secs(1));
    let spent = ticks(server.child.id()) - before;
    // a second is a hundred ticks of one thread that does not wait
    assert!(spent < 20, "{spent} ticks in a second");
    drop(held);
    let answered = listed(&format!("http://{}/", server.address));
    assert!(answered.contains("refs/heads/main"), "{answered}");
}
