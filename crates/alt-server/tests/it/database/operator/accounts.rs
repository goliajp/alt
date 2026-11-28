//! The account commands of the operator, as the program is run: a password and
//! an address come on standard input alone, an address that is not public is
//! told only where it is asked for, and an instance of schema 24 is upgraded
//! with its accounts.
use super::maintenance::{encryption_key, prepare};
use super::*;
use alt_browser_auth::PublicOrigin;

mod logged;
mod upgraded;

const PASSWORD: &str = "a password the operator pipes in";
const ORIGIN: &str = "https://alt.example.test";

/// the layout a schema 24 database was created with
const BASELINE_24: &str =
    include_str!("../../../../../alt-server-store/tests/it/fixtures/schema24/schema.sql");

/// Makes the database the schema 24 one it stands in for; harmless on one that
/// is. Its accounts become the rows that version had of them.
pub(super) fn as_schema_24(db: &OperatorDb) {
    let mut client = Client::connect(&db.dsn).unwrap();
    let there = "SELECT to_regclass('alt_accounts') IS NOT NULL";
    if !client.query_one(there, &[]).unwrap().get::<_, bool>(0) {
        return;
    }
    let from = BASELINE_24.find("CREATE TABLE alt_web_accounts (").unwrap();
    let to = BASELINE_24
        .find("CREATE TABLE alt_login_budgets (")
        .unwrap();
    let earlier = format!(
        "DELETE FROM alt_schema WHERE version=25;
         CREATE TEMP TABLE accounts_24 AS SELECT a.actor_id,n.name,p.display_name,COALESCE(w.hash,'-'),a.administrator,a.state='disabled',a.generation FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=a.id LEFT JOIN alt_account_passwords w ON w.account=a.id;
         CREATE TEMP TABLE sessions_24 AS SELECT s.token_digest,a.actor_id,s.account_generation,s.expires_at,s.created_at FROM alt_web_sessions s JOIN alt_accounts a ON a.id=s.account;
         DROP TABLE alt_web_sessions,alt_account_merge_items,alt_account_merge_events,alt_email_attribution_events,alt_account_events,alt_account_passwords,alt_account_emails,alt_reserved_names,alt_names,alt_account_profiles,alt_accounts;
         DROP FUNCTION alt_append_only(),alt_account_emails_primary();
         {}
         INSERT INTO alt_web_accounts SELECT * FROM accounts_24;
         INSERT INTO alt_web_sessions SELECT * FROM sessions_24;
         DROP TABLE accounts_24,sessions_24",
        &BASELINE_24[from..to]
    );
    client.batch_execute(&earlier).unwrap();
}

impl OperatorDb {
    /// the outcome of the command with `input` as its standard input
    pub(super) fn run_given(&self, args: &[&str], input: &str) -> Output {
        use std::io::Write;
        let mut command = self.command();
        command.args(args).stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }
    /// what the command says where it succeeds, given `input` as its standard input
    pub(super) fn ok_given(&self, args: &[&str], input: &str) -> alt_json::Value {
        let result = self.run_given(args, input);
        let said = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{args:?}: {said}");
        alt_json::from_slice(&result.stdout).unwrap()
    }
}

/// what a command that failed said
fn failure(done: &Output) -> String {
    assert!(
        !done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stdout)
    );
    String::from_utf8_lossy(&done.stderr).into_owned()
}
/// everything the instance wrote down about what was done to it and to its accounts
fn written(db: &OperatorDb) -> String {
    let mut client = Client::connect(&db.dsn).unwrap();
    let rows = client.query(
        "SELECT a::text FROM alt_instance_audit a UNION ALL SELECT e::text FROM alt_account_events e UNION ALL SELECT e::text FROM alt_email_attribution_events e",
        &[],
    );
    let lines: Vec<String> = rows.unwrap().iter().map(|row| row.get(0)).collect();
    lines.join("\n")
}
/// the session a sign-in opens, where it opens one
fn signed_in(
    store: &mut Store,
    login: &str,
    password: &str,
) -> Option<alt_server_store::BrowserLogin> {
    let origin = PublicOrigin::parse(ORIGIN).unwrap();
    let address = "127.0.0.1".parse().unwrap();
    (store.browser_login(&origin, login, password, address, 60_000)).unwrap()
}
/// an instance with the account `owner`, the browser enabled, and its administrator token
fn instance() -> (OperatorDb, Store, String) {
    let db = OperatorDb::new();
    let (mut store, admin, _) = prepare(&db);
    let token = alt_server::operator::read_token(std::path::Path::new(&admin)).unwrap();
    let credential = store.authenticate(&token).unwrap();
    let origin = PublicOrigin::parse(ORIGIN).unwrap();
    store.enable_browser(&credential, &origin).unwrap();
    (db, store, admin)
}

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn an_account_is_made_with_a_password_that_comes_on_standard_input_alone() {
    let (db, mut store, admin) = instance();
    let create = [
        "account-create",
        "--login",
        "alice",
        "--display-name",
        "Alice",
        "--administrator",
    ];
    // no argument takes a password, and none is read from the environment
    for given in [
        &["--password", PASSWORD][..],
        &["--password-file", "/dev/null"],
        &[PASSWORD],
    ] {
        failure(&db.run(&[&create[..], given].concat()));
    }
    let mut told = db.command();
    told.args(create).stdin(Stdio::null());
    for name in [
        "PASSWORD",
        "ALT_PASSWORD",
        "ALT_ACCOUNT_PASSWORD",
        "ALT_SERVER_PASSWORD",
    ] {
        told.env(name, PASSWORD);
    }
    let said = failure(&told.output().unwrap());
    assert!(said.contains("standard input must be one line"), "{said}");
    for input in ["", "\n", "two\nlines of a password\n", "short\n"] {
        failure(&db.run_given(&create, input));
    }
    let said = failure(&db.run_given(&create, "short\n"));
    assert!(
        said.contains("operator action was refused: password policy"),
        "{said}"
    );
    assert_eq!(
        db.ok(&["account-list"])["accounts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let made = db.run_given(&create, &format!("{PASSWORD}\n"));
    let said = String::from_utf8_lossy(&made.stderr).into_owned();
    assert!(made.status.success(), "{said}");
    let told = String::from_utf8(made.stdout).unwrap();
    assert!(!told.contains(PASSWORD) && !said.contains(PASSWORD));
    let account: alt_json::Value = alt_json::from_slice(told.as_bytes()).unwrap();
    let id = account["account"]["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("acct_") && account["account"]["actor_id"] == id.as_str());
    assert_eq!(account["account"]["administrator"], true);
    assert_eq!(account["account"]["password_login"], true);
    // the password signs in, and is in nothing the instance wrote down or tells
    assert_eq!(
        signed_in(&mut store, "alice", PASSWORD).unwrap().user.id,
        id
    );
    let audit = db.ok(&["--credential", &admin, "audit"]);
    let shown = db.ok(&["account-show", "alice", "--private-emails"]);
    for told in [written(&db), audit.to_string(), shown.to_string()] {
        assert!(!told.contains(PASSWORD), "{told}");
    }
    // a name is given once, and a reserved one only where the operator says so
    let said = failure(&db.run_given(&create, &format!("{PASSWORD}\n")));
    assert!(
        said.contains("operator action was refused: login name is taken"),
        "{said}"
    );
    let reserved = [
        "account-create",
        "--login",
        "admin",
        "--display-name",
        "Admin",
        "--no-password",
    ];
    let said = failure(&db.run(&reserved));
    assert!(
        said.contains("operator action was refused: login name is reserved"),
        "{said}"
    );
    let service = db.ok(&[&reserved[..], &["--reserved-name", "--kind", "service"]].concat());
    assert_eq!(service["account"]["kind"], "service");
    assert_eq!(service["account"]["password_login"], false);

    // another password, by an administrator and by the operator, the same way
    let changed = "another password the operator pipes in";
    let reset = ["--credential", &admin, "account-password-reset", "alice"];
    failure(&db.run(&[&reset[..], &["--password-file", "/dev/null"]].concat()));
    db.ok_given(&reset, &format!("{changed}\n"));
    assert!(signed_in(&mut store, "alice", PASSWORD).is_none());
    assert!(signed_in(&mut store, "alice", changed).is_some());
    let recover = [
        "recover-local-administrator",
        "alice",
        "--reason",
        "an operator test",
    ];
    db.ok_given(&recover, &format!("{PASSWORD}\n"));
    assert!(signed_in(&mut store, "alice", PASSWORD).is_some());
    assert!(!written(&db).contains(PASSWORD) && !written(&db).contains(changed));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn an_address_comes_on_standard_input_and_one_that_is_not_public_is_told_only_when_asked_for() {
    let (db, mut store, admin) = instance();
    let create = [
        "account-create",
        "--login",
        "alice",
        "--display-name",
        "Alice",
    ];
    db.ok_given(&create, &format!("{PASSWORD}\n"));
    db.ok_given(
        &[&create[..2], &["eve", "--display-name", "Eve"]].concat(),
        &format!("{PASSWORD}\n"),
    );
    // no argument takes an address
    failure(&db.run(&["account-email-add", "alice", "private@example.com"]));
    let mut outputs = Vec::new();
    let mut given = |args: &[&str], input: &str| {
        let told = db.ok_given(args, input);
        outputs.push(told.to_string());
        told
    };
    let added = given(
        &["account-email-add", "alice", "--verified"],
        "Private@Example.com\n",
    );
    assert_eq!(added["account"]["public_email"], alt_json::Value::Null);
    given(&["account-email-add", "alice"], "public@example.com\n");
    given(&["account-email-verify", "alice"], "public@example.com\n");
    let public = given(&["account-email-public", "alice"], "public@example.com\n");
    assert_eq!(public["account"]["public_email"], "public@example.com");
    given(&["account-email-primary", "alice"], "public@example.com\n");
    given(&["account-email-primary", "alice"], "private@example.com\n");
    given(&["account-email-add", "alice"], "unverified@example.com\n");
    outputs.push(db.ok(&["account-show", "alice"]).to_string());
    outputs.push(db.ok(&["account-list"]).to_string());
    outputs.push(db.ok(&["--credential", &admin, "audit"]).to_string());
    outputs.push(db.ok(&["--credential", &admin, "status"]).to_string());
    for told in &outputs {
        assert!(
            !told.contains("private@") && !told.contains("unverified@"),
            "{told}"
        );
    }
    assert!(!written(&db).contains("example.com"));
    // only where they are asked for by name are they told
    let shown = db.ok(&["account-show", "alice", "--private-emails"]);
    let emails: Vec<_> = (shown["emails"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["email"].as_str().unwrap(),
                !e["verified_at_unix_ms"].is_null(),
                e["primary"] == true,
                e["public"] == true,
            )
        })
        .collect();
    assert_eq!(
        emails,
        [
            ("private@example.com", true, true, false),
            ("public@example.com", true, false, true),
            ("unverified@example.com", false, false, false),
        ]
    );
    // every verified address signs in, the one nobody verified does not
    for typed in ["alice", "Private@example.com", "PUBLIC@EXAMPLE.COM"] {
        assert!(signed_in(&mut store, typed, PASSWORD).is_some(), "{typed}");
    }
    assert!(signed_in(&mut store, "unverified@example.com", PASSWORD).is_none());
    // a verified address is of one account, and what is refused says why
    let taken = "PRIVATE@example.com\n";
    let said = failure(&db.run_given(&["account-email-add", "eve", "--verified"], taken));
    assert!(
        said.contains("operator action was refused: address is verified by another account"),
        "{said}"
    );
    assert!(!said.contains("example.com"), "{said}");
    // one nobody verified keeps nobody else from adding it
    let added = db.ok_given(&["account-email-add", "eve"], "Unverified@Example.com\n");
    assert!(!added.to_string().contains("example.com"), "{added}");
    let said = failure(&db.run_given(
        &["account-email-primary", "alice"],
        "unverified@example.com\n",
    ));
    assert!(
        said.contains("operator action was refused: no verified address of this account"),
        "{said}"
    );
    let hidden = db.ok(&["account-email-public", "alice", "--none"]);
    assert_eq!(hidden["account"]["public_email"], alt_json::Value::Null);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn the_kind_and_the_state_of_an_account_are_changed_and_grants_go_to_the_account_named() {
    let (db, mut store, admin) = instance();
    let create = [
        "account-create",
        "--login",
        "alice",
        "--display-name",
        "Alice",
    ];
    let alice = db.ok_given(&create, &format!("{PASSWORD}\n"));
    let id = alice["account"]["id"].as_str().unwrap();
    let grants = db.path("grants.json");
    std::fs::write(
        &grants,
        r#"{"read":true,"publish_records":false,"grants":[]}"#,
    )
    .unwrap();
    db.ok(&[
        "--credential",
        &admin,
        "grants",
        "repository",
        "alice",
        "--file",
        &grants,
    ]);
    let session = signed_in(&mut store, "alice", PASSWORD).unwrap();
    let credential = store.authenticate(&session.token).unwrap();
    assert!(store.repository_info(&credential, "repository").is_ok());
    let granted: String = (Client::connect(&db.dsn).unwrap())
        .query_one(
            "SELECT actor_id FROM alt_grants WHERE actor_id LIKE 'acct_%'",
            &[],
        )
        .unwrap()
        .get(0);
    assert_eq!(granted, id);

    assert_eq!(
        db.ok(&["account-state", "alice", "read_only"])["account"]["state"],
        "read_only"
    );
    assert!(store.authenticate(&session.token).is_err());
    assert_eq!(
        db.ok(&["account-state", id, "disabled"])["account"]["state"],
        "disabled"
    );
    assert!(signed_in(&mut store, "alice", PASSWORD).is_none());
    assert_eq!(
        db.ok(&["account-state", "alice", "active"])["account"]["state"],
        "active"
    );
    let said = failure(&db.run(&["account-state", "alice", "asleep"]));
    assert!(
        said.contains("operator action was refused: account state"),
        "{said}"
    );
    // the last administrator that can act stays one
    let said = failure(&db.run(&["account-state", "owner", "disabled"]));
    assert!(
        said.contains("the last active administrator account stays one"),
        "{said}"
    );

    let helper = [
        "account-create",
        "--login",
        "helper",
        "--display-name",
        "Helper",
        "--kind",
        "agent",
        "--no-password",
    ];
    let said = failure(&db.run(&helper));
    assert!(said.contains("name its parent"), "{said}");
    let made = db.ok(&[&helper[..], &["--parent", "alice"]].concat());
    assert_eq!(made["account"]["parent"], id);
    let said = failure(&db.run(&["account-kind", "alice", "service"]));
    assert!(
        said.contains("agent accounts stand under this account"),
        "{said}"
    );
    assert_eq!(
        db.ok(&["account-kind", "helper", "service"])["account"]["kind"],
        "service"
    );
    assert_eq!(
        db.ok(&["account-kind", "alice", "service"])["account"]["kind"],
        "service"
    );
    assert_eq!(
        db.ok(&["account-kind", "alice", "human"])["account"]["kind"],
        "human"
    );
    let said = failure(&db.run(&["account-kind", "alice", "managed"]));
    assert!(said.contains("managed from when it is made"), "{said}");
    let said = failure(&db.run(&["account-show", "nobody"]));
    assert!(
        said.contains("operator action was refused: unknown account"),
        "{said}"
    );
}
