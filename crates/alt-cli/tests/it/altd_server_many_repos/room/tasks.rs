//! A server that may have no more threads: a connection it can start no
//! thread for is told there is no room, and the next is taken.

use super::*;

/// The tasks the server may have, threads all of them.
const TASKS: usize = 16;
/// Its threads at rest: the first, the one that takes the connections,
/// the one that moves the line, and four workers.
const REST: usize = 7;

impl Started {
    fn threads(&self) -> usize {
        let status = fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let threads = status
            .lines()
            .find_map(|line| line.strip_prefix("Threads:"));
        threads.unwrap().trim().parse().unwrap()
    }

    /// A kernel without the pids controller takes the bound of a scope
    /// and holds nobody to it.
    fn is_bound_to(&self, tasks: usize) {
        let group = fs::read_to_string(format!("/proc/{}/cgroup", self.child.id())).unwrap();
        let scope = group.lines().find_map(|line| line.strip_prefix("0::"));
        let file = format!("/sys/fs/cgroup{}/pids.max", scope.unwrap_or_default());
        let most = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("this kernel bounds no tasks: {file}: {e}"));
        assert_eq!(most.trim(), tasks.to_string());
    }

    fn has_threads(&self, threads: usize) {
        let until = Instant::now() + Duration::from_secs(30);
        while self.threads() != threads {
            let now = self.threads();
            assert!(Instant::now() < until, "{now} threads, and not {threads}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
#[ignore = "bounds the tasks of the server with a scope of systemd, which root alone starts"]
fn a_server_that_can_start_no_thread_tells_the_connection_so_and_takes_the_next() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let scope = format!("exec systemd-run --scope --quiet -p TasksMax={TASKS}");
    // a connection that says nothing keeps its thread this long
    let server = started_as(&scope, &origin, &[("ALT_SERVER_IO_TIMEOUT_MS", "60000")]);
    server.is_bound_to(TASKS);
    server.has_threads(REST);
    let free = TASKS - REST;
    let occupants: Vec<TcpStream> = (0..free)
        .map(|_| TcpStream::connect(&server.address).unwrap())
        .collect();
    server.has_threads(TASKS);
    // one more has no thread, nor is there one to tell it so
    for _ in 0..3 {
        let answer = answered(TcpStream::connect(&server.address).unwrap());
        assert!(answer.starts_with("HTTP/1.1 503 "), "{answer}");
        assert!(answer.ends_with("the server has no room for another connection\n"));
    }
    server.settles_at(1 + 2 * free);
    drop(occupants);
    server.has_threads(REST);
    let answered = listed(&format!("http://{}/", server.address));
    assert!(answered.contains("refs/heads/main"), "{answered}");
}

/// With no `/proc` the server cannot list its files, at its start or
/// ever: it counts its room from the files it may have open, with as
/// many taken to be open as a server has, and serves.
#[test]
#[ignore = "takes /proc away from the server in a mount namespace, which root alone makes"]
fn a_server_that_can_never_list_its_files_counts_its_room_from_their_limit() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let apart = "ulimit -n 1024 && exec unshare -m sh -c 'umount -l /proc && exec \"$0\" \"$@\"'";
    let server = started_as(apart, &origin, &[]);
    assert_eq!(server.room, (1024 - 128 - 4 * 4) / 5);
    let answered = listed(&format!("http://{}/", server.address));
    assert!(answered.contains("refs/heads/main"), "{answered}");
}
