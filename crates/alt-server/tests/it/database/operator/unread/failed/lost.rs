//! A publication whose attachment the repository has, and the volume does not give.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn with_attachment(request: &str, config: &Config) -> Payload {
    let mut payload = Payload::new(request, None);
    let raw = b"an attachment both have".to_vec();
    let blake3 = alt_hash::blake3::hash(&raw).to_hex().to_string();
    payload.manifest.entries.push(ContentEntry {
        kind: ContentKind::Attachment,
        blake3: blake3.clone(),
        bytes: raw.len() as u64,
        git_oid: None,
        chunks: vec![Chunk {
            offset: 0,
            bytes: raw.len() as u64,
            blake3,
        }],
    });
    payload.contents.push(raw);
    payload.publication.key.scope.installation_id = config.instance.installation_id.clone();
    payload.publication.content_manifest = payload.manifest.id(config.limits).unwrap();
    payload
}

pub(super) fn begin(server: &ObservedServer, token: &str, payload: &Payload) -> u16 {
    let request = alt_server::BeginRequest {
        publication: payload.publication.clone(),
        manifest: payload.manifest.clone(),
    };
    let path = "v1/repositories/repository/epochs/1/requests";
    let sent = ureq::post(&format!("{}/{path}", server.url))
        .timeout(Duration::from_secs(300))
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {token}"))
        .send_bytes(&alt_json::to_vec(&request).unwrap());
    match sent {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response.status(),
        Err(error) => panic!("{error}"),
    }
}

/// Whether the server says the request need not send the attachment.
pub(super) fn verified(db: &OperatorDb, payload: &Payload) -> bool {
    let entry = payload.manifest.entries.last().unwrap();
    let request = &payload.publication.key.request_id;
    let mut client = Client::connect(&db.dsn).unwrap();
    client
        .query_one(
            "SELECT verified FROM alt_request_content WHERE request_id=$1 AND blake3=$2",
            &[request, &entry.blake3],
        )
        .unwrap()
        .get(0)
}

/// An instance whose repository has an attachment that was published.
pub(super) struct Attached {
    pub(super) db: OperatorDb,
    pub(super) token: String,
    pub(super) config: Config,
    entry: ContentEntry,
    file: PathBuf,
}

impl Attached {
    pub(super) fn new() -> Self {
        let (db, token) = instance();
        let config = Config::read(&db.config).unwrap();
        let mut store = Store::open(
            Client::connect(&db.dsn).unwrap(),
            ByteStore::open(&config.bytes_directory).unwrap(),
            config.instance.clone(),
            config.signing_key().unwrap(),
            config.limits,
        )
        .unwrap();
        let credential = store.authenticate(&token).unwrap();
        let first = with_attachment("first", &config);
        store
            .begin(&credential, &first.publication, &first.manifest, 60_000)
            .unwrap();
        let entry = first.manifest.entries.last().unwrap().clone();
        let raw = first.contents.last().unwrap();
        let key = &first.publication.key;
        let limit = config.limits.object_bytes;
        let proof = store
            .bytes()
            .put(&key.scope, &entry.blake3, entry.bytes, limit, &mut &raw[..])
            .unwrap();
        store
            .register_content(&credential, key, &entry, &proof)
            .unwrap();
        // what a publication does with the pin of its request
        let mut client = Client::connect(&db.dsn).unwrap();
        let pin = "UPDATE alt_pins SET expires_at=NULL WHERE blake3=$1";
        assert_eq!(client.execute(pin, &[&entry.blake3]).unwrap(), 1);
        let file = (config.bytes_directory)
            .join(&config.instance.installation_id)
            .join("repository")
            .join(&entry.blake3);
        Self {
            db,
            token,
            config,
            entry,
            file,
        }
    }
    /// what a request of the name `request` with the same attachment is answered with
    fn begun(&self, server: &ObservedServer, request: &str) -> u16 {
        begin(server, &self.token, &with_attachment(request, &self.config))
    }
    /// whether that request need not send the attachment
    fn kept(&self, request: &str) -> bool {
        verified(&self.db, &with_attachment(request, &self.config))
    }
    /// takes the file away: where it is then
    fn aside(&self) -> PathBuf {
        let aside = self.file.with_extension("aside");
        std::fs::rename(&self.file, &aside).unwrap();
        aside
    }
}

/// A file that is not there is asked for again, and told of once; one the system
/// does not open is an error of the server, and nobody has to send it.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn an_attachment_lost_from_the_volume_is_logged_and_one_that_does_not_open_is_not_lost() {
    let f = Attached::new();
    let server = patient(&f.db);
    assert_eq!(f.begun(&server, "there"), 200);
    assert!(f.kept("there"));

    let aside = f.aside();
    // a link to itself does not open, for root neither
    std::os::unix::fs::symlink(&f.file, &f.file).unwrap();
    assert_eq!(f.begun(&server, "unread"), 503);
    std::fs::remove_file(&f.file).unwrap();
    std::fs::rename(&aside, &f.file).unwrap();
    assert_eq!(f.begun(&server, "unread"), 200);
    assert!(f.kept("unread"));

    std::fs::remove_file(&f.file).unwrap();
    assert_eq!(f.begun(&server, "gone"), 200);
    assert!(!f.kept("gone"));
    let fields = failure(server);
    let missing = std::fs::File::open(&f.file).unwrap_err();
    assert_eq!(
        fields["error"],
        format!("content {} is lost: {missing}", f.entry.blake3)
    );
    assert_eq!(fields["segment"], Value::Null);
}

/// The volume is not the one of the instance: a file that is not there tells nothing
/// of the attachment, and whoever runs the server is told of the volume.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn an_attachment_is_not_lost_where_the_volume_is_not_there() {
    let f = Attached::new();
    let server = patient(&f.db);
    let aside = f.aside();
    let marker = unmarked(&f.config);
    assert_eq!(f.begun(&server, "held"), 503);
    let fields = failure(server);
    assert_eq!(fields["error"], NOT_THERE, "{fields}");
    marker.back();
    std::fs::rename(&aside, &f.file).unwrap();
    let server = patient(&f.db);
    assert_eq!(f.begun(&server, "held"), 200);
    assert!(f.kept("held"));
}

#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn an_attachment_is_not_lost_where_its_directory_is_not_fit_to_be_used() {
    let f = Attached::new();
    let server = patient(&f.db);
    let aside = f.aside();
    let directory = f.file.parent().unwrap();
    let mode = |mode| std::fs::set_permissions(directory, PermissionsExt::from_mode(mode));
    mode(0o770).unwrap();
    assert_eq!(f.begun(&server, "held"), 503);
    mode(0o700).unwrap();
    std::fs::rename(&aside, &f.file).unwrap();
    assert_eq!(f.begun(&server, "held"), 200);
    assert!(f.kept("held"));
    let fields = failure(server);
    let told = "storage unavailable: storage directory type or permissions";
    assert_eq!(fields["error"], told, "{fields}");
}

/// The file is there again by the time the row of the repository is had.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn an_attachment_that_is_there_again_under_the_lock_is_neither_asked_for_nor_logged() {
    let f = Attached::new();
    let server = patient(&f.db);
    let aside = f.aside();
    let begun = held_while(
        &f.db,
        || f.begun(&server, "back"),
        |_| std::fs::rename(&aside, &f.file).unwrap(),
    );
    assert_eq!(begun, 200);
    assert!(f.kept("back"));
    let log = Log::of(server);
    assert_eq!(log.of_event("storage.failed"), Vec::<&Value>::new());
}
