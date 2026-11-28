//! Publications that come to one repository at once.
use super::*;

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn different_parameters_same_id_and_concurrent_cas_do_not_duplicate() {
    let mut f = Fixture::new();
    let first = Payload::new("first", None);
    first.upload(&mut f.store, &f.credential);
    let mut changed = first.publication.clone();
    changed.refs[0].name = "refs/heads/other".into();
    assert!(
        f.store
            .begin(&f.credential, &changed, &first.manifest, 60_000)
            .is_err()
    );
    let second = Payload::new("second", None);
    second.upload(&mut f.store, &f.credential);
    let w1 = f
        .store
        .acquire_publication(&f.credential, &first.publication.key, 30_000, 1000)
        .unwrap();
    let g1 = verify_graph(
        w1.source(),
        HashAlgo::Sha1,
        &w1.roots().unwrap(),
        graph_limits(),
    )
    .unwrap();
    let w2 = f
        .store
        .acquire_publication(&f.credential, &second.publication.key, 30_000, 1000)
        .unwrap();
    let g2 = verify_graph(
        w2.source(),
        HashAlgo::Sha1,
        &w2.roots().unwrap(),
        graph_limits(),
    )
    .unwrap();
    f.store.mark_ready(&f.credential, &w1, &g1).unwrap();
    f.store.mark_ready(&f.credential, &w2, &g2).unwrap();
    let mut other = f.reopen();
    let cred = f.credential.clone();
    let left = std::thread::spawn(move || other.publish(&cred, &w1, &g1));
    let right = f.store.publish(&f.credential, &w2, &g2);
    assert_ne!(left.join().unwrap().is_ok(), right.is_ok());
    assert_eq!(f.counts(), (1, 1, 1));
}

/// Two publications come to the row of their repository at once, which another
/// transaction holds: each waits for it, one takes it after the other, and each
/// takes the next sequence for its segment. Neither meets the sequence of the
/// other, which the index of the live segments would refuse.
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn two_publications_at_once_each_take_a_sequence_of_their_own() {
    let mut f = Fixture::new();
    let mut other = f.reopen();
    let mut ready = Vec::new();
    for name in ["one", "other"] {
        let mut payload = Payload::new(name, None);
        payload.publication.refs[0].name = format!("refs/heads/{name}");
        payload.upload(&mut f.store, &f.credential);
        let key = &payload.publication.key;
        let work = (f.store)
            .acquire_publication(&f.credential, key, 30_000, 1000)
            .unwrap();
        let roots = work.roots().unwrap();
        let graph = verify_graph(work.source(), HashAlgo::Sha1, &roots, graph_limits()).unwrap();
        f.store.mark_ready(&f.credential, &work, &graph).unwrap();
        ready.push((work, graph));
    }
    let mut holder = f.client();
    let mut holding = holder.transaction().unwrap();
    let held = "SELECT 1 FROM alt_repositories WHERE id='repository' FOR UPDATE";
    holding.query_one(held, &[]).unwrap();
    let (work, graph) = ready.pop().unwrap();
    let credential = f.credential.clone();
    let left = std::thread::spawn(move || other.publish(&credential, &work, &graph));
    let (work, graph) = ready.pop().unwrap();
    let (mut store, credential) = (f.reopen(), f.credential.clone());
    let right = std::thread::spawn(move || store.publish(&credential, &work, &graph));
    let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock'";
    let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while f.client().query_one(waiting, &[]).unwrap().get::<_, i64>(0) != 2 {
        assert!(std::time::Instant::now() < until, "not two that wait");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    holding.commit().unwrap();
    let mut taken = [left, right].map(|publishing| {
        let receipt = publishing.join().unwrap().unwrap();
        receipt.body.transaction_sequence
    });
    taken.sort_unstable();
    assert_eq!(taken, [1, 2]);
    assert_eq!(sequences(&f), (vec![1, 2], 2));
    assert_eq!(f.counts(), (2, 2, 2));
}
