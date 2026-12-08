//! Where the record of saved credentials cannot be read or written, a login
//! and a logout are done all the same and say so in one line: the record is
//! only how a hint is found.

use alt_json::{Value, json};
use alt_os::process::Stdio;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;
use std::time::Duration;

fn reply(server: &tiny_http::Server, path: &str, value: Value) {
    let request = server.recv_timeout(Duration::from_secs(30));
    let request = request
        .unwrap()
        .unwrap_or_else(|| panic!("no request for {path}"));
    assert_eq!(request.url(), path);
    let json = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
    let response = tiny_http::Response::from_string(value.to_string()).with_header(json);
    request.respond(response).unwrap();
}

/// what the one line on the standard error of `done` says, where it is a note
fn note(done: &Output) -> String {
    let said = String::from_utf8_lossy(&done.stderr);
    let notes: Vec<&str> = (said.lines())
        .filter(|line| line.starts_with("note: the record of saved credentials at "))
        .collect();
    assert_eq!(notes.len(), 1, "{said}");
    notes[0].to_owned()
}

#[test]
fn a_login_and_a_logout_are_done_where_the_record_of_saved_credentials_is_not_written() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.server_addr());
    let root = alt_os::temp::tempdir().unwrap();
    let file = root.path().join("credential.json");
    // where the record would be kept there is a file: nothing is made under it
    let no_directory = root.path().join("unwritable");
    std::fs::create_dir(&no_directory).unwrap();
    std::fs::write(no_directory.join("alt"), "").unwrap();
    let alt = |config: &std::path::Path, args: &[&str]| {
        let mut alt = crate::alt_command();
        alt.current_dir(root.path()).args(args).arg(&file);
        alt.env("XDG_CONFIG_HOME", config);
        alt.stdout(Stdio::piped()).stderr(Stdio::piped());
        alt.spawn().unwrap()
    };
    let login = [
        "auth",
        "login",
        "--allow-loopback-http",
        "--json",
        "--server",
        &origin,
        "--credential-file",
    ];
    let signing = alt(&no_directory, &login);
    let device = json!({"device_code":"c".repeat(64),"user_code":"ABCD-2345","verification_uri":format!("{origin}/#device"),"verification_uri_complete":format!("{origin}/#device?user_code=ABCD-2345"),"expires_in":300,"interval":5});
    reply(&server, "/oauth/device/code", device);
    let token = super::credential().access_token;
    let issued =
        json!({"access_token":token,"token_type":"Bearer","scope":"account","expires_in":3600});
    reply(&server, "/oauth/token", issued);
    let capability = json!({"capabilities":{
        "protocol_min":1,"protocol_max":1,"installation_id":"instance",
        "runtime_generation":"1","deployment_mode":"self_hosted",
        "object_formats":["sha1"],"features":[],
        "limits":{"request_bytes":1024,"ref_updates":1,"record_roots":1,
            "manifest_entries":1,"graph_objects":1,"graph_edges":1,"structured_bytes":1024,
            "tree_paths":1,"path_bytes":1024,"walk_steps":1,
            "chunk_bytes":"1024","object_bytes":"1024","total_bytes":"1024"}},
        "receipt_public_key":"a".repeat(64)});
    reply(&server, "/v1/capabilities", capability);
    let principal = alt_json::to_value(super::credential().principal).unwrap();
    reply(&server, "/v1/principal", principal);
    let done = signing.wait_with_output().unwrap();
    // the login is done: its result, its credential, no journal left
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    let result: Value = alt_json::from_slice(&done.stdout).unwrap();
    assert_eq!(result["pending_state_removed"], true, "{result}");
    let saved = alt_cli::auth::read_credential(&file).unwrap();
    assert_eq!((&saved.access_token, &saved.origin), (&token, &origin));
    assert!(!root.path().join("credential.json.login").exists());
    let said = note(&done);
    assert!(said.contains("and the login itself is done"), "{said}");
    assert!(!said.contains(&saved.access_token), "{said}");

    // a record that is no record: it is left as it is, and the logout is done
    let config = root.path().join("config");
    let record = config.join("alt/credentials.json");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, "not a record\n").unwrap();
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
    let leaving = alt(&config, &["auth", "logout", "--json", "--credential-file"]);
    reply(&server, "/oauth/revoke", json!({}));
    let done = leaving.wait_with_output().unwrap();
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    let result: Value = alt_json::from_slice(&done.stdout).unwrap();
    assert_eq!(result["revoked"], true, "{result}");
    assert!(!file.exists());
    let said = note(&done);
    assert!(said.contains("and the logout itself is done"), "{said}");
    assert!(said.contains(record.to_str().unwrap()), "{said}");
    assert_eq!(std::fs::read(&record).unwrap(), b"not a record\n");
}
