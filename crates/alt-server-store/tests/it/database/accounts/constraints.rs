//! What the tables refuse, whoever writes to them: each constraint by its name.
use super::*;

fn id(n: u8) -> String {
    format!("acct_{}", format!("{n:02x}").repeat(16))
}
/// three accounts of persons, with a profile and a name each
fn three(f: &Fixture) {
    let mut sql = String::new();
    for n in 1..=3u8 {
        let id = id(n);
        sql += &format!(
            "INSERT INTO alt_accounts(id,actor_id,kind,created_at) VALUES('{id}','{id}','human',1); INSERT INTO alt_account_profiles VALUES('{id}','P{n}'); INSERT INTO alt_names(name,account,claimed_at) VALUES('p{n}','{id}',1);"
        );
    }
    f.client().batch_execute(&sql).unwrap();
}
/// the constraint a statement is refused by
fn constraint(f: &Fixture, sql: &str) -> String {
    let error = (f.client().batch_execute(sql)).expect_err(sql);
    let server = error
        .as_server()
        .unwrap_or_else(|| panic!("{sql}: {error}"));
    server
        .constraint
        .clone()
        .unwrap_or_else(|| panic!("{sql}: {error}"))
}
fn held(f: &Fixture, expected: &[(&str, String)]) {
    for (name, sql) in expected {
        assert_eq!(&constraint(f, sql), name, "{sql}");
    }
}
fn digest(c: char) -> String {
    c.to_string().repeat(64)
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn an_account_row_is_held_to_its_id_its_kind_and_what_it_stands_under() {
    let f = Fixture::new();
    three(&f);
    let (a, b) = (id(1), id(2));
    let org = format!("org_{}", "0".repeat(32));
    let account = |id: &str, rest: &str, values: &str| {
        format!(
            "INSERT INTO alt_accounts(id,actor_id,created_at{rest}) VALUES('{id}','{id}',1{values})"
        )
    };
    let fresh = id(9);
    held(
        &f,
        &[
            (
                "alt_accounts_id_check",
                account("acct_1", ",kind", ",'human'"),
            ),
            (
                "alt_accounts_id_check",
                account(&fresh.to_uppercase(), ",kind", ",'human'"),
            ),
            ("alt_accounts_pkey", account(&a, ",kind", ",'human'")),
            (
                "alt_accounts_actor_id_key",
                format!(
                    "INSERT INTO alt_accounts(id,actor_id,kind,created_at) VALUES('{fresh}','{a}','human',1)"
                ),
            ),
            (
                "alt_accounts_kind_check",
                account(&fresh, ",kind", ",'robot'"),
            ),
            (
                "alt_accounts_state_check",
                account(&fresh, ",kind,state", ",'human','gone'"),
            ),
            (
                "alt_accounts_generation_check",
                account(&fresh, ",kind,generation", ",'human',0"),
            ),
            (
                "alt_accounts_organization_check",
                account(&fresh, ",kind,organization", ",'managed','acme'"),
            ),
            (
                "alt_accounts_parent_fkey",
                account(&fresh, ",kind,parent", &format!(",'agent','{}'", id(8))),
            ),
            (
                "alt_accounts_merged_into_fkey",
                account(
                    &fresh,
                    ",kind,merged_into",
                    &format!(",'human','{}'", id(8)),
                ),
            ),
            (
                "alt_accounts_successor_fkey",
                account(&fresh, ",kind,successor", &format!(",'human','{}'", id(8))),
            ),
            (
                "alt_accounts_agent_parent",
                account(&fresh, ",kind,parent", &format!(",'human','{a}'")),
            ),
            (
                "alt_accounts_agent_parent",
                account(&fresh, ",kind,parent", &format!(",'service','{a}'")),
            ),
            (
                "alt_accounts_agent_parent",
                account(&fresh, ",kind,organization", &format!(",'human','{org}'")),
            ),
            (
                "alt_accounts_agent_parent",
                account(&fresh, ",kind", ",'agent'"),
            ),
            (
                "alt_accounts_agent_parent",
                account(
                    &fresh,
                    ",kind,parent,organization",
                    &format!(",'agent','{a}','{org}'"),
                ),
            ),
            (
                "alt_accounts_agent_parent",
                account(&fresh, ",kind", ",'managed'"),
            ),
            (
                "alt_accounts_agent_parent",
                account(
                    &fresh,
                    ",kind,parent,organization",
                    &format!(",'managed','{a}','{org}'"),
                ),
            ),
            (
                "alt_accounts_agent_administrator",
                account(
                    &fresh,
                    ",kind,parent,administrator",
                    &format!(",'agent','{a}',true"),
                ),
            ),
            (
                "alt_accounts_not_itself",
                account(&fresh, ",kind,parent", &format!(",'agent','{fresh}'")),
            ),
            (
                "alt_accounts_not_itself",
                format!("UPDATE alt_accounts SET merged_into=id WHERE id='{a}'"),
            ),
            (
                "alt_accounts_not_itself",
                format!("UPDATE alt_accounts SET successor=id WHERE id='{a}'"),
            ),
            (
                "alt_account_profiles_display_name_check",
                format!("UPDATE alt_account_profiles SET display_name='' WHERE account='{a}'"),
            ),
            (
                "alt_account_profiles_display_name_check",
                format!(
                    "UPDATE alt_account_profiles SET display_name=repeat('x',257) WHERE account='{a}'"
                ),
            ),
            (
                "alt_account_profiles_account_fkey",
                format!("INSERT INTO alt_account_profiles VALUES('{fresh}','P')"),
            ),
            (
                "alt_account_passwords_account_fkey",
                format!("INSERT INTO alt_account_passwords VALUES('{fresh}','h',1)"),
            ),
            (
                "alt_web_sessions_account_fkey",
                format!(
                    "INSERT INTO alt_web_sessions(token_digest,account,account_generation,expires_at,created_at) SELECT token_digest,'{fresh}',1,1,1 FROM alt_credentials LIMIT 1"
                ),
            ),
        ],
    );
    // what the rows may be: an agent under a person or under an organization, a
    // managed account of an organization, and one account merged into another
    let allowed = format!(
        "{}; {}; {}; UPDATE alt_accounts SET merged_into='{a}',successor='{a}' WHERE id='{b}'; INSERT INTO alt_account_passwords VALUES('{a}','h',1)",
        account(&id(4), ",kind,parent", &format!(",'agent','{a}'")),
        account(&id(5), ",kind,organization", &format!(",'agent','{org}'")),
        account(
            &id(6),
            ",kind,organization,administrator",
            &format!(",'managed','{org}',true")
        ),
    );
    f.client().batch_execute(&allowed).unwrap();
    assert_eq!(
        constraint(
            &f,
            &format!("INSERT INTO alt_account_passwords VALUES('{a}','i',2)")
        ),
        "alt_account_passwords_pkey"
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_name_is_of_one_holder_for_good_and_the_reserved_ones_are_listed() {
    let f = Fixture::new();
    three(&f);
    let a = id(1);
    let org = format!("org_{}", "0".repeat(32));
    let name = |name: &str, account: &str| {
        format!("INSERT INTO alt_names(name,account,claimed_at) VALUES('{name}','{account}',1)")
    };
    let other = format!("org_{}", "1".repeat(32));
    let of_other = |name: &str| {
        format!("INSERT INTO alt_names(name,organization,claimed_at) VALUES('{name}','{other}',1)")
    };
    let mut expected: Vec<(&str, String)> = Vec::new();
    let long = "a".repeat(40);
    for refused in ["", "A", "a_b", "a.b", "a@b", "-a", "a-", "a b", "é", &long] {
        expected.push(("alt_names_name_check", of_other(refused)));
    }
    expected.extend([
        ("alt_names_pkey", of_other("p1")),
        ("alt_names_account_current", name("second", &a)),
        ("alt_names_account_fkey", name("second", &id(9))),
        ("alt_names_one_holder", "INSERT INTO alt_names(name,claimed_at) VALUES('nobody',1)".into()),
        ("alt_names_one_holder", format!("INSERT INTO alt_names(name,account,organization,claimed_at) VALUES('both','{}','{org}',1)", id(9))),
        ("alt_names_organization_check", "INSERT INTO alt_names(name,organization,claimed_at) VALUES('acme','acme',1)".into()),
    ]);
    held(&f, &expected);
    // a name that was given up stays its holder's, beside the one it has now,
    // and an organization holds names in the same space
    let later = format!(
        "UPDATE alt_names SET retired_at=2 WHERE name='p1'; {}; INSERT INTO alt_names(name,organization,claimed_at) VALUES('acme','{org}',1)",
        name("renamed", &a)
    );
    f.client().batch_execute(&later).unwrap();
    held(
        &f,
        &[
            ("alt_names_pkey", of_other("p1")),
            ("alt_names_pkey", of_other("acme")),
            (
                "alt_names_organization_current",
                format!(
                    "INSERT INTO alt_names(name,organization,claimed_at) VALUES('acme-2','{org}',1)"
                ),
            ),
        ],
    );
    let reserved = texts(&f, "SELECT name FROM alt_reserved_names ORDER BY 1");
    // the paths the pages of the package registry take are among them
    let pages = [
        "account", "admin", "api", "assets", "docs", "explore", "help", "login", "logout", "new",
        "search", "session", "settings", "share", "status", "token", "v2",
    ];
    for name in ["owner", "ghost", "root", "alt", "web", "git", "v1", "oauth"]
        .iter()
        .chain(&pages)
    {
        assert!(reserved.iter().any(|reserved| reserved == name), "{name}");
    }
    assert_eq!(reserved.len(), 84);
    assert!(
        reserved
            .iter()
            .all(|name| alt_server_store::login_name(name).is_ok())
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn an_address_is_of_one_account_and_an_account_with_a_verified_one_has_one_primary() {
    let f = Fixture::new();
    three(&f);
    let (a, b) = (id(1), id(2));
    let email = |email: &str, digest: &str, account: &str, rest: &str, values: &str| {
        format!(
            "INSERT INTO alt_account_emails(email,email_digest,account,added_at{rest}) VALUES('{email}','{digest}','{account}',1{values})"
        )
    };
    let (one, two) = (digest('1'), digest('2'));
    let first = email(
        "a@example.com",
        &one,
        &a,
        ",verified_at,is_primary",
        ",1,true",
    );
    f.client().batch_execute(&first).unwrap();
    // every character of ASCII that is no letter in upper case and no @ is taken before the @
    let marks = "!#$%&*+/=?^_`{|}~-[]0.z@a-1.xn--bcher-kva.example";
    assert_eq!(alt_server_store::email_address(marks).unwrap(), marks);
    let odd = format!(
        "{}; DELETE FROM alt_account_emails WHERE email='{marks}'",
        email(marks, &digest('4'), &b, "", "")
    );
    f.client().batch_execute(&odd).unwrap();
    let mut expected: Vec<(&str, String)> = Vec::new();
    let long = format!("{}@example.com", "a".repeat(243));
    for refused in [
        "A@example.com",
        "a@Example.com",
        "a",
        "@example.com",
        "a@",
        "a@b@c",
        "a b@example.com",
        "a\u{7f}@example.com",
        "\u{e9}@example.com",
        "a\u{200b}@example.com",
        "\u{ff41}@example.com",
        "a@b\u{fc}cher.example",
        "a@example.com.",
        "a@a_b.example",
        &long,
    ] {
        expected.push((
            "alt_account_emails_email_check",
            email(refused, &two, &b, "", ""),
        ));
    }
    expected.extend([
        // an account has an address once, and a verified one is of one account
        (
            "alt_account_emails_pkey",
            email("a@example.com", &two, &a, "", ""),
        ),
        (
            "alt_account_emails_verified",
            email(
                "a@example.com",
                &one,
                &b,
                ",verified_at,is_primary",
                ",1,true",
            ),
        ),
        (
            "alt_account_emails_email_digest_check",
            email("b@example.com", "1", &b, "", ""),
        ),
        (
            "alt_account_emails_account_fkey",
            email("b@example.com", &two, &id(9), "", ""),
        ),
        (
            "alt_account_emails_primary_verified",
            email("b@example.com", &two, &b, ",is_primary", ",true"),
        ),
        (
            "alt_account_emails_public_verified",
            email("b@example.com", &two, &b, ",is_public", ",true"),
        ),
        (
            "alt_account_emails_primary",
            email(
                "b@example.com",
                &two,
                &a,
                ",verified_at,is_primary",
                ",1,true",
            ),
        ),
        // a verified address and no primary one; the only primary one given up
        // while another verified one is left; the primary one deleted likewise
        (
            "alt_account_emails_one_primary",
            email("b@example.com", &two, &b, ",verified_at", ",1"),
        ),
    ]);
    held(&f, &expected);
    // unverified, the address of one account stands on another as well, and is
    // not verified there
    let beside = email("a@example.com", &one, &b, "", "");
    f.client().batch_execute(&beside).unwrap();
    held(
        &f,
        &[(
            "alt_account_emails_verified",
            format!(
                "UPDATE alt_account_emails SET verified_at=1,is_primary=true WHERE account='{b}'"
            ),
        )],
    );
    (f.client())
        .batch_execute(&format!(
            "DELETE FROM alt_account_emails WHERE account='{b}'"
        ))
        .unwrap();
    f.client()
        .batch_execute(&email(
            "b@example.com",
            &two,
            &a,
            ",verified_at,is_public",
            ",1,true",
        ))
        .unwrap();
    held(
        &f,
        &[
            (
                "alt_account_emails_public",
                email(
                    "c@example.com",
                    &digest('3'),
                    &a,
                    ",verified_at,is_public",
                    ",1,true",
                ),
            ),
            (
                "alt_account_emails_one_primary",
                "UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'".into(),
            ),
            (
                "alt_account_emails_one_primary",
                "DELETE FROM alt_account_emails WHERE email='a@example.com'".into(),
            ),
            (
                "alt_account_emails_one_primary",
                format!("UPDATE alt_account_emails SET account='{b}' WHERE email='b@example.com'"),
            ),
        ],
    );
    // the primary passes from one address to another within one transaction, an
    // unverified address stands beside them, and an account gives up its last one
    let passed = format!(
        "BEGIN; UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'; UPDATE alt_account_emails SET is_primary=true WHERE email='b@example.com'; COMMIT; {}; DELETE FROM alt_account_emails WHERE email<>'b@example.com'; DELETE FROM alt_account_emails",
        email("c@example.com", &digest('3'), &a, "", "")
    );
    f.client().batch_execute(&passed).unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn the_facts_are_only_added_to_and_a_merge_names_two_accounts() {
    let f = Fixture::new();
    three(&f);
    let (a, b) = (id(1), id(2));
    let one = digest('1');
    let event = |event: &str| {
        format!(
            "INSERT INTO alt_account_events(account,event,actor_kind,details,occurred_at,recorded_at) VALUES('{a}','{event}','operator','{{}}',1,1)"
        )
    };
    // who did it: of which kind, and by what name where the kind has one
    let by = |kind: &str, actor: &str| {
        event("account.created")
            .replace(
                "actor_kind,details,occurred_at,recorded_at) VALUES('",
                "actor_kind,actor,details,occurred_at,recorded_at) VALUES('",
            )
            .replace("'operator','{}'", &format!("'{kind}',{actor},'{{}}'"))
    };
    let merge = |event: &str, source: &str, target: &str, reverses: &str| {
        format!(
            "INSERT INTO alt_account_merge_events(event,source,target,reverses,actor_kind,actor,occurred_at,recorded_at) VALUES('{event}','{source}','{target}',{reverses},'account','{a}',1,1)"
        )
    };
    let quoted = format!("'{a}'");
    let kinds = format!(
        "{}; {}; {}",
        by("account", &quoted),
        by("principal", "'owner'"),
        by("server", "NULL")
    );
    f.client().batch_execute(&kinds).unwrap();
    let facts = format!(
        "{}; INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('{one}','{a}','began',1,1); {}; {}; INSERT INTO alt_account_merge_items VALUES(1,0,'email','{one}','{{}}')",
        event("account.created"),
        merge("merged", &b, &a, "NULL"),
        merge("unmerged", &a, &b, "1"),
    );
    f.client().batch_execute(&facts).unwrap();
    let mut expected: Vec<(&str, String)> = Vec::new();
    for table in [
        "alt_account_events",
        "alt_email_attribution_events",
        "alt_account_merge_events",
        "alt_account_merge_items",
    ] {
        let column = if table == "alt_account_merge_items" {
            "kind"
        } else {
            "event"
        };
        expected.push((
            "alt_append_only",
            format!("UPDATE {table} SET {column}={column}"),
        ));
        expected.push(("alt_append_only", format!("DELETE FROM {table}")));
        expected.push(("alt_append_only", format!("TRUNCATE {table} CASCADE")));
    }
    expected.extend([
        ("alt_account_events_actor_kind_check", by("person", "NULL")),
        ("alt_account_events_actor", by("account", "NULL")),
        ("alt_account_events_actor", by("account", "'owner'")),
        ("alt_account_events_actor", by("principal", "NULL")),
        ("alt_account_events_actor", by("principal", &quoted)),
        ("alt_account_events_actor", by("operator", "'local-operator'")),
        ("alt_account_events_actor", by("server", &quoted)),
        ("alt_account_merge_events_actor", merge("merged", &b, &a, "NULL").replace("'account','", "'operator','")),
        ("alt_account_merge_events_actor_kind_check", merge("merged", &b, &a, "NULL").replace("'account','", "'nobody','")),
        ("alt_account_events_event_check", event("Created")),
        ("alt_account_events_event_check", event("created")),
        ("alt_account_events_account_fkey", event("account.created").replace(&a, &id(9))),
        ("alt_email_attribution_events_event_check", format!("INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('{one}','{a}','lent',1,1)")),
        ("alt_email_attribution_events_email_digest_check", format!("INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('a@example.com','{a}','began',1,1)")),
        ("alt_email_attribution_events_account_fkey", format!("INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('{one}','{}','began',1,1)", id(9))),
        ("alt_account_merge_events_event_check", merge("joined", &b, &a, "NULL")),
        ("alt_account_merge_events_two", merge("merged", &a, &a, "NULL")),
        ("alt_account_merge_events_reverses", merge("merged", &b, &a, "1")),
        ("alt_account_merge_events_reverses", merge("unmerged", &a, &b, "NULL")),
        ("alt_account_merge_events_reverses_key", merge("unmerged", &a, &b, "1")),
        ("alt_account_merge_events_reverses_fkey", merge("unmerged", &a, &b, "99")),
        ("alt_account_merge_events_source_fkey", merge("merged", &id(9), &a, "NULL")),
        ("alt_account_merge_events_target_fkey", merge("split", &a, &id(9), "NULL")),
        ("alt_account_merge_items_pkey", format!("INSERT INTO alt_account_merge_items VALUES(1,0,'email','{one}','{{}}')")),
        ("alt_account_merge_items_event_fkey", format!("INSERT INTO alt_account_merge_items VALUES(99,0,'email','{one}','{{}}')")),
        ("alt_account_merge_items_kind_check", format!("INSERT INTO alt_account_merge_items VALUES(1,1,'E-mail','{one}','{{}}')")),
        ("alt_account_merge_items_ordinal_check", format!("INSERT INTO alt_account_merge_items VALUES(1,-1,'email','{one}','{{}}')")),
    ]);
    held(&f, &expected);
    let left: i64 = (f.client().query_one("SELECT (SELECT count(*) FROM alt_account_events)+(SELECT count(*) FROM alt_email_attribution_events)+(SELECT count(*) FROM alt_account_merge_events)+(SELECT count(*) FROM alt_account_merge_items)", &[])).unwrap().get(0);
    assert_eq!(left, 8);
}
