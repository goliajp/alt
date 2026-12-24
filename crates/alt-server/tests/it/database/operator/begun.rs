//! An instance is begun once: a volume that is not there is no new one.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const MISSING: &str = "is missing where its volume is to be";

/// a database with nothing in it, and the key an instance is begun with
fn new() -> OperatorDb {
    let db = OperatorDb::new();
    let key = db.path("receipt.key");
    db.ok(&["secret", "receipt-key", "--output", &key]);
    db
}
fn private(directory: &Path) {
    std::fs::create_dir(directory).unwrap();
    std::fs::set_permissions(directory, PermissionsExt::from_mode(0o700)).unwrap();
}
fn refused(result: Output, why: &str) {
    let said = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "it was begun again");
    assert!(said.contains(why), "{said}");
}
fn entries(directory: &Path) -> usize {
    std::fs::read_dir(directory).unwrap().count()
}
/// Runs `initialize` until it waits for the database, with all it writes before that
/// written, and ends it there.
fn cut_short(db: &OperatorDb, initialize: &mut Command) {
    let mut holding = Client::connect(&db.dsn).unwrap();
    let lock = "SELECT pg_advisory_lock(715071909111)";
    holding.query_one(lock, &[]).unwrap();
    let initialize = initialize.stdout(Stdio::null()).stderr(Stdio::null());
    let mut running = ServerProcess(initialize.spawn().unwrap());
    let waiting = "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event='advisory')";
    let until = std::time::Instant::now() + Duration::from_secs(120);
    while !holding.query_one(waiting, &[]).unwrap().get::<_, bool>(0) {
        assert!(std::time::Instant::now() < until, "it does not wait");
        assert!(running.0.try_wait().unwrap().is_none(), "it ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    running.0.kill().unwrap();
    running.0.wait().unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL and the operator program"]
fn an_instance_is_not_begun_again_on_an_empty_volume() {
    let db = new();
    db.ok(&["initialize"]);
    let bytes = db.root.path().join("bytes");
    let away = db.root.path().join("away");
    std::fs::rename(&bytes, &away).unwrap();
    let missing = format!("instance.json {MISSING}");
    refused(db.run(&["initialize", "--resume"]), &missing);
    assert!(!bytes.exists());
    private(&bytes);
    refused(db.run(&["initialize", "--resume"]), &missing);
    refused(db.run(&["initialize"]), &missing);
    assert_eq!(entries(&bytes), 0);
    std::fs::remove_dir(&bytes).unwrap();
    std::fs::rename(&away, &bytes).unwrap();
    db.ok(&["initialize", "--resume"]);
}

/// The volume is there with all that is on it but its marker, and then it is not
/// known what is there: neither is told as the other.
#[test]
#[ignore = "requires isolated PostgreSQL and the operator program"]
fn a_marker_that_is_gone_is_told_apart_from_a_directory_that_does_not_read() {
    let db = new();
    db.ok(&["initialize"]);
    let bytes = db.root.path().join("bytes");
    private(&bytes.join("operator-instance"));
    let (marker, aside) = (bytes.join("instance.json"), db.root.path().join("aside"));
    std::fs::rename(&marker, &aside).unwrap();
    let resumed = || db.run(&["initialize", "--resume"]);
    refused(resumed(), &format!("instance.json {MISSING}"));
    assert_eq!(entries(&bytes), 1);
    std::fs::rename(&aside, &marker).unwrap();

    let unread = |code| {
        let system = std::io::Error::from_raw_os_error(code);
        format!("whether instance.json is there cannot be read: {system}")
    };
    // root reads a directory whatever its mode is
    if unsafe { alt_os::sys::geteuid() } != 0 {
        let mode = |mode| std::fs::set_permissions(&bytes, PermissionsExt::from_mode(mode));
        mode(0o000).unwrap();
        refused(resumed(), &unread(13));
        mode(0o700).unwrap();
    }
    let away = db.root.path().join("away");
    std::fs::rename(&bytes, &away).unwrap();
    std::os::unix::fs::symlink(&bytes, &bytes).unwrap();
    let looped = std::fs::metadata(&bytes).unwrap_err();
    refused(resumed(), &unread(looped.raw_os_error().unwrap()));
    std::fs::remove_file(&bytes).unwrap();
    std::fs::rename(&away, &bytes).unwrap();
    db.ok(&["initialize", "--resume"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and the operator program"]
fn an_initialization_that_was_cut_short_goes_on() {
    let db = new();
    cut_short(&db, db.command().arg("initialize"));
    assert_eq!(entries(&db.root.path().join("bytes")), 1);
    db.ok(&["initialize", "--resume"]);
}

/// The directory an instance of the Cloud is provisioned in, as each start of its
/// container comes by it, with nothing in it: what is on its disk is not there.
#[test]
#[ignore = "requires isolated PostgreSQL and the operator program"]
fn a_provisioned_instance_is_not_begun_again_in_an_empty_directory() {
    let db = OperatorDb::new();
    let root = db.root.path();
    let (state, away, assets) = (root.join("state"), root.join("away"), root.join("assets"));
    private(&state);
    private(&assets);
    std::fs::write(assets.join("index.html"), "<!doctype html>").unwrap();
    let spec = root.join("spec.json");
    let input = alt_json_serde::Serde(provision::input(&db));
    alt_server::operator::create_private(&spec, &alt_json::to_vec(&input).unwrap()).unwrap();
    let initialize = || {
        let mut command = db.command();
        command.args(["cloud-initialize", "--listen", "127.0.0.1:0"]);
        command.args(["--database-environment", "ALT_OPERATOR_DATABASE"]);
        command.arg("--spec").arg(&spec);
        command.arg("--directory").arg(&state);
        command.arg("--assets").arg(&assets);
        command
    };
    cut_short(&db, &mut initialize());
    for _ in 0..2 {
        let result = initialize().output().unwrap();
        let said = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{said}");
    }
    std::fs::rename(&state, &away).unwrap();
    private(&state);
    refused(
        initialize().output().unwrap(),
        &format!("provision.json {MISSING}"),
    );
    assert_eq!(entries(&state), 0);
    std::fs::remove_dir(&state).unwrap();
    std::fs::rename(&away, &state).unwrap();
    assert!(initialize().output().unwrap().status.success());
}
