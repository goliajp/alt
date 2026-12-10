//! A repository that belongs to another user is not opened, as by git,
//! unless the user's configuration names it in `safe.directory`.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, fails, ok};

fn run(program: &str, repo: &Path, global: &Path, args: &[&str]) -> Output {
    let mut command = match program {
        "alt" => crate::alt_command(),
        other => crate::apart_command(other),
    };
    command
        .current_dir(repo)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", global)
        .env("HOME", repo.parent().unwrap())
        .env_remove("SUDO_UID")
        .args(args);
    command.output().unwrap()
}

#[test]
#[ignore = "needs root: gives a repository to another user"]
fn a_repository_of_another_user_is_opened_only_where_it_is_named_safe() {
    let pair = Pair::new();
    pair.write("f", "f\n");
    pair.commit_all("one");
    // a filter the repository names, which a command that reads would run
    let ran = pair.alt.join("ran");
    let filter = format!("touch '{}'; cat", ran.display());
    ok(crate::like_git::alt(
        &pair.alt,
        &["config", "filter.x.clean", &filter],
    ));
    std::fs::write(pair.alt.join(".gitattributes"), "* filter=x\n").unwrap();
    let global = pair.alt.parent().unwrap().join("global");
    std::fs::write(&global, "").unwrap();
    for (program, repo) in [("alt", &pair.alt), ("git", &pair.git)] {
        ok(run(program, repo, &global, &["status"]));
    }
    let _ = std::fs::remove_file(&ran);
    for repo in [&pair.alt, &pair.git] {
        std::os::unix::fs::chown(repo, Some(65534), None).unwrap();
    }
    for (program, repo) in [("alt", &pair.alt), ("git", &pair.git)] {
        let at = repo.canonicalize().unwrap();
        let wanted = format!(
            "fatal: detected dubious ownership in repository at '{0}'\n\
             To add an exception for this directory, call:\n\n\
             \tgit config --global --add safe.directory {0}\n",
            at.display()
        );
        for args in [&["status"][..], &["log", "-n", "1"], &["add", "f"]] {
            let said = fails(run(program, repo, &global, args), 128);
            assert!(said.starts_with(&wanted), "{program} {args:?}: {said}");
        }
    }
    assert!(!ran.exists(), "the filter of the repository was run");
    // and no store is made of a git repository that is another user's
    let to = pair.alt.parent().unwrap().join("imported");
    let import = ["import", to.to_str().unwrap()];
    let said = fails(run("alt", &pair.git, &global, &import), 128);
    assert!(said.contains("detected dubious ownership"), "{said}");
    assert!(!to.exists());
    // nor is one made for tasks
    let (from, tasks) = (pair.git.to_str().unwrap(), to.with_file_name("tasks"));
    let intake = [
        "intake",
        from,
        tasks.to_str().unwrap(),
        "--git",
        "/usr/bin/git",
    ];
    let said = fails(run("alt", &pair.alt, &global, &intake), 128);
    assert!(said.contains("detected dubious ownership"), "{said}");
    assert!(!tasks.exists());
    for (program, repo) in [("alt", &pair.alt), ("git", &pair.git)] {
        let at = repo.canonicalize().unwrap();
        for named in [at.to_str().unwrap().to_owned(), "*".to_owned()] {
            std::fs::write(&global, format!("[safe]\n\tdirectory = {named}\n")).unwrap();
            ok(run(program, repo, &global, &["status"]));
        }
        // named, and taken back
        let both = "[safe]\n\tdirectory = *\n\tdirectory =\n";
        std::fs::write(&global, both).unwrap();
        fails(run(program, repo, &global, &["status"]), 128);
        // named from the home of the user, as the directory the command
        // runs in, and by a path that leads through a symbolic link
        let above = at.parent().unwrap();
        let via = above.join("via");
        if via.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(above, &via).unwrap();
        }
        let name = at.file_name().unwrap().to_str().unwrap();
        let through = via.join(name);
        for named in [
            format!("~/{name}"),
            ".".to_owned(),
            through.to_str().unwrap().to_owned(),
            format!("{}/*", via.display()),
        ] {
            std::fs::write(&global, format!("[safe]\n\tdirectory = {named}\n")).unwrap();
            let opened = run(program, repo, &global, &["status"]);
            assert!(opened.status.success(), "{program} {named}");
        }
        // a path that begins nowhere names nothing
        std::fs::write(&global, format!("[safe]\n\tdirectory = {name}\n")).unwrap();
        fails(run(program, repo, &global, &["status"]), 128);
    }
}

/// What `git ls-remote` of `url` ends with and says.
fn asked(url: &str) -> Output {
    alt_testutil::git_command()
        .args(["ls-remote", url])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap()
}

#[test]
#[ignore = "needs root: gives a repository to another user"]
fn a_repository_of_another_user_is_served_only_where_it_is_named_safe() {
    let pair = Pair::new();
    pair.write("f", "f\n");
    pair.commit_all("one");
    let above = pair.alt.parent().unwrap();
    let global = above.join("global");
    std::fs::write(&global, "").unwrap();
    let env = |root: &'static str, at: &Path| {
        [
            (root, at.to_str().unwrap().to_owned()),
            ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
            ("GIT_CONFIG_GLOBAL", global.to_str().unwrap().to_owned()),
        ]
    };
    let serve = |root: &'static str, at: &Path| {
        let env = env(root, at);
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        crate::altd_server::spawn_server_with_env(&env)
    };
    let many = serve("ALT_SERVER_ROOT", above);
    let url = format!("http://{}/{}/", many.addr, "alt");
    assert_eq!(pair.alt.file_name().unwrap(), "alt");
    ok(asked(&url));
    // git looks at the directory it serves, which is the one inside
    for repo in [&pair.alt, &pair.git, &pair.git.join(".git")] {
        std::os::unix::fs::chown(repo, Some(65534), None).unwrap();
    }
    // git's server over HTTP serves it to no one: not to a fetch, not to
    // a push. git upload-pack run by hand serves any owner's repository
    // since 2.48, but its servers still look at the owner first
    let dubious = "fatal: detected dubious ownership in repository at";
    for service in ["git-upload-pack", "git-receive-pack"] {
        let git = alt_testutil::git_command()
            .arg("http-backend")
            .env("GIT_PROJECT_ROOT", above)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("REQUEST_METHOD", "GET")
            .env("PATH_INFO", "/git/info/refs")
            .env("QUERY_STRING", format!("service={service}"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", &global)
            .env_remove("SUDO_UID")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&git.stderr).into_owned();
        let told = ok(git);
        assert!(told.starts_with("Status: 500"), "git {service}: {told}");
        assert!(said.starts_with(dubious), "git {service}: {said}");
    }
    // nor does a server that was serving it, and it tells the one who
    // asks nothing of where the repository is
    let refused = asked(&url);
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!said.contains(above.to_str().unwrap()), "{said}");
    let mut many = many;
    let logged = many.drain_stderr();
    assert!(logged.contains(dubious), "{logged}");
    // one started on it alone does not start
    let alone = crate::apart_command(env!("CARGO_BIN_EXE_altd-server"))
        .args(["--bind", "127.0.0.1:0"])
        .envs(env("ALT_SERVER_REPO", &pair.alt))
        .env_remove("SUDO_UID")
        .output()
        .unwrap();
    assert!(!alone.status.success());
    let said = String::from_utf8_lossy(&alone.stderr).into_owned();
    assert!(said.starts_with(dubious), "{said}");
    // and no daemon holds its store
    let daemon = crate::apart_command(env!("CARGO_BIN_EXE_altd"))
        .arg(pair.alt.join(".alt"))
        .env("ALT_DAEMON_IDLE_MS", "100")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", &global)
        .env_remove("SUDO_UID")
        .output()
        .unwrap();
    assert!(!daemon.status.success());
    let said = String::from_utf8_lossy(&daemon.stderr).into_owned();
    assert!(said.starts_with(dubious), "{said}");
    assert!(!pair.alt.join(".alt/daemon.sock").exists());
    // named by its control directory, as git's servers want it named
    let at = pair.alt.canonicalize().unwrap();
    let control = at.join(".alt");
    let named = format!("[safe]\n\tdirectory = {}\n", control.display());
    std::fs::write(&global, named).unwrap();
    let many = serve("ALT_SERVER_ROOT", above);
    ok(asked(&format!("http://{}/alt/", many.addr)));
    drop(many);
    // named safe, it is served again
    std::fs::write(&global, format!("[safe]\n\tdirectory = {}\n", at.display())).unwrap();
    let many = serve("ALT_SERVER_ROOT", above);
    ok(asked(&format!("http://{}/alt/", many.addr)));
    let alone = serve("ALT_SERVER_REPO", &pair.alt);
    ok(asked(&format!("http://{}/", alone.addr)));
}

/// What the server at `addr` answers a request for the refs of `name`.
fn answered(addr: &impl std::fmt::Display, name: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr.to_string()).unwrap();
    let request = format!("GET /{name}/info/refs?service=git-upload-pack HTTP/1.0\r\n\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

#[test]
fn a_server_of_many_serves_what_lies_right_under_its_root_and_tells_no_path() {
    let pair = Pair::new();
    pair.write("f", "f\n");
    pair.commit_all("one");
    // a root inside a repository, with a repository and a plain
    // directory in it
    let root = pair.alt.join("served");
    std::fs::create_dir_all(root.join("plain/deeper")).unwrap();
    std::fs::create_dir_all(root.join("held")).unwrap();
    ok(crate::like_git::alt(&root.join("held"), &["init", "."]));
    let env = [("ALT_SERVER_ROOT", root.to_str().unwrap())];
    let mut many = crate::altd_server::spawn_server_with_env(&env);
    let found = answered(&many.addr, "held");
    assert!(
        found.starts_with("HTTP/1.0 200") || found.starts_with("HTTP/1.1 200"),
        "{found}"
    );
    // no repository above the one asked for is served in its place
    let above = pair.alt.parent().unwrap().to_str().unwrap().to_owned();
    for name in ["plain", ".", "plain/deeper", "none", ".alt", "%2e"] {
        let refused = answered(&many.addr, name);
        let head = refused.lines().next().unwrap_or_default().to_owned();
        assert!(
            head.contains(" 404") || head.contains(" 400"),
            "{name}: {refused}"
        );
        assert!(!refused.contains(&above), "{name}: {refused}");
        assert!(
            !refused.contains("service=git-upload-pack\n"),
            "{name}: {refused}"
        );
    }
    // a directory of the root with no repository of its own is refused
    // before any repository is looked for
    let logged = many.drain_stderr();
    assert!(
        logged.contains("repo 'plain' not found under server root"),
        "{logged}"
    );
    // a server of one repository named by a directory inside another
    // does not start on the one above it: the directory has no store of
    // its own to open
    let mut cmd = crate::apart_command(env!("CARGO_BIN_EXE_altd-server"));
    cmd.args(["--bind", "127.0.0.1:0"])
        .env("ALT_SERVER_REPO", root.join("plain/deeper"))
        .stdout(alt_os::process::Stdio::null())
        .stderr(alt_os::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut said = String::new();
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    while std::io::BufRead::read_line(&mut stderr, &mut said).unwrap() != 0 {
        if said.contains("listening on ") {
            let _ = child.kill();
            panic!("the server started: {said}");
        }
    }
    assert!(!child.wait().unwrap().success(), "{said}");
    assert!(said.contains("opening repo: "), "{said}");
}
