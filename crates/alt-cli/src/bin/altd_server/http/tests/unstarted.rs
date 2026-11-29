//! A connection whose thread cannot be started: it is told there is no
//! room, counted out again, and the server goes on with the next.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;

/// A server with room for four, which answers every request with its
/// target, and what it shares with its threads.
fn server() -> (std::net::SocketAddr, Arc<Shared>) {
    let limits = within(GRACE);
    let server = Server::listen("127.0.0.1:0", limits, (4, 2), &LOOPBACK, &LOOPBACK).unwrap();
    let (address, shared) = (server.server_addr(), Arc::clone(&server.shared));
    std::thread::spawn(move || {
        while let Ok(request) = server.recv() {
            let said = format!("{:?} {} ", request.method(), request.url());
            request.respond(Response::from_string(said));
        }
    });
    (address, shared)
}

/// All that a connection which sends nothing is answered, to its end.
fn heard(address: std::net::SocketAddr) -> String {
    let (_stream, mut reader) = connected(address);
    let mut all = String::new();
    reader.read_to_string(&mut all).unwrap();
    all
}

fn no_room(answer: &str) -> bool {
    answer.starts_with("HTTP/1.1 503 ")
        && answer.ends_with("the server has no room for another connection\n")
}

/// Waits until `waiting` connections stand in the line and `refused`
/// are being told there is no room.
fn lined(shared: &Shared, waiting: usize, refused: usize) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let line = shared.line.0.lock().unwrap();
        let now = (line.waiting.len(), line.refused);
        drop(line);
        if now == (waiting, refused) {
            return;
        }
        assert!(Instant::now() < until, "{now:?} in line and refused");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Four connections that are served: each was answered.
fn four(address: std::net::SocketAddr) -> Vec<(TcpStream, BufReader<TcpStream>)> {
    let mut held: Vec<_> = (0..4).map(|_| connected(address)).collect();
    for (stream, reader) in &mut held {
        stream.write_all(b"GET /held HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(response(reader).1, b"Get /held ");
    }
    held
}

/// Nothing is left counted of the connections that were told: `open`
/// are served, each with its socket and, once its thread has it, the
/// handle it is watched through.
fn counted_out(shared: &Shared, open: usize) {
    assert_eq!(shared.open.load(Ordering::Acquire), open);
    let until = Instant::now() + Duration::from_secs(30);
    while shared.files.load(Ordering::Acquire) != 2 * open {
        let files = shared.files.load(Ordering::Acquire);
        assert!(
            Instant::now() < until,
            "{files} files of {open} connections"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_connection_that_came_and_has_no_thread_is_told_and_the_next_is_taken() {
    let (address, shared) = server();
    shared.unstarted.store(true, Ordering::Release);
    for _ in 0..3 {
        let answer = heard(address);
        assert!(no_room(&answer), "{answer}");
    }
    counted_out(&shared, 0);
    shared.unstarted.store(false, Ordering::Release);
    answered(address);
}

#[test]
fn a_connection_from_the_line_that_has_no_thread_is_told_and_the_line_moves_on() {
    let (address, shared) = server();
    let mut held = four(address);
    let (_waits, mut reader) = connected(address);
    lined(&shared, 1, 0);
    shared.unstarted.store(true, Ordering::Release);
    // one of the four ends, and the first in line is to be served
    held.pop();
    let mut answer = String::new();
    reader.read_to_string(&mut answer).unwrap();
    assert!(no_room(&answer), "{answer}");
    shared.unstarted.store(false, Ordering::Release);
    // the line holds nothing it would wait for: one that comes is served,
    // and the one behind it once another of the four has ended
    held.push(connected(address));
    let (mut stream, mut reader) = connected(address);
    lined(&shared, 1, 0);
    held.remove(0);
    stream.write_all(b"GET /lined HTTP/1.1\r\n\r\n").unwrap();
    assert_eq!(response(&mut reader).1, b"Get /lined ");
    lined(&shared, 0, 0);
    counted_out(&shared, 4);
}

#[test]
fn a_connection_that_is_refused_and_has_no_thread_is_told_and_counted_out() {
    let (address, shared) = server();
    let mut held = four(address);
    let mut waiting: Vec<_> = (0..4).map(|_| connected(address)).collect();
    lined(&shared, 4, 0);
    shared.unstarted.store(true, Ordering::Release);
    // the line is full: each that comes is refused at once
    for _ in 0..12 {
        let answer = heard(address);
        assert!(no_room(&answer), "{answer}");
    }
    // and none of them is left counted among those being told
    lined(&shared, 4, 0);
    shared.unstarted.store(false, Ordering::Release);
    held.pop();
    let (stream, reader) = &mut waiting[0];
    stream.write_all(b"GET /lined HTTP/1.1\r\n\r\n").unwrap();
    assert_eq!(response(reader).1, b"Get /lined ");
}
