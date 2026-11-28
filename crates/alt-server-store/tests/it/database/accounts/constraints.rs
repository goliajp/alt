//! What the tables refuse, whoever writes to them: each constraint by its name.
use super::*;

pub(super) fn id(n: u8) -> String {
    format!("acct_{}", format!("{n:02x}").repeat(16))
}
/// three accounts of persons, with a profile and a name each
pub(super) fn three(f: &Fixture) {
    let mut sql = String::new();
    for n in 1..=3u8 {
        let id = id(n);
        sql += &format!(
            "INSERT INTO alt_accounts(id,actor_id,kind,created_at) VALUES('{id}','{id}','human',1); INSERT INTO alt_account_profiles VALUES('{id}','P{n}'); INSERT INTO alt_names(name,account,claimed_at) VALUES('p{n}','{id}',1);"
        );
    }
    // the key the digests of these rows are said to be made with
    sql += &format!(
        "INSERT INTO alt_email_digest_keys VALUES(1,'{}',1)",
        digest('0')
    );
    f.client().batch_execute(&sql).unwrap();
}
/// the constraint a statement is refused by
pub(super) fn constraint(f: &Fixture, sql: &str) -> String {
    let error = (f.client().batch_execute(sql)).expect_err(sql);
    let server = error
        .as_server()
        .unwrap_or_else(|| panic!("{sql}: {error}"));
    server
        .constraint
        .clone()
        .unwrap_or_else(|| panic!("{sql}: {error}"))
}
pub(super) fn held(f: &Fixture, expected: &[(&str, String)]) {
    for (name, sql) in expected {
        assert_eq!(&constraint(f, sql), name, "{sql}");
    }
}
pub(super) fn digest(c: char) -> String {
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
    let session = |account: &str, device: &str| {
        format!(
            "INSERT INTO alt_web_sessions(token_digest,account,account_generation,expires_at,created_at,device,last_used_at,confirmed_at) SELECT token_digest,'{account}',1,1,1,{device},1,1 FROM alt_credentials LIMIT 1"
        )
    };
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
            ("alt_web_sessions_account_fkey", session(&fresh, "NULL")),
            ("alt_web_sessions_device_check", session(&a, "''")),
            (
                "alt_web_sessions_device_check",
                session(&a, &format!("'{}'", "d".repeat(257))),
            ),
        ],
    );
    let named = format!(
        "{}; DELETE FROM alt_web_sessions",
        session(&a, "'a browser'")
    );
    f.client().batch_execute(&named).unwrap();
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
    assert_eq!(reserved.len(), 166);
    assert!(
        reserved
            .iter()
            .all(|name| alt_server_store::login_name(name).is_ok())
    );
}
