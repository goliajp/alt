//! The tables of facts: only ever added to, and what a row of each is held to.
use super::constraints::{digest, held, id, three};
use super::*;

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
        "{}; INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{one}','{a}','began',1,1); {}; {}; INSERT INTO alt_account_merge_items VALUES(1,0,'email','{one}','{{}}')",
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
        ("alt_account_merge_events_actor_kind_check", merge("merged", &b, &a, "NULL").replace(&format!("'account',{quoted}"), "'nobody',NULL")),
        ("alt_email_attribution_events_digest_key_fkey", format!("INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(2,'{one}','{a}','began',1,1)")),
        ("alt_account_events_event_check", event("Created")),
        ("alt_account_events_event_check", event("created")),
        ("alt_account_events_account_fkey", event("account.created").replace(&a, &id(9))),
        ("alt_email_attribution_events_event_check", format!("INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{one}','{a}','lent',1,1)")),
        ("alt_email_attribution_events_email_digest_check", format!("INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'a@example.com','{a}','began',1,1)")),
        ("alt_email_attribution_events_account_fkey", format!("INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{one}','{}','began',1,1)", id(9))),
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
