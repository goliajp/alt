//! An address an account holds and does not show, in a commit that counts as
//! nobody's: over HTTP it is left out for everyone but that account and an
//! administrator, and nothing says whose it is.
use super::settings::{post, served};
use super::*;
use crate::database::git::{ok, text};

const PRIVATE: &str = "private@example.com";

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn an_address_an_account_does_not_show_is_left_out_of_a_commit_that_counts_as_nobodys() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    for reader in ["alice", "mallory", "root-of-here"] {
        (f.store)
            .set_grants(&f.credential, "repository", reader, true, false, &[])
            .unwrap();
    }
    let (alice, mallory, root) = (
        login(&server, "alice"),
        login(&server, "mallory"),
        login(&server, "root-of-here"),
    );
    // she stops her private address from counting: what is signed with it from now on is nobody's
    let off = json!({"email":PRIVATE,"attributes_commits":false});
    let switched = post(
        &server,
        "/web/account/emails/attributes-commits",
        &alice,
        off,
    );
    assert_eq!(switched.0, 200, "{}", switched.1);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    ok(work, &f.token, &["init", "-q", "--initial-branch=main"]);
    std::fs::write(work.join("file"), "file\n").unwrap();
    ok(work, &f.token, &["add", "file"]);
    let tree = text(ok(work, &f.token, &["write-tree"]));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // one commit signed a day before she had the address, and one a day after it stopped counting
    let signed = |parent: &str, at: u64| {
        let made = format!(
            "tree {tree}\n{parent}author Her Own Name <Private@Example.com> {at} +0000\ncommitter A Stranger <stranger@example.com> {at} +0000\n\nsigned at {at}\n"
        );
        std::fs::write(work.join("commit"), made).unwrap();
        text(ok(
            work,
            &f.token,
            &["hash-object", "-t", "commit", "-w", "commit"],
        ))
    };
    let before = signed("", now - 86_400);
    let after = signed(&format!("parent {before}\n"), now + 86_400);
    ok(
        work,
        &f.token,
        &["push", "-q", &url, &format!("{after}:refs/heads/main")],
    );

    let history = "/web/repositories/repository/commits".to_owned();
    let one = format!("/web/repositories/repository/commits/{after}");
    let text_of = |value: &Value| alt_json::to_string(value).unwrap();
    // Another account: the commit that counts as nobody's has the name the
    // object has and no address, with nothing of an account; the one that
    // counts as hers is the account's, as before.
    let page = get(&server, &history, &mallory.0).1;
    assert_eq!(page["items"][0]["oid"], after.as_str());
    let detail = get(&server, &one, &mallory.0).1;
    for author in [&page["items"][0]["author"], &detail["author"]] {
        let mut author = author.clone();
        author.as_object_mut().unwrap().remove("at");
        let left_out =
            json!({"name":"Her Own Name","email":null,"email_withheld":true,"account":null});
        assert_eq!(author, left_out);
    }
    let hers = &page["items"][1]["author"];
    assert_eq!(
        (&hers["name"], &hers["account"]["login_name"]),
        (&json!("alice"), &json!("alice"))
    );
    assert!(hers.get("email_withheld").is_none(), "{hers}");
    let told = text_of(&page) + &text_of(&detail);
    assert!(!told.to_lowercase().contains(PRIVATE), "{told}");
    // an address of nobody is as the object has it, and is not said to be left out
    let stranger = &detail["committer"];
    assert_eq!(stranger["email"], "stranger@example.com");
    assert!(stranger.get("email_withheld").is_none(), "{stranger}");

    // she and the administrator are shown the commit as the object has it
    for session in [&alice, &root] {
        let author = &get(&server, &one, &session.0).1["author"];
        assert_eq!(
            (&author["name"], &author["email"], &author["account"]),
            (
                &json!("Her Own Name"),
                &json!("Private@Example.com"),
                &Value::Null
            )
        );
        assert!(author.get("email_withheld").is_none(), "{author}");
    }
    // once she removes the address it is no address of hers, and is left out for nobody
    let primary = json!({"email":"shown@example.com"});
    let moved = post(&server, "/web/account/emails/primary", &alice, primary);
    assert_eq!(moved.0, 200, "{}", moved.1);
    let gone = json!({"email":PRIVATE,"release":false});
    assert_eq!(
        post(&server, "/web/account/emails/remove", &alice, gone).0,
        200
    );
    let author = &get(&server, &one, &mallory.0).1["author"];
    assert_eq!(author["email"], "Private@Example.com");
    assert!(author.get("email_withheld").is_none(), "{author}");
}
