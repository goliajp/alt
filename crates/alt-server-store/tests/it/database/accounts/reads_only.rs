//! An account that only reads: what it is refused, wherever a change is decided.
use super::states::{begins, token};
use super::*;
use crate::database::tasks::{current_reviewer, integration_payload, ready_integration};

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_that_only_reads_is_shown_a_repository_it_does_not_push_to() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    (f.store)
        .set_grants(&f.credential, "repository", "alice", true, true, &grants())
        .unwrap();
    let (issued, credential) = token(&mut f, "alice", false);
    // what the server asks before it takes the body of a push
    let pushes = |f: &mut Fixture| {
        let view = f.store.pack_view(&credential, "repository").unwrap();
        let all = alt_server_store::RefFilter::All;
        let opened = f.store.git_open(&issued, "repository", all).unwrap().1;
        assert_eq!(view.writable, opened.writable);
        (
            view.writable,
            f.store
                .check_git_receive_access(&credential, "repository")
                .is_ok(),
        )
    };
    assert_eq!(pushes(&mut f), (true, true));
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    assert_eq!(pushes(&mut f), (false, false));
    assert!(!begins(&mut f, &credential, &alice.id, "while-reading"));
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Active)
        .unwrap();
    assert_eq!(pushes(&mut f), (true, true));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_reviewer_whose_account_only_reads_reads_what_waits_and_decides_nothing() {
    let mut f = Fixture::new();
    let base = Payload::new("review-base", None);
    base.upload(&mut f.store, &f.credential);
    base.publish(&mut f.store, &f.credential);
    let data = integration_payload(&base, false, false);
    let (_, reviewer) = current_reviewer(&mut f, &data);
    // the reviewer of the fixture is an actor with a token: it is given its account
    let account = NewAccount {
        principal: Some("reviewer"),
        ..person("reviewer")
    };
    f.store.create_account(OPERATOR, &account).unwrap();
    let key = &data.payload.publication.key;
    let (work, graph, tasks) = ready_integration(&mut f, &data);
    f.store.release_publication(&f.credential, &work).unwrap();
    let held = f
        .store
        .acquire_review(&reviewer, key, 60_000, 1000)
        .unwrap();
    let inspected = (f.store.review_selection(&reviewer, key).unwrap())
        .approval_context(limits())
        .unwrap();
    let approved = |f: &mut Fixture| {
        f.store.approve_integration(
            &reviewer,
            &held,
            &graph,
            &tasks,
            &data.integration,
            &inspected,
            60_000,
        )
    };

    (f.store)
        .set_account_state(OPERATOR, "reviewer", AccountState::ReadOnly)
        .unwrap();
    assert!(f.store.review_selection(&reviewer, key).is_ok());
    assert!(approved(&mut f).is_err());
    assert!(f.store.release_publication(&reviewer, &held).is_err());
    assert!(
        f.store
            .acquire_review(&reviewer, key, 60_000, 1000)
            .is_err()
    );
    assert_eq!(
        texts(&f, "SELECT count(*)::text FROM alt_current_approvals"),
        ["0"]
    );

    (f.store)
        .set_account_state(OPERATOR, "reviewer", AccountState::Active)
        .unwrap();
    approved(&mut f).unwrap();
    assert_eq!(
        texts(&f, "SELECT count(*)::text FROM alt_current_approvals"),
        ["1"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_that_only_reads_hands_an_agent_no_more_than_reading() {
    let mut f = Fixture::new();
    of_actor(&mut f, "owner", PASSWORD);
    let other = NewAccount {
        administrator: true,
        ..person("other")
    };
    f.store.create_account(OPERATOR, &other).unwrap();
    let asked = |token: char, grants: bool| {
        let mut request = crate::database::delegation::request();
        request.access_token = format!("alt1_{}", token.to_string().repeat(64));
        request.attribution.delegation_id = Some(format!("delegation-{token}"));
        if !grants {
            request.scope.grants.clear();
        }
        request
    };
    let owner = f.credential.clone();
    f.store.issue_agent(&owner, &asked('1', true)).unwrap();
    (f.store)
        .set_account_state(OPERATOR, "owner", AccountState::ReadOnly)
        .unwrap();
    // an agent is handed what its person may do, which is to read
    assert!(f.store.issue_agent(&owner, &asked('2', true)).is_err());
    f.store.issue_agent(&owner, &asked('3', false)).unwrap();
    for token in ['1', '3'] {
        let agent = (f.store.authenticate(&asked(token, true).access_token)).unwrap();
        assert!(f.store.repository_info(&agent, "repository").is_ok());
        let view = f.store.pack_view(&agent, "repository").unwrap();
        assert!(!view.writable, "{token}");
    }
    (f.store)
        .set_account_state(OPERATOR, "owner", AccountState::Active)
        .unwrap();
    let agent = (f.store.authenticate(&asked('1', true).access_token)).unwrap();
    assert!(f.store.pack_view(&agent, "repository").unwrap().writable);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn what_an_account_began_while_it_could_goes_no_further_once_it_only_reads() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    (f.store)
        .set_grants(&f.credential, "repository", "alice", true, true, &grants())
        .unwrap();
    let (_, credential) = token(&mut f, "alice", false);
    let mut payload = Payload::new("begun-before", None);
    payload.publication.key.actor_id = alice.id.clone();
    let key = payload.publication.key.clone();
    (f.store)
        .begin(
            &credential,
            &payload.publication,
            &payload.manifest,
            3_600_000,
        )
        .unwrap();
    let register = |f: &mut Fixture, index: usize| {
        let entry = &payload.manifest.entries[index];
        let proof = (f.store.bytes())
            .put(
                &key.scope,
                &entry.blake3,
                entry.bytes,
                limits().object_bytes,
                &mut Cursor::new(&payload.contents[index]),
            )
            .unwrap();
        f.store.register_content(&credential, &key, entry, &proof)
    };
    register(&mut f, 0).unwrap();
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    // it is told what became of its request, and adds nothing to it
    assert!(f.store.query(&credential, &key).is_ok());
    assert!(register(&mut f, 1).is_err());
    assert!(
        f.store
            .acquire_publication(&credential, &key, 30_000, 1000)
            .is_err()
    );
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Active)
        .unwrap();
    register(&mut f, 1).unwrap();
    payload.publish(&mut f.store, &credential);
}
