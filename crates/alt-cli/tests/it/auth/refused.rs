//! A login that is refused before anything is asked of a server.

#[test]
fn auth_is_repository_independent_and_refuses_to_overwrite_credentials() {
    let root = alt_os::temp::tempdir().unwrap();
    let file = root.path().join("saved.json");
    let sentinel = b"existing private content";
    std::fs::write(&file, sentinel).unwrap();
    let output = crate::alt_command()
        .current_dir(root.path())
        .args([
            "auth",
            "login",
            "--server",
            "https://alt.example.test",
            "--credential-file",
        ])
        .arg(&file)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error: alt_json::Value = alt_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["kind"], "authorization_refused");
    assert!(
        !String::from_utf8(output.stderr)
            .unwrap()
            .contains("existing private content")
    );
    assert_eq!(std::fs::read(&file).unwrap(), sentinel);
    assert!(!root.path().join(".alt").exists());
}
