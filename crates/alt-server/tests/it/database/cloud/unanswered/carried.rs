//! A request let in under a lease that ends a moment later is not refused
//! for it.
use super::*;
use alt_server_store::{Error, RefFilter};

/// the transactions that wait to read the leases of accounts
const WAITING: &str = "SELECT query FROM pg_stat_activity WHERE wait_event_type='Lock' \
     AND query LIKE '%alt_cloud_credentials%' AND query NOT LIKE '%LOCK TABLE%' \
     AND pid<>pg_backend_pid()";
const QUEUED: &str = "SELECT 1 FROM pg_stat_activity WHERE pid=$1 AND wait_event_type='Lock'";
const HOLD: &str = "BEGIN; LOCK TABLE alt_cloud_credentials IN ACCESS EXCLUSIVE MODE";
/// has the lease of every account end so long from now, as the database tells the time
const ENDS: &str = "UPDATE alt_cloud_credentials SET claims=jsonb_set(claims,\
     '{lease,expires_at_unix_ms}',\
     to_jsonb((floor(extract(epoch FROM clock_timestamp())*1000)::bigint+$1)::text))";

/// Runs `work` one transaction that reads the leases of accounts at a time:
/// each waits for the table, which is held, and is let on once it is seen to
/// wait, with whoever holds the table next already behind it. As it is let
/// on the lease has nine seconds left, within the ten in which it is
/// renewed; from the transaction `over` on it has ended. What `work` came
/// to, and the statement each transaction waited with. Nothing here goes by
/// how long anything takes.
fn stepped<T: Send>(f: &Fixture, over: usize, work: impl FnOnce() -> T + Send) -> (T, Vec<String>) {
    let (mut watch, mut holder) = (f.client(), f.client());
    holder.batch_execute(HOLD).unwrap();
    let pause = || std::thread::sleep(Duration::from_millis(2));
    std::thread::scope(|scope| {
        let work = scope.spawn(work);
        let mut read = Vec::new();
        loop {
            let waits = loop {
                let waiting = watch.query(WAITING, &[]).unwrap();
                if let Some(row) = waiting.first() {
                    break Some(row.get::<_, String>(0));
                }
                if work.is_finished() {
                    break None;
                }
                pause();
            };
            let Some(statement) = waits else {
                break;
            };
            read.push(statement);
            let left: i64 = if read.len() >= over { -1 } else { 9000 };
            holder.execute(ENDS, &[&left]).unwrap();
            let mut next = f.client();
            let pid: i32 = next
                .query_one("SELECT pg_backend_pid()", &[])
                .unwrap()
                .get(0);
            let queued = scope.spawn(move || {
                next.batch_execute(HOLD).unwrap();
                next
            });
            while watch.query(QUEUED, &[&pid]).unwrap().is_empty() {
                pause();
            }
            holder.batch_execute("COMMIT").unwrap();
            holder = queued.join().unwrap();
        }
        holder.batch_execute("COMMIT").unwrap();
        (work.join().unwrap(), read)
    })
}
/// how many of those transactions found who the caller is
fn found(read: &[String]) -> usize {
    let finds = |statement: &&String| statement.starts_with("SELECT claims FROM");
    read.iter().filter(finds).count()
}

/// The platform is out and the lease of an account nears its end. A request
/// is let in under the lease as it is, and the lease ends before the request
/// does anything else. The request was found to be its account's once, and
/// goes on as that: it is not found again and refused. A Git request, which
/// is found again with its repository in one statement, is told that the
/// platform could not be asked, not that it is denied; one that is denied
/// the repository while its lease holds is told that.
#[test]
#[ignore = "requires isolated PostgreSQL and actual loopback HTTP platform fixture"]
fn a_lease_that_ends_once_a_request_was_let_in_under_it_is_not_held_against_the_request() {
    let mut f = Fixture::new();
    let platform = Platform::start(&f);
    platform.writes.store(true, Ordering::SeqCst);
    let Instance {
        server,
        runtime,
        token,
        ..
    } = instance(&mut f, &platform, |_| ());
    assert_eq!(server.command("GET", "/v1/capabilities", &token).0, 200);
    let admin = f.store.authenticate(&token).unwrap();
    let store = &mut f.store;
    (store.create_repository(&admin, "repository", 100_000_000)).unwrap();
    (store.set_grants(&admin, "repository", "owner", true, true, &grants())).unwrap();
    drop(server);
    platform.mode.store(1, Ordering::SeqCst);
    let (mut factory, _) = Running::parts(&f, Some(runtime), vec![]);
    // a transaction that waits for the table is let on by the test, not by its time running out
    factory.statement_timeout = Duration::from_secs(290);
    let (factory, token) = (&factory, &token);

    // the fourth transaction that reads the lease would find it over
    let (caller, read) = stepped(&f, 4, || {
        let mut store = factory.open().unwrap();
        factory.authenticate(&mut store, token)
    });
    assert_eq!(found(&read), 1, "{read:?}");
    assert!(caller.is_ok(), "{read:?}");

    let open = |repository: &'static str, over: usize| {
        stepped(&f, over, move || {
            let mut store = factory.open().unwrap();
            let opened = factory.git_open(&mut store, token, repository, RefFilter::All);
            opened.map(drop)
        })
    };
    let (opened, read) = open("repository", usize::MAX);
    assert!(opened.is_ok(), "{read:?}");
    let reads = read.len();
    // over from the transaction after the one that let the request in
    let (opened, read) = open("repository", reads);
    assert!(
        matches!(opened, Err(Error::AuthorityUnavailable)),
        "{read:?}"
    );
    // who is denied the repository under a lease that holds is told so
    let (opened, read) = open("absent", usize::MAX);
    assert!(matches!(opened, Err(Error::Unauthorized)), "{read:?}");
    platform.end();
}
