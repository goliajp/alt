//! What the environment tells the server, read once before it listens.
//!
//! A number that does not read as one is an error the server ends with:
//! `ALT_SERVER_MAX_PUSH_BYTES=100M` taken for the default would be a
//! limit ten times the one that was meant.

use std::ffi::OsString;
use std::sync::OnceLock;
use std::time::Duration;

use super::http::Limits;

pub(super) mod work;

/// How many times the bytes a push may bring its entries and objects may
/// inflate to, all together, unless `ALT_SERVER_MAX_INFLATED_BYTES` says.
///
/// A history is packed as deltas, and what it inflates to is every
/// version of every file: some thirty times the bytes of the pack for the
/// history of a library, and more where large files change a little at a
/// time. Four times that is room for the histories there are, and still a
/// bound on what a pack made to be costly has the server hash.
const INFLATED_TIMES: u64 = 128;
/// How long what a peer still sends is taken on a connection that is
/// being ended.
const LINGER: Duration = Duration::from_secs(2);

/// What else the environment may give, as `--help` tells it. Each but the
/// first and those that are lists is a whole number above zero.
pub(super) const HELP: &str = "  \
ALT_SERVER_TEMP_DIR                     a directory on a disk for what is written for a time (the temporary files of the host)
  ALT_SERVER_WORKERS                      requests handled at once (4)
  ALT_SERVER_MAX_CONNECTIONS              connections served at once (256); never more than the files the process may have open leave room for: one beyond that waits as long as the head of a request may take, and is then answered 503
  ALT_SERVER_MAX_CONNECTIONS_PER_ADDRESS  of those, from one address that is not of this host (a quarter)
  ALT_SERVER_LOCAL_PEERS                  the addresses and networks that are of this host, with commas between (127.0.0.0/8,::1)
  ALT_SERVER_TRUSTED_PROXIES              the addresses of the proxies in front of this server, as such a list: what they write in X-Forwarded-For is whose a request is, and they are of this host (127.0.0.0/8,::1)
  ALT_SERVER_ORIGINS                      the addresses clients reach this server at, as https://host or http://host:port, with commas between: a signed push is taken for these only (unset: for the Host header of its request)
  ALT_SERVER_MAX_PUSH_BYTES               bytes of the body of a push (1 GiB)
  ALT_SERVER_MAX_INFLATED_BYTES           bytes the pack of a push inflates to (128 times a push)
  ALT_SERVER_MAX_INDEX_BYTES              memory the packs of pushes are indexed in, and as much on disk (3 pushes and 1 GiB)
  ALT_SERVER_MAX_INDEX_WAIT_MS            how long a push waits for that memory before a 503 (600000)
  ALT_SERVER_MAX_RECEIVING_BYTES          bytes of request bodies received and not yet handled (4 pushes); a quarter for one address
  ALT_SERVER_MAX_SENDING_BYTES            bytes of responses to fetches written and not yet sent (half of what is free for temporary files); a quarter for one address
  ALT_SERVER_MAX_FETCH_MS                 how long the response to a fetch is made before a 503 (600000)
  ALT_SERVER_KEEPALIVE_MS                 how long a fetch or a push whose pack is worked on hears nothing (5000)
  ALT_SERVER_MAX_OPEN_REPOS               repositories of a root kept open (16)
  ALT_SERVER_IO_TIMEOUT_MS                for the head of a request to come (20000)
  ALT_SERVER_IO_WINDOW_MS                 in each of these a body or a response has to move (30000)
  ALT_SERVER_IO_MIN_BYTES_PER_SEC         by this much on average (1024)
  ALT_SERVER_LARGE_MIN_BYTES_PER_SEC      a response larger than the quarter of an address, by this much in each 30 seconds while another waits for its turn (1048576)
  ALT_SERVER_SHUTDOWN_DEADLINE_MS         for requests under way when the server is stopped (30000)";

pub(super) struct Told {
    /// `ALT_SERVER_MAX_PUSH_BYTES`: the bytes of the body of a request
    pub(super) push_bytes: u64,
    /// `ALT_SERVER_MAX_INFLATED_BYTES`: what the pack of a push inflates to
    pub(super) inflated_bytes: u64,
    /// `ALT_SERVER_MAX_INDEX_BYTES`: the memory the packs of pushes take
    /// between them while they are indexed; a push waits for it
    pub(super) index_bytes: u64,
    /// `ALT_SERVER_MAX_INDEX_WAIT_MS`: how long a push waits for that
    /// memory before it is told to come again. It has a worker while it
    /// waits, and its body is sent anew when it comes again. What it
    /// waits for is the packs of the other workers, three by default,
    /// each indexed in under a minute where it is as large as a push may
    /// be: ten minutes is several times as long as they take together
    pub(super) index_wait: Duration,
    /// The bases of deltas that memory has no room for, in files in the
    /// directory this process has under `ALT_SERVER_TEMP_DIR` for what it
    /// writes for a time: as much there as in memory. Nothing before the
    /// process has made the directory
    pub(super) bases: Option<alt_git_pack::BaseFiles>,
    /// `ALT_SERVER_MAX_SENDING_BYTES`: the bytes the responses to fetches
    /// take on the disk between them until they are sent. Not set, it is
    /// zero here and [`told`] makes it half of what is free
    pub(super) sending_bytes: u64,
    /// `ALT_SERVER_MAX_FETCH_MS`: how long the response to a fetch is made.
    /// A fetch has a worker while its objects are looked for and packed,
    /// and what it asks for is as its sender made it. Part of the history
    /// of a large repository, 350,000 objects, took three and a half
    /// minutes on a host busy with other work: ten are several times that
    pub(super) fetch: Duration,
    /// `ALT_SERVER_KEEPALIVE_MS`: how long a fetch hears nothing while its
    /// pack is made, and a push while its pack is taken in, as
    /// `uploadpack.keepAlive` and `receive.keepAlive` are to Git, whose five
    /// seconds it is unless it is set
    pub(super) keepalive: Duration,
    /// `ALT_SERVER_WORKERS`
    pub(super) workers: usize,
    /// `ALT_SERVER_MAX_CONNECTIONS`
    pub(super) connections: usize,
    /// `ALT_SERVER_MAX_OPEN_REPOS`: the repositories of a root kept open
    /// at once. One takes some forty files, with its store and four
    /// requests reading it, and a process has a thousand by default
    pub(super) repos: usize,
    /// `ALT_SERVER_IO_TIMEOUT_MS` for the head of a request;
    /// `ALT_SERVER_IO_WINDOW_MS` and `ALT_SERVER_IO_MIN_BYTES_PER_SEC`
    /// for a body and a response to go on;
    /// `ALT_SERVER_MAX_CONNECTIONS_PER_ADDRESS`, a quarter of the
    /// connections unless it is set; `ALT_SERVER_MAX_RECEIVING_BYTES`,
    /// four bodies of the largest size unless it is set
    pub(super) io: Limits,
    /// `ALT_SERVER_LOCAL_PEERS`: the networks whose peers are of this host
    /// and counted for no address, the loopback addresses unless it is
    /// set; and the proxies, which have the connections of everybody
    pub(super) here: &'static [super::http::Network],
    /// `ALT_SERVER_TRUSTED_PROXIES`: the peers that say whose a request
    /// is; the loopback addresses unless it is set
    pub(super) proxies: &'static [super::http::Network],
    /// `ALT_SERVER_ORIGINS`: the addresses the server is reached at, as
    /// certificates of pushes are compared with them; none unless it is set
    pub(super) origins: Vec<String>,
    /// `ALT_SERVER_SHUTDOWN_DEADLINE_MS`
    pub(super) shutdown: Duration,
    /// `ALT_SERVER_LARGE_MIN_BYTES_PER_SEC`: what a large response another
    /// waits for is taken at, at the least
    pub(super) large_rate: u64,
}

/// The number `name` is set to, above zero; `otherwise` where it is not
/// set.
fn number<T: std::str::FromStr + PartialOrd + Default>(
    lookup: &dyn Fn(&str) -> Option<OsString>,
    name: &str,
    otherwise: T,
) -> Result<T, String> {
    let Some(value) = lookup(name) else {
        return Ok(otherwise);
    };
    let read = value.to_str().and_then(|text| text.parse::<T>().ok());
    let read = read.filter(|number| *number > T::default());
    read.ok_or_else(|| format!("{name}={value:?}: a whole number above zero is expected"))
}

impl Told {
    pub(super) fn read(lookup: &dyn Fn(&str) -> Option<OsString>) -> Result<Told, String> {
        let push_bytes = number(lookup, "ALT_SERVER_MAX_PUSH_BYTES", 1u64 << 30)?;
        let inflated = push_bytes.saturating_mul(INFLATED_TIMES);
        // the largest object a push may bring three times over, and the
        // bases held beside it: room for one push at its worst
        let index = push_bytes.saturating_mul(3).saturating_add(1 << 30);
        let grace = number(lookup, "ALT_SERVER_IO_TIMEOUT_MS", 20_000u64)?;
        let grace = Duration::from_millis(grace);
        let window = number(lookup, "ALT_SERVER_IO_WINDOW_MS", 30_000u64)?;
        let rate = number(lookup, "ALT_SERVER_IO_MIN_BYTES_PER_SEC", 1024u64)?;
        let connections = number(lookup, "ALT_SERVER_MAX_CONNECTIONS", 256usize)?;
        let each = (connections / 4).max(1);
        let spool = push_bytes.saturating_mul(4);
        let shutdown = number(lookup, "ALT_SERVER_SHUTDOWN_DEADLINE_MS", 30_000u64)?;
        let index_wait = number(lookup, "ALT_SERVER_MAX_INDEX_WAIT_MS", 600_000u64)?;
        let fetch = number(lookup, "ALT_SERVER_MAX_FETCH_MS", 600_000u64)?;
        let keepalive = number(lookup, "ALT_SERVER_KEEPALIVE_MS", 5_000u64)?;
        let large_rate = number(lookup, "ALT_SERVER_LARGE_MIN_BYTES_PER_SEC", 1u64 << 20)?;
        let networks = |name: &str| match lookup(name) {
            None => Ok(super::http::LOOPBACK.to_vec()),
            Some(told) => {
                let read = told.to_str().ok_or("no text".to_owned());
                let read = read.and_then(super::http::networks);
                read.map_err(|why| format!("{name}={told:?}: {why}"))
            }
        };
        let proxies = networks("ALT_SERVER_TRUSTED_PROXIES")?;
        let mut here = networks("ALT_SERVER_LOCAL_PEERS")?;
        let beside: Vec<_> = proxies
            .iter()
            .filter(|proxy| !here.contains(proxy))
            .collect();
        here.extend(beside);
        let origins = match lookup("ALT_SERVER_ORIGINS") {
            None => Vec::new(),
            Some(told) => {
                let expected = "https://host or http://host:port is expected, with commas between";
                let unread = || format!("ALT_SERVER_ORIGINS={told:?}: {expected}");
                let text = told.to_str().ok_or_else(unread)?;
                let read = text.split(',').map(alt_wire::origin);
                read.collect::<Option<Vec<_>>>().ok_or_else(unread)?
            }
        };
        Ok(Told {
            push_bytes,
            inflated_bytes: number(lookup, "ALT_SERVER_MAX_INFLATED_BYTES", inflated)?,
            index_bytes: number(lookup, "ALT_SERVER_MAX_INDEX_BYTES", index)?,
            index_wait: Duration::from_millis(index_wait),
            bases: None,
            sending_bytes: number(lookup, "ALT_SERVER_MAX_SENDING_BYTES", 0u64)?,
            fetch: Duration::from_millis(fetch),
            keepalive: Duration::from_millis(keepalive),
            workers: number(lookup, "ALT_SERVER_WORKERS", 4usize)?,
            connections,
            repos: number(lookup, "ALT_SERVER_MAX_OPEN_REPOS", 16usize)?,
            io: Limits {
                grace,
                window: Duration::from_millis(window),
                floor: (rate.saturating_mul(window) / 1000).max(1),
                linger: LINGER.min(grace),
                each: number(lookup, "ALT_SERVER_MAX_CONNECTIONS_PER_ADDRESS", each)?,
                spool: number(lookup, "ALT_SERVER_MAX_RECEIVING_BYTES", spool)?,
            },
            here: Vec::leak(here),
            proxies: Vec::leak(proxies),
            origins,
            shutdown: Duration::from_millis(shutdown),
            large_rate,
        })
    }
}

/// What is said where the peers of this host are told and the proxies are
/// not: a deployment that named its proxy among those peers before the
/// proxies could be told counts every request through it for no address.
pub(super) const UNPROXIED: &str = "ALT_SERVER_LOCAL_PEERS is set and ALT_SERVER_TRUSTED_PROXIES is not: a request through a proxy among those peers counts for no address, and no limit of an address holds for it; name the proxy in ALT_SERVER_TRUSTED_PROXIES for it to count for whom it is";

/// What the environment of this process tells; the process ends where
/// it does not read.
pub(super) fn told() -> &'static Told {
    static TOLD: OnceLock<Told> = OnceLock::new();
    TOLD.get_or_init(|| {
        let lookup = |name: &str| std::env::var_os(name);
        if lookup("ALT_SERVER_LOCAL_PEERS").is_some()
            && lookup("ALT_SERVER_TRUSTED_PROXIES").is_none()
        {
            eprintln!("altd-server: {UNPROXIED}");
        }
        let mut told = Told::read(&lookup).unwrap_or_else(|why| super::die(&why));
        let made = work::open(std::env::var_os("ALT_SERVER_TEMP_DIR"))
            .and_then(|work| alt_git_pack::BaseFiles::open(&work.join("bases"), told.index_bytes));
        let unmade = |why| super::die(&format!("the directory for temporary files: {why}"));
        told.bases = Some(made.unwrap_or_else(unmade));
        if told.sending_bytes == 0 {
            let free = super::sending::half_of_what_is_free();
            let unread = |why| super::die(&format!("what is free for temporary files: {why}"));
            told.sending_bytes = free.unwrap_or_else(unread);
        }
        told
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(set: &[(&str, &str)]) -> Result<Told, String> {
        Told::read(&|name| {
            let found = set.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| OsString::from(value))
        })
    }

    #[test]
    fn a_number_that_does_not_read_ends_the_start_and_is_not_taken_for_the_default() {
        let unset = with(&[]).unwrap();
        assert_eq!(unset.index_bytes, 4 << 30);
        assert_eq!(unset.index_wait, Duration::from_secs(600));
        assert_eq!(unset.fetch, Duration::from_secs(600));
        assert_eq!(unset.keepalive, Duration::from_secs(5));
        assert_eq!(
            (unset.push_bytes, unset.inflated_bytes),
            (1 << 30, 128 << 30)
        );
        assert_eq!(
            (unset.workers, unset.connections, unset.repos),
            (4, 256, 16)
        );
        assert_eq!(unset.io.grace, Duration::from_secs(20));
        assert_eq!(unset.io.window, Duration::from_secs(30));
        assert_eq!((unset.io.floor, unset.io.each), (30 << 10, 64));
        assert_eq!(unset.io.spool, 4 << 30);
        let names = [
            "ALT_SERVER_MAX_PUSH_BYTES",
            "ALT_SERVER_MAX_INFLATED_BYTES",
            "ALT_SERVER_MAX_INDEX_BYTES",
            "ALT_SERVER_MAX_INDEX_WAIT_MS",
            "ALT_SERVER_MAX_FETCH_MS",
            "ALT_SERVER_KEEPALIVE_MS",
            "ALT_SERVER_WORKERS",
            "ALT_SERVER_MAX_CONNECTIONS",
            "ALT_SERVER_MAX_OPEN_REPOS",
            "ALT_SERVER_IO_TIMEOUT_MS",
            "ALT_SERVER_IO_WINDOW_MS",
            "ALT_SERVER_IO_MIN_BYTES_PER_SEC",
            "ALT_SERVER_MAX_CONNECTIONS_PER_ADDRESS",
            "ALT_SERVER_MAX_RECEIVING_BYTES",
            "ALT_SERVER_SHUTDOWN_DEADLINE_MS",
        ];
        for name in names {
            for value in [
                "100M",
                "0",
                "-1",
                "",
                " 5",
                "1e3",
                "99999999999999999999999",
            ] {
                let why = with(&[(name, value)]).err().expect(value);
                assert!(why.starts_with(&format!("{name}={value:?}: ")), "{why}");
            }
            assert!(with(&[(name, "5")]).is_ok());
        }
        // the networks that are of this host: the loopback ones, or those told
        assert_eq!(unset.here, super::super::http::LOOPBACK);
        let told = with(&[("ALT_SERVER_LOCAL_PEERS", "172.30.90.1,10.0.0.0/8")]).unwrap();
        assert_eq!((told.here.len(), told.proxies), (4, unset.proxies));
        // the proxies, which are of this host too: the loopback ones, or those told
        assert_eq!(unset.proxies, super::super::http::LOOPBACK);
        let told = with(&[
            ("ALT_SERVER_LOCAL_PEERS", "127.0.0.0/8,10.0.0.0/8"),
            ("ALT_SERVER_TRUSTED_PROXIES", "10.0.0.5,127.0.0.0/8"),
        ]);
        let told = told.unwrap();
        assert_eq!((told.here.len(), told.proxies.len()), (3, 2));
        assert_eq!(told.here[2], told.proxies[0]);
        let why = with(&[("ALT_SERVER_TRUSTED_PROXIES", "proxy")])
            .err()
            .unwrap();
        assert!(
            why.starts_with("ALT_SERVER_TRUSTED_PROXIES=\"proxy\": "),
            "{why}"
        );
        for value in ["", "10.0.0.0/33", "localhost"] {
            let why = with(&[("ALT_SERVER_LOCAL_PEERS", value)])
                .err()
                .expect(value);
            assert!(
                why.starts_with(&format!("ALT_SERVER_LOCAL_PEERS={value:?}: ")),
                "{why}"
            );
        }
        assert!(unset.origins.is_empty());
        let told = with(&[(
            "ALT_SERVER_ORIGINS",
            "https://Alt.Example/, http://10.0.0.5:8090,https://[::1]:443,http://[fe80::1]:81",
        )]);
        let read = [
            "https://alt.example",
            "http://10.0.0.5:8090",
            "https://[::1]",
            "http://[fe80::1]:81",
        ];
        assert_eq!(told.unwrap().origins, read);
        for value in [
            "",
            "alt.example",
            "https://a.example/alt",
            "https://a.example,",
            // no client writes the host of an address so
            "https://[0:0:0:0:0:0:0:1]",
            "https://127.1",
            "https://010.0.0.1",
            "https://alt.example.",
            "http://alt.example:0",
            "http://alt.example:08090",
            "http://alt.example:65536",
            "http://alt..example",
        ] {
            let why = with(&[("ALT_SERVER_ORIGINS", value)]).err().expect(value);
            let named = format!("ALT_SERVER_ORIGINS={value:?}: ");
            assert!(why.starts_with(&named), "{why}");
        }
        // a large response another waits for is taken at a mebibyte a second, or as told
        assert_eq!(unset.large_rate, 1 << 20);
        let told = with(&[("ALT_SERVER_LARGE_MIN_BYTES_PER_SEC", "262144")]);
        assert_eq!(told.unwrap().large_rate, 256 << 10);
        assert!(with(&[("ALT_SERVER_LARGE_MIN_BYTES_PER_SEC", "0")]).is_err());
        // the largest number there is counts on without wrapping
        let most = with(&[("ALT_SERVER_MAX_PUSH_BYTES", "18446744073709551615")]).unwrap();
        assert_eq!((most.push_bytes, most.inflated_bytes), (u64::MAX, u64::MAX));
    }
}
