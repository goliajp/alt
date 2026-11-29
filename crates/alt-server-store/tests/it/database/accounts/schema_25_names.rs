//! What the upgrade to schema 25 does where a login name is a text another
//! actor goes by, or comes out of the rewriting as a name nobody is given, and
//! with the name the audit keeps for the operator.
use super::schema_25::{as_schema_24, migrated};
use super::*;

fn human() -> Attribution {
    Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    }
}
/// rows of the earlier table of accounts, each with the password of the owner
fn earlier(f: &Fixture, rows: &[(&str, &str)]) {
    let hash = texts(
        f,
        "SELECT password_hash FROM alt_web_accounts WHERE actor_id='owner'",
    )
    .remove(0);
    let rows: Vec<String> = (rows.iter())
        .map(|(actor, login)| format!("('{actor}','{login}','{actor}','{hash}',false,false,1)"))
        .collect();
    let sql = format!("INSERT INTO alt_web_accounts VALUES{}", rows.join(","));
    f.client().batch_execute(&sql).unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_upgrade_rewrites_a_login_name_another_actor_goes_by_or_nobody_is_given() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    // actors without accounts: one with a token, one with a review grant
    let token = (f.store)
        .issue_local_token(&f.credential, "ci", &human(), future(), false)
        .unwrap();
    (f.store)
        .set_review_grant(&f.credential, "repository", "reviews", true)
        .unwrap();
    as_schema_24(&f);
    earlier(
        &f,
        &[
            // stays: no other actor goes by bob
            ("alice", "bob"),
            // the actor of the account above, the actor with the token, the one with the review grant
            ("user-b", "alice"),
            ("user-c", "ci"),
            ("user-d", "reviews"),
            // rewritten to a name nobody is given, the second one also its own actor
            ("user-e", "admin."),
            ("api", "api."),
            // rewritten to what it is called itself: that is its own
            ("same", "same."),
            // an actor only the audit remembers: its credentials are long removed
            ("user-f", "gone"),
        ],
    );
    (f.client())
        .batch_execute("INSERT INTO alt_instance_audit(actor_id,action,subject_id,details,occurred_at) VALUES('owner','credential.issue','gone','{}',1)")
        .unwrap();
    // a token of the name the audit keeps for the operator, as an earlier version issued one
    (f.client())
        .batch_execute("INSERT INTO alt_credentials(token_digest,actor_id,attribution,identity_source,expires_at,administrator) SELECT repeat('9',64),'local-operator',attribution,identity_source,expires_at,true FROM alt_credentials WHERE actor_id='owner' LIMIT 1")
        .unwrap();
    migrated(&mut f, 24);

    let names = texts(
        &f,
        "SELECT a.actor_id||' '||n.name||' '||(e.details->>'renamed') FROM alt_accounts a JOIN alt_names n ON n.account=a.id JOIN alt_account_events e ON e.account=a.id ORDER BY 1",
    );
    assert_eq!(
        names,
        [
            "alice bob false",
            "api api-2 true",
            "owner owner false",
            "same same true",
            "user-b alice-2 true",
            "user-c ci-2 true",
            "user-d reviews-2 true",
            "user-e admin-2 true",
            "user-f gone-2 true",
        ]
    );
    // every text is one identity now: none is refused for being two
    for (written, actor) in [
        ("alice", "alice"),
        ("bob", "alice"),
        ("alice-2", "user-b"),
        ("ci", "ci"),
        ("ci-2", "user-c"),
    ] {
        (f.store)
            .set_grants(&f.credential, "repository", written, true, false, &[])
            .unwrap();
        let given = "SELECT count(*)::text FROM alt_grants WHERE actor_id=$1";
        let given = f.client().query_one(given, &[&actor]).unwrap();
        assert_eq!(given.get::<_, String>(0), "1", "{written}");
    }
    // each signs in by the name it has now, and the token of the actor is that actor's
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    let by_new = signed_in(&mut f, "alice-2", PASSWORD).unwrap();
    assert_eq!(by_new.user.actor_id, "user-b");
    assert_eq!(
        signed_in(&mut f, "bob", PASSWORD).unwrap().user.actor_id,
        "alice"
    );
    let credential = f.store.authenticate(&token).unwrap();
    assert_eq!(f.store.principal(&credential).unwrap().actor_id, "ci");
    // the token that went by the name of the operator is over, and the audit says so
    assert_eq!(
        texts(
            &f,
            "SELECT revoked||' '||(revoked_at IS NOT NULL) FROM alt_credentials WHERE actor_id='local-operator'"
        ),
        ["true true"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT actor_id||' '||(details->>'credentials') FROM alt_instance_audit WHERE action='credential.operator_name'"
        ),
        ["local-operator 1"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_of_the_name_of_the_operator_is_not_taken_over_by_the_upgrade() {
    let mut f = Fixture::new();
    of_actor(&mut f, "owner", PASSWORD);
    as_schema_24(&f);
    earlier(&f, &[("local-operator", "operator-of-old")]);
    let refusal = crate::database::schema_20::migrate(&mut f, 24).unwrap_err();
    assert!(
        refusal
            .to_string()
            .contains("a browser account of the actor local-operator"),
        "{refusal}"
    );
    // nothing of the upgrade is left
    assert_eq!(
        texts(&f, "SELECT count(*)::text FROM alt_web_accounts"),
        ["2"]
    );
    assert_eq!(
        texts(&f, "SELECT max(version)::text FROM alt_schema"),
        ["24"]
    );
}
