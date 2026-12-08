//! Two server processes and one database.
use super::*;

fn copied(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copied(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
    let mode = std::fs::metadata(from).unwrap().permissions();
    std::fs::set_permissions(to, mode).unwrap();
}

/// A server on another machine has a data directory of its own, which the lock
/// of the first one's directory says nothing of, and the same database. It is
/// turned away by the lock of the database, and the first serves on. One that
/// is started on the directory of the first is turned away by that directory.
#[test]
#[ignore = "requires isolated PostgreSQL and real server subprocesses; exercised by closing gate"]
fn a_second_server_of_a_database_is_turned_away_whatever_directory_it_has() {
    let db = OperatorDb::new();
    db.ok(&["secret", "receipt-key", "--output", &db.path("receipt.key")]);
    assert_eq!(db.ok(&["initialize"])["initialized"], true);
    let first = ServerProcess(
        db.command()
            .arg("serve")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut first = first;
    let mut line = String::new();
    let mut said = BufReader::new(first.0.stdout.take().unwrap());
    said.read_line(&mut line).unwrap();
    let started: alt_json::Value = alt_json::from_str(&line).unwrap();
    let url = format!("http://{}/healthz", started["address"].as_str().unwrap());
    let healthy = || {
        let asked = ureq::get(&url).timeout(Duration::from_secs(15));
        asked.call().unwrap().status()
    };
    assert_eq!(healthy(), 200);

    // the same configuration with a copy of the data in another place
    let other = db.root.path().join("bytes-of-another-machine");
    copied(&db.root.path().join("bytes"), &other);
    let mut config: alt_json::Value =
        alt_json::from_slice(&std::fs::read(&db.config).unwrap()).unwrap();
    config["bytes_directory"] = other.to_str().unwrap().into();
    let elsewhere = db.root.path().join("server-elsewhere.json");
    std::fs::write(&elsewhere, alt_json::to_vec(&config).unwrap()).unwrap();
    let mut second = Command::new(env!("CARGO_BIN_EXE_alt-server"));
    alt_testutil::apart(&mut second);
    second.arg("--config").arg(&elsewhere).arg("serve");
    second.env("ALT_OPERATOR_DATABASE", &db.dsn);
    second.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut second = ServerProcess(second.spawn().unwrap());
    // one that serves would not end: it is given as long as the lock is waited for, and more
    let until = std::time::Instant::now() + Duration::from_secs(60);
    let ended = loop {
        if let Some(status) = second.0.try_wait().unwrap() {
            break status;
        }
        assert!(std::time::Instant::now() < until, "the second serves");
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut why = String::new();
    let mut told = second.0.stderr.take().unwrap();
    std::io::Read::read_to_string(&mut told, &mut why).unwrap();
    assert!(!ended.success(), "{why}");
    assert!(why.contains("another server serves this database"), "{why}");
    assert_eq!(healthy(), 200);

    let same = db.run(&["serve"]);
    let why = String::from_utf8_lossy(&same.stderr);
    assert!(!same.status.success(), "{why}");
    assert!(why.contains("another server serves these bytes"), "{why}");
    assert_eq!(healthy(), 200);
}

/// A repository made before its name was kept for a page of the instance has
/// no pages under this version: the server says which as it starts and serves
/// all the same, and the operator is told of them without a server.
#[test]
#[ignore = "requires isolated PostgreSQL and real server subprocesses; exercised by closing gate"]
fn a_server_serves_over_a_repository_named_as_one_of_its_own_paths_and_says_so() {
    let db = OperatorDb::new();
    db.ok(&["secret", "receipt-key", "--output", &db.path("receipt.key")]);
    assert_eq!(db.ok(&["initialize"])["initialized"], true);
    let none = db.ok(&["reserved-repositories"]);
    assert_eq!(none["repositories"], alt_json::json!([]));
    assert!(none["next"].as_str().unwrap().starts_with("nothing to do"));
    let made = "INSERT INTO alt_repositories(id,recovery_epoch,object_format,quota_bytes) VALUES($1,1,'sha1',1000)";
    let mut client = Client::connect(&db.dsn).unwrap();
    for name in ["notifications", "ledger", "help"] {
        client.execute(made, &[&name]).unwrap();
    }
    let told = db.ok(&["reserved-repositories"]);
    assert_eq!(
        told["repositories"],
        alt_json::json!(["help", "notifications"])
    );
    assert!(
        told["consequence"]
            .as_str()
            .unwrap()
            .contains("/git/<name>")
    );
    assert!(told["next"].as_str().unwrap().contains("another name"));

    let mut serving = db.command();
    serving.arg("serve");
    serving.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut server = ServerProcess(serving.spawn().unwrap());
    let mut line = String::new();
    let mut said = BufReader::new(server.0.stdout.take().unwrap());
    said.read_line(&mut line).unwrap();
    let started: alt_json::Value = alt_json::from_str(&line).unwrap();
    assert_eq!(started["event"], "listening", "{line}");
    let at = |path: &str| {
        let url = format!("http://{}{path}", started["address"].as_str().unwrap());
        match ureq::get(&url).timeout(Duration::from_secs(15)).call() {
            Ok(answer) | Err(ureq::Error::Status(_, answer)) => answer.status(),
            Err(error) => panic!("{error}"),
        }
    };
    assert_eq!(at("/healthz"), 200);
    // Git answers for the repository as for one of any other name
    let refs = "info/refs?service=git-upload-pack";
    assert_eq!(
        at(&format!("/git/help/{refs}")),
        at(&format!("/git/ledger/{refs}"))
    );
    // the warning is one line of the log, with the names and nothing of the others
    let mut warned = String::new();
    let mut log = BufReader::new(server.0.stderr.take().unwrap());
    log.read_line(&mut warned).unwrap();
    let warned: alt_json::Value = alt_json::from_str(&warned).unwrap();
    assert_eq!(warned["level"], "WARN", "{warned}");
    let fields = &warned["fields"];
    assert_eq!(fields["event"], "repositories.without_pages");
    assert_eq!(fields["repositories"], "help, notifications");
    assert!(fields["consequence"].as_str().unwrap().contains("/git/"));
}
