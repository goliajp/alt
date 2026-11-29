//! Who a commit is by, as every caller is shown it over HTTP: an address that
//! counts as an account is shown as the account shows itself, and what the
//! object says is told to that account and to an administrator alone.
use super::settings::served;
use super::*;
use crate::database::git::{ok, text};
use std::path::Path;

const PRIVATE: &str = "private@example.com";

/// a commit of `file` by `author`, committed by `committer`: each a name and an address
fn commit(work: &Path, token: &str, file: &str, author: (&str, &str), by: (&str, &str)) -> String {
    std::fs::write(work.join(file), format!("{file}\n")).unwrap();
    ok(work, token, &["add", "."]);
    let (name, email) = (
        format!("user.name={}", by.0),
        format!("user.email={}", by.1),
    );
    let author = format!("--author={} <{}>", author.0, author.1);
    ok(
        work,
        token,
        &["-c", &name, "-c", &email, "commit", "-qm", file, &author],
    );
    text(ok(work, token, &["rev-parse", "HEAD"]))
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_commit_by_an_address_of_an_account_is_shown_as_the_account_and_the_address_to_few() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    for reader in ["alice", "mallory", "root-of-here"] {
        (f.store)
            .set_grants(&f.credential, "repository", reader, true, false, &[])
            .unwrap();
    }
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    ok(work, &f.token, &["init", "-q", "--initial-branch=main"]);
    let hers = ("Her Own Name", "Private@Example.com");
    let stranger = ("A Stranger", "stranger@example.com");
    let first = commit(work, &f.token, "first", hers, hers);
    let second = commit(work, &f.token, "second", stranger, hers);
    ok(work, &f.token, &["push", "-q", &url, "main"]);

    let (alice, mallory, root) = (
        login(&server, "alice"),
        login(&server, "mallory"),
        login(&server, "root-of-here"),
    );
    let id = alice.1["user"]["id"].clone();
    let history = "/web/repositories/repository/commits".to_owned();
    let one = |oid: &str| format!("/web/repositories/repository/commits/{oid}");
    let shown = [history.clone(), one(&first), one(&second)];
    let text_of = |value: &Value| alt_json::to_string(value).unwrap();

    // nobody who is not signed in is shown any of it
    for path in &shown {
        let anonymous = send(&server, "GET", path, None, None, None, None);
        assert_eq!(anonymous.status(), 401, "{path}");
        assert!(!anonymous.into_string().unwrap().contains("example.com"));
    }
    // Another account: her commits are by the account, with the name and the
    // address it shows; neither the address nor the name the object has is there.
    let mut told = String::new();
    for path in &shown {
        let (status, page) = get(&server, path, &mallory.0);
        assert_eq!(status, 200, "{page}");
        told += &text_of(&page);
    }
    assert!(!told.to_lowercase().contains(PRIVATE), "{told}");
    assert!(!told.contains("Her Own Name"), "{told}");
    let page = get(&server, &history, &mallory.0).1;
    assert_eq!(page["items"][0]["oid"], second.as_str());
    let by_her = json!({"name":"alice","email":"shown@example.com","account":{"id":id,"login_name":"alice","disabled":false}});
    for (signer, at) in [
        (&page["items"][1]["author"], &first),
        (&page["items"][1]["committer"], &first),
        (&page["items"][0]["committer"], &second),
        (&get(&server, &one(&first), &mallory.0).1["author"], &first),
        (
            &get(&server, &one(&second), &mallory.0).1["committer"],
            &second,
        ),
    ] {
        let mut signer = signer.clone();
        assert!(
            signer["at"].as_str().is_some_and(|at| at.len() == 10),
            "{at}"
        );
        signer.as_object_mut().unwrap().remove("at");
        assert_eq!(signer, by_her, "{at}");
    }
    // an address of nobody is shown as the object has it
    let author = &page["items"][0]["author"];
    assert_eq!(
        (&author["name"], &author["email"], &author["account"]),
        (
            &json!("A Stranger"),
            &json!("stranger@example.com"),
            &Value::Null
        )
    );
    assert!(author.get("written").is_none());

    // she and the administrator are told what the object says, beside what the account shows
    for session in [&alice, &root] {
        for path in [&history, &one(&first)] {
            let page = get(&server, path, &session.0).1;
            let signer = match page.get("items") {
                Some(items) => &items[1]["author"],
                None => &page["author"],
            };
            assert_eq!(signer["name"], "alice");
            assert_eq!(
                signer["written"],
                json!({"name":"Her Own Name","email":"Private@Example.com"})
            );
        }
    }

    // the object itself is not handed out by the pages: a clone has it
    let object = format!("/web/repositories/repository/objects/{first}/download?commit={first}");
    for session in [&mallory, &alice, &root] {
        let sent = send(&server, "GET", &object, Some(&session.0), None, None, None);
        assert_eq!(sent.status(), 409);
        assert!(!sent.into_string().unwrap().to_lowercase().contains(PRIVATE));
    }
    let clone = temp.path().join("clone");
    std::fs::create_dir(&clone).unwrap();
    ok(&clone, &f.token, &["clone", "-q", &url, "."]);
    let log = text(ok(&clone, &f.token, &["log", "--format=%ae", "-1", &first]));
    assert_eq!(log, "Private@Example.com");
}
