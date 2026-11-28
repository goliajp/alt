//! Schema 25 gives every browser account an id of its own. These hold the upgrade
//! of an instance of schema 24, whose accounts were rows of `alt_web_accounts`
//! named by the actor their tokens were issued to.
use super::*;

/// the layout a schema 24 database was created with
const BASELINE_24: &str = include_str!("../../fixtures/schema24/schema.sql");
const BASELINE_25: &str = include_str!("../../../../src/schema.sql");

/// the tables of schema 24 that schema 25 has no more, as that version made them
fn tables_24() -> &'static str {
    let from = BASELINE_24.find("CREATE TABLE alt_web_accounts (").unwrap();
    let to = BASELINE_24
        .find("CREATE TABLE alt_login_budgets (")
        .unwrap();
    &BASELINE_24[from..to]
}

/// Makes the database the schema 24 one it stands in for; harmless on one that
/// is. Its accounts become the rows that version had of them, and its sessions
/// name the actor again.
pub(in crate::database) fn as_schema_24(f: &Fixture) {
    let mut client = f.client();
    let there = "SELECT to_regclass('alt_accounts') IS NOT NULL";
    if !client.query_one(there, &[]).unwrap().get::<_, bool>(0) {
        return;
    }
    let earlier = format!(
        "DELETE FROM alt_schema WHERE version=25;
         CREATE TEMP TABLE accounts_24 AS SELECT a.actor_id,n.name,p.display_name,COALESCE(w.hash,'-'),a.administrator,a.state='disabled',a.generation FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=a.id LEFT JOIN alt_account_passwords w ON w.account=a.id;
         CREATE TEMP TABLE sessions_24 AS SELECT s.token_digest,a.actor_id,s.account_generation,s.expires_at,s.created_at FROM alt_web_sessions s JOIN alt_accounts a ON a.id=s.account;
         DROP TABLE alt_web_sessions,alt_account_merge_items,alt_account_merge_events,alt_email_attribution_events,alt_account_events,alt_account_passwords,alt_account_emails,alt_email_digest_keys,alt_reserved_names,alt_names,alt_account_profiles,alt_accounts;
         DROP FUNCTION alt_append_only(),alt_account_emails_primary();
         {}
         INSERT INTO alt_web_accounts SELECT * FROM accounts_24;
         INSERT INTO alt_web_sessions SELECT * FROM sessions_24;
         DROP TABLE accounts_24,sessions_24",
        tables_24()
    );
    client.batch_execute(&earlier).unwrap();
}

/// Everything a database is made of, by name: the columns of every table in
/// their order, the constraints, indexes, triggers and functions, and the
/// names nobody is given.
fn layout(f: &Fixture) -> Vec<String> {
    texts(f, "SELECT 'column '||c.relname||' '||row_number() OVER (PARTITION BY c.oid ORDER BY a.attnum)||' '||a.attname||' '||format_type(a.atttypid,a.atttypmod)||' '||a.attnotnull||' '||a.attidentity::text||a.attcompression::text||' '||COALESCE(pg_get_expr(d.adbin,d.adrelid),'') FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid JOIN pg_namespace n ON n.oid=c.relnamespace LEFT JOIN pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum WHERE n.nspname='public' AND c.relkind='r' AND a.attnum>0 AND NOT a.attisdropped
        UNION ALL SELECT 'constraint '||conrelid::regclass||' '||conname||' '||pg_get_constraintdef(oid) FROM pg_constraint WHERE connamespace='public'::regnamespace
        UNION ALL SELECT 'index '||indexdef FROM pg_indexes WHERE schemaname='public'
        UNION ALL SELECT 'trigger '||pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid WHERE NOT t.tgisinternal AND c.relnamespace='public'::regnamespace
        UNION ALL SELECT 'function '||proname||' '||prosrc FROM pg_proc WHERE pronamespace='public'::regnamespace
        UNION ALL SELECT 'reserved '||name FROM alt_reserved_names
        ORDER BY 1")
}
pub(super) fn migrated(f: &mut Fixture, from: u32) {
    assert!(f.store.check_connection().is_err());
    super::super::schema_20::migrate(f, from).unwrap();
    f.store.check_connection().unwrap();
}
fn human() -> Attribution {
    Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    }
}
/// every row of a table as text, in an order of its own
fn rows(f: &Fixture, table: &str) -> Vec<String> {
    texts(f, &format!("SELECT t::text FROM {table} t ORDER BY 1"))
}

/// But for the accounts, the layout a new database gets is the one schema 24
/// had: what stands in for an instance of that version only has to put the
/// account tables back.
#[test]
fn everything_but_accounts_is_laid_out_as_schema_24_laid_it_out() {
    let without = BASELINE_24.replace(tables_24(), "");
    let body = |text: &str| text.split_once('\n').unwrap().1.to_owned();
    assert_eq!(body(&without), body(BASELINE_25));
    assert!(tables_24().contains("CREATE TABLE alt_web_sessions ("));
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn an_upgraded_instance_is_laid_out_as_a_new_one_is() {
    let new = Fixture::new();
    let mut upgraded = Fixture::new();
    let current = layout(&new);
    assert_eq!(layout(&upgraded), current);
    as_schema_24(&upgraded);
    let earlier = layout_24(&upgraded);
    assert!(
        earlier
            .iter()
            .any(|line| line.starts_with("column alt_web_accounts 1 actor_id text"))
    );
    assert!(
        earlier
            .iter()
            .any(|line| line.starts_with("column alt_web_sessions 2 actor_id text"))
    );
    assert!(
        !earlier.iter().any(|line| line.contains("alt_account")),
        "{earlier:?}"
    );
    as_schema_24(&upgraded);
    assert_eq!(layout_24(&upgraded), earlier);
    migrated(&mut upgraded, 24);
    assert_eq!(layout(&upgraded), current);
    assert!(
        current
            .iter()
            .any(|line| line.starts_with("column alt_web_sessions 5 account text"))
    );
    assert!(!current.iter().any(|line| line.contains("alt_web_accounts")));
    // an instance without a browser account has none afterwards, and its token is good
    assert_eq!(
        texts(&upgraded, "SELECT count(*)::text FROM alt_accounts"),
        ["0"]
    );
    assert!(
        upgraded
            .store
            .repository_info(&upgraded.credential, "repository")
            .is_ok()
    );
    assert!(matches!(
        super::super::schema_20::migrate(&mut upgraded, 24),
        Err(alt_server_store::Error::Precondition(_))
    ));
}
/// [`layout`] of a database that has no table of reserved names
fn layout_24(f: &Fixture) -> Vec<String> {
    (f.client())
        .batch_execute("CREATE TABLE alt_reserved_names(name text)")
        .unwrap();
    let mut found = layout(f);
    (f.client())
        .batch_execute("DROP TABLE alt_reserved_names")
        .unwrap();
    found.retain(|line| !line.contains("alt_reserved_names"));
    found
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_account_of_schema_24_keeps_its_actor_its_login_its_tokens_and_its_session() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    let session = signed_in(&mut f, "owner", PASSWORD).unwrap();
    as_schema_24(&f);
    let earlier = "SELECT actor_id||' '||login_name||' '||display_name||' '||left(password_hash,10)||' '||administrator||' '||disabled||' '||generation FROM alt_web_accounts";
    assert_eq!(
        texts(&f, earlier),
        ["owner owner owner $argon2id$ true false 1"]
    );
    let credentials = rows(&f, "alt_credentials");
    let grants = rows(&f, "alt_grants");
    migrated(&mut f, 24);

    assert_eq!(
        (rows(&f, "alt_credentials"), rows(&f, "alt_grants")),
        (credentials, grants)
    );
    let owner = f.store.account(OPERATOR, "owner", false).unwrap().account;
    assert!(owner.id.starts_with("acct_") && owner.id.len() == 37);
    assert_eq!(
        (owner.actor_id.as_str(), owner.login_name.as_str()),
        ("owner", "owner")
    );
    assert_eq!(
        (owner.kind.as_str(), owner.state.as_str()),
        ("human", "active")
    );
    assert!(owner.administrator && owner.password_login && owner.generation == 1);
    assert_eq!(events(&f, &owner.id), ["account.migrated by operator"]);
    assert_eq!(
        texts(&f, "SELECT details::text FROM alt_account_events"),
        ["{\"schema\": 25, \"renamed\": false}"]
    );
    // the token issued before the upgrade is the same actor's, with its grants
    assert_eq!(f.store.principal(&f.credential).unwrap().actor_id, "owner");
    assert!(f.store.repository_info(&f.credential, "repository").is_ok());
    // the session that was open is open, and is the account's
    let credential = f.store.authenticate(&session.token).unwrap();
    let open = f.store.browser_session(&credential, &origin()).unwrap();
    assert_eq!(
        (open.user.id.as_str(), open.user.actor_id.as_str()),
        (owner.id.as_str(), "owner")
    );
    assert_eq!(
        f.store
            .browser_sessions(&credential, &origin())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        texts(&f, "SELECT account FROM alt_web_sessions"),
        std::slice::from_ref(&owner.id)
    );
    assert_eq!(
        signed_in(&mut f, "owner", PASSWORD).unwrap().user.id,
        owner.id
    );
    assert!(signed_in(&mut f, "owner", "not the password of the account").is_none());
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn accounts_with_tokens_and_grants_and_login_names_the_rule_does_not_take_are_upgraded() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    // an account as the browser made them: an actor of its own, and a login name apart from it
    let token = (f
        .store
        .issue_local_token(&f.credential, "user-1", &human(), future(), false))
    .unwrap();
    (f.store
        .set_grants(&f.credential, "repository", "user-1", true, false, &[]))
    .unwrap();
    let bob = NewAccount {
        principal: Some("user-1"),
        ..person("bob")
    };
    f.store.create_account(OPERATOR, &bob).unwrap();
    let session = signed_in(&mut f, "bob", PASSWORD).unwrap();
    as_schema_24(&f);
    let hash = texts(
        &f,
        "SELECT password_hash FROM alt_web_accounts WHERE actor_id='user-1'",
    )
    .remove(0);
    let earlier = format!(
        "UPDATE alt_web_accounts SET login_name='bob.smith',generation=7 WHERE actor_id='user-1';
         UPDATE alt_web_sessions SET account_generation=7;
         INSERT INTO alt_web_accounts VALUES('user-2','bob-smith','Bob Two','{hash}',true,false,1),('user-3','eve@example.com','Eve','{hash}',false,true,4),('user_4','._.','Odd','{hash}',false,false,1),('user-5','{}','Long','{hash}',false,false,1)",
        "x".repeat(128)
    );
    f.client().batch_execute(&earlier).unwrap();
    migrated(&mut f, 24);

    let accounts = texts(
        &f,
        "SELECT a.actor_id||' '||n.name||' '||p.display_name||' '||a.kind||' '||a.state||' '||a.administrator||' '||a.generation||' '||(e.details->>'renamed') FROM alt_accounts a JOIN alt_names n ON n.account=a.id JOIN alt_account_profiles p ON p.account=a.id JOIN alt_account_events e ON e.account=a.id ORDER BY 1",
    );
    assert_eq!(
        accounts,
        [
            "user-1 bob-smith-2 A Person human active false 7 true".to_owned(),
            "user-2 bob-smith Bob Two human active true 1 false".to_owned(),
            "user-3 eve-example-com Eve human disabled false 4 true".to_owned(),
            format!("user-5 {} Long human active false 1 true", "x".repeat(39)),
            "user_4 unnamed Odd human active false 1 true".to_owned(),
        ]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_account_passwords WHERE hash LIKE '$argon2id$%'"
        ),
        ["5"]
    );
    let ids = texts(&f, "SELECT id FROM alt_accounts");
    assert!(
        ids.iter()
            .all(|id| id.starts_with("acct_") && id.len() == 37)
    );
    // the token and the grants of the actor are the account's, and so is its session
    let credential = f.store.authenticate(&token).unwrap();
    assert_eq!(f.store.principal(&credential).unwrap().actor_id, "user-1");
    assert!(f.store.repository_info(&credential, "repository").is_ok());
    let open = f.store.authenticate(&session.token).unwrap();
    let user = f.store.browser_session(&open, &origin()).unwrap().user;
    assert_eq!(
        (
            user.actor_id.as_str(),
            user.login_name.as_str(),
            user.generation
        ),
        ("user-1", "bob-smith-2", 7)
    );
    // each signs in by the name it has now; the disabled one does not
    assert!(signed_in(&mut f, "bob.smith", PASSWORD).is_none());
    assert!(signed_in(&mut f, "bob-smith-2", PASSWORD).is_some());
    assert_eq!(
        signed_in(&mut f, "bob-smith", PASSWORD)
            .unwrap()
            .user
            .actor_id,
        "user-2"
    );
    assert!(signed_in(&mut f, "eve-example-com", PASSWORD).is_none());
    assert!(signed_in(&mut f, "unnamed", PASSWORD).is_some());
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_upgrade_that_fails_leaves_the_instance_as_it_was_and_is_then_done_again() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    made(&mut f, "second");
    signed_in(&mut f, "owner", PASSWORD).unwrap();
    as_schema_24(&f);
    // a row no account can be made of: the upgrade stops at it
    (f.client())
        .batch_execute("UPDATE alt_web_accounts SET display_name='' WHERE login_name='second'")
        .unwrap();
    let before = (
        layout_24(&f),
        rows(&f, "alt_web_accounts"),
        rows(&f, "alt_web_sessions"),
        rows(&f, "alt_schema"),
        rows(&f, "alt_instance"),
    );
    assert!(super::super::schema_20::migrate(&mut f, 24).is_err());
    let after = (
        layout_24(&f),
        rows(&f, "alt_web_accounts"),
        rows(&f, "alt_web_sessions"),
        rows(&f, "alt_schema"),
        rows(&f, "alt_instance"),
    );
    assert_eq!(after, before);
    (f.client())
        .batch_execute(
            "UPDATE alt_web_accounts SET display_name='Second' WHERE login_name='second'",
        )
        .unwrap();
    migrated(&mut f, 24);
    assert_eq!(
        texts(&f, "SELECT n.name FROM alt_names n ORDER BY 1"),
        ["owner", "second"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT max(version)::text||' '||count(*) FROM alt_schema"
        ),
        ["25 25"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_instance_of_schema_21_is_upgraded_all_the_way_with_its_accounts() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    Payload::new("before-the-upgrade", None).publish_new(&mut f.store, &f.credential);
    let session = signed_in(&mut f, "owner", PASSWORD).unwrap();
    super::super::schema_22::as_schema_21(&f);
    assert_eq!(
        texts(&f, "SELECT max(version)::text FROM alt_schema"),
        ["21"]
    );
    assert_eq!(rows(&f, "alt_web_accounts").len(), 1);
    migrated(&mut f, 21);
    assert_eq!(
        texts(
            &f,
            "SELECT max(version)::text||' '||count(*) FROM alt_schema"
        ),
        ["25 25"]
    );
    let owner = f.store.account(OPERATOR, "owner", false).unwrap().account;
    assert_eq!(owner.actor_id, "owner");
    assert_eq!(
        f.store
            .repository_info(&f.credential, "repository")
            .unwrap()
            .refs
            .len(),
        1
    );
    let credential = f.store.authenticate(&session.token).unwrap();
    assert_eq!(
        f.store
            .browser_session(&credential, &origin())
            .unwrap()
            .user
            .id,
        owner.id
    );
}
