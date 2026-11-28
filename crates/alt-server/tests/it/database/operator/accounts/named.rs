//! What the operator is told where the text of a command names two identities,
//! or none.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn a_command_goes_to_the_one_identity_its_text_names_or_says_which_two_it_could_be() {
    let (db, store, admin) = instance();
    drop(store);
    let made = |login: &str| {
        let create = ["account-create", "--login", login, "--display-name", login];
        let made = db.ok_given(&create, &format!("{PASSWORD}\n"));
        made["account"]["id"].as_str().unwrap().to_owned()
    };
    let (alice, bob) = (made("alice"), made("bob"));
    // what no command brings about: bob is called alice on the protocol
    let mut client = Client::connect(&db.dsn).unwrap();
    client
        .execute(
            "UPDATE alt_accounts SET actor_id='alice' WHERE id=$1",
            &[&bob],
        )
        .unwrap();
    let grants = db.path("grants.json");
    let read = r#"{"read":true,"publish_records":false,"grants":[]}"#;
    std::fs::write(&grants, read).unwrap();
    let grant = |to: &str| {
        let to = ["grants", "repository", to, "--file", &grants];
        db.run(&[&["--credential", &admin][..], &to].concat())
    };
    let both = format!(
        "operator action was refused: \"alice\" is the login name of account {alice} and the actor of account {bob}: write name:alice or principal:alice"
    );
    let said = failure(&grant("alice"));
    assert!(said.contains(&both), "{said}");
    let review = ["review-grant", "repository", "alice", "--allow", "true"];
    let said = failure(&db.run(&[&["--credential", &admin][..], &review].concat()));
    assert!(said.contains(&both), "{said}");
    let said = failure(&db.run(&["account-show", "alice"]));
    assert!(said.contains(&both), "{said}");
    let granted = |client: &mut Client| -> Vec<String> {
        let rows = client.query(
            "SELECT actor_id FROM alt_grants WHERE actor_id<>'owner' ORDER BY 1",
            &[],
        );
        rows.unwrap().iter().map(|row| row.get(0)).collect()
    };
    assert_eq!(granted(&mut client), Vec::<String>::new());

    // said which, each command goes to the one that was meant
    assert!(grant("name:alice").status.success());
    assert_eq!(granted(&mut client), [alice.clone()]);
    assert!(grant("principal:alice").status.success());
    assert_eq!(granted(&mut client), [alice.clone(), "alice".into()]);
    assert_eq!(
        db.ok(&["account-show", "principal:alice"])["account"]["id"],
        bob.as_str()
    );
    assert_eq!(
        db.ok(&["account-show", "name:alice"])["account"]["id"],
        alice.as_str()
    );

    // what reads as the id of an account and is none, and the name of the operator
    let absent = format!("acct_{}", "0".repeat(32));
    let said = failure(&grant(&absent));
    assert!(
        said.contains("operator action was refused: unknown account"),
        "{said}"
    );
    let said = failure(&grant("local-operator"));
    assert!(
        said.contains("operator action was refused: this actor name is the operator's"),
        "{said}"
    );
    assert_eq!(granted(&mut client).len(), 2);
}
