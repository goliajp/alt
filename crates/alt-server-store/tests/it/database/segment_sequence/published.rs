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
