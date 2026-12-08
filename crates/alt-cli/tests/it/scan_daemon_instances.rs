//! A daemon the system gives no inotify instance, as when the other
//! daemons and programs of the user hold all there are: it says so on
//! `status`, answers what a direct run answers, and watches the tree
//! once an instance is given back.

use alt_os::process::Command;

use crate::scan_daemon::{Stop, daemon_pid, run, watches, write};

/// Runs, in a user namespace of its own where the user may hold two
/// inotify instances: a process that takes both, `status` through the
/// daemon, which the daemon serves short of an instance, the end of
/// that process, a change, and `status` again, in the repository it runs
/// in. Each `status` leaves its output and its errors in `<n>.out` and
/// `<n>.err` in the directory it is given.
const SHORT: &str = "set -e\n\
                     echo 2 > /proc/sys/user/max_inotify_instances\n\
                     python3 -c \"$HOLDS\" \"$NOTES\" \"$1/held\" &\n\
                     i=0\n\
                     while [ ! -e \"$1/held\" ] && [ $i -lt 3000 ]; do sleep 0.01; i=$((i + 1)); done\n\
                     \"$ALT\" status > \"$1/1.out\" 2> \"$1/1.err\"\n\
                     kill $!\n\
                     wait $! || true\n\
                     echo changed > a.txt\n\
                     \"$ALT\" status > \"$1/2.out\" 2> \"$1/2.err\"";

/// Notes itself, takes every inotify instance there is, and says so.
const HOLDS: &str = "import ctypes, os, sys, time\n\
                     open(sys.argv[1], 'a').write('%d\\n' % os.getpid())\n\
                     c = ctypes.CDLL(None, use_errno=True)\n\
                     held = [c.inotify_init1(0) for _ in range(2)]\n\
                     assert min(held) >= 0 and c.inotify_init1(0) < 0, held\n\
                     open(sys.argv[2], 'w').close()\n\
                     time.sleep(300)\n";

#[test]
fn a_daemon_short_of_inotify_instances_says_so_and_watches_once_one_is_given_back() {
    let dir = crate::scene::Scene::new();
    let root = &dir.path().join("r");
    std::fs::create_dir(root).unwrap();
    run(root, &["init"], false);
    write(root, "a.txt", "aaaa\n");
    run(root, &["add", "."], false);
    run(root, &["commit", "-m", "base"], false);
    let clean = run(root, &["status"], false);
    let alt = crate::alt_command();
    let mut short = Command::new("unshare");
    short.args(["-Ur", "sh", "-c", SHORT, "sh"]).arg(dir.path());
    short.current_dir(root);
    for (name, value) in alt.get_envs() {
        match value {
            Some(value) => short.env(name, value),
            None => short.env_remove(name),
        };
    }
    short
        .env_remove("ALT_NO_DAEMON")
        .env("ALT_DAEMON_IDLE_MS", "60000");
    // where the commands of the other daemon tests look for the user's settings
    short.env("XDG_CONFIG_HOME", root.join(".alt/test-config"));
    short
        .env("ALT", alt.get_program())
        .env("HOLDS", HOLDS)
        .env("NOTES", dir.notes());
    let ran = short.output().unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let stop = Stop(daemon_pid(root), true);
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
    let said = read("1.err");
    assert!(
        said.contains("warning: the daemon does not watch this working tree")
            && said.contains("fs.inotify.max_user_instances"),
        "{said}"
    );
    assert_eq!(read("1.out"), clean);
    // an instance was given back: the tree is watched from the next scan on
    assert_eq!(read("2.err"), "");
    assert!(
        read("2.out").contains("modified:   a.txt"),
        "{}",
        read("2.out")
    );
    assert_eq!(read("2.out"), run(root, &["status"], false));
    assert_eq!(watches(stop.0).0, 1);
}
