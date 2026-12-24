mod accounts;
mod again;
mod browser;
mod buffered_read;
mod bulk_publication;
mod change_links;
mod claimed_sizes;
mod cloud;
mod cloud_binding;
mod delegation;
mod durable;
mod expiry;
mod faults;
mod json;
mod led;
mod maintenance;
mod pack_scrub;
mod pack_sweep;
mod pack_view;
mod provenance;
mod reading;
mod reading_uploads;
mod registration;
mod reserved_repositories;
mod retention;
mod review_reads;
mod schema_20;
mod schema_21;
mod schema_22;
mod schema_23;
mod segment_sequence;
mod segments;
mod single_copy;
mod tasks;
mod unproven;
mod upload_selection;

use alt_crypto::ed25519::SigningKey;
use alt_git_codec::{HashAlgo, ObjectId, ObjectKind};
use alt_pg::Client;
use alt_remote_protocol::*;
use alt_repository_service::{Grant, GraphLimits, RefSelector, verify_graph};
use alt_server_store::{ByteStore, Credential, InstanceSpec, Store};
use std::io::Cursor;
use std::{sync::atomic::*, time::*};

static NEXT: AtomicU64 = AtomicU64::new(1);
fn limits() -> Limits {
    Limits {
        request_bytes: 1_000_000,
        ref_updates: 100,
        record_roots: 100,
        manifest_entries: 1000,
        graph_objects: 1000,
        graph_edges: 10000,
        structured_bytes: 1_000_000,
        tree_paths: 1000,
        path_bytes: 4096,
        walk_steps: 100_000,
        chunk_bytes: 1_000_000,
        object_bytes: 10_000_000,
        total_bytes: 100_000_000,
    }
}
fn graph_limits() -> GraphLimits {
    GraphLimits {
        objects: 1000,
        edges: 10000,
        object_bytes: 10_000_000,
        total_bytes: 100_000_000,
        structured_bytes: 1_000_000,
        paths: 1000,
        path_bytes: 4096,
        walk_steps: 100_000,
    }
}
fn future() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 3_600_000
}
fn grants() -> Vec<Grant> {
    vec![Grant {
        refs: RefSelector::Namespace("refs/".into()),
        create: true,
        update: true,
        delete: true,
        force: true,
        paths: None,
    }]
}
/// the key the addresses of accounts are digested with in these tests
fn email_keys() -> alt_server_store::EmailKeys {
    alt_server_store::EmailKeys::parse(format!("1 {}\n", "07".repeat(32)).as_bytes()).unwrap()
}
struct Fixture {
    admin_dsn: String,
    database: String,
    root: alt_os::temp::TempDir,
    spec: InstanceSpec,
    signing_seed: [u8; 32],
    store: Store,
    token: String,
    credential: Credential,
}
/// a new volume at `path`, marked as the one of the instance
fn volume(path: &std::path::Path, spec: &InstanceSpec, key: &SigningKey) -> ByteStore {
    ByteStore::open(path).unwrap();
    mark(path, spec, key);
    ByteStore::of(path, alt_server_store::volume_identity(spec, key)).unwrap()
}
/// says at the root of a volume whose it is
fn mark(path: &std::path::Path, spec: &InstanceSpec, key: &SigningKey) {
    use std::os::unix::fs::OpenOptionsExt;
    let identity = alt_server_store::volume_identity(spec, key);
    let mut options = std::fs::OpenOptions::new();
    let marker = options.write(true).create_new(true).mode(0o600);
    let mut marker = marker.open(path.join("instance.json")).unwrap();
    std::io::Write::write_all(&mut marker, &alt_json::to_vec(&identity).unwrap()).unwrap();
}
impl Fixture {
    fn new() -> Self {
        Self::with_identity("installation", [7; 32])
    }
    fn with_identity(installation: &str, signing_seed: [u8; 32]) -> Self {
        assert_eq!(
            std::env::var("ALT_SERVER_TEST_ISOLATED").as_deref(),
            Ok("1"),
            "database tests require an explicitly isolated PostgreSQL service"
        );
        let admin_dsn = std::env::var("ALT_SERVER_TEST_ADMIN_DSN")
            .expect("isolated PostgreSQL admin DSN required");
        let database = format!(
            "alt_test_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let mut client = Client::connect(&admin_dsn).unwrap();
        client
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .unwrap();
        let root = alt_os::temp::tempdir().unwrap();
        let spec = InstanceSpec {
            installation_id: installation.into(),
            workspace_id: "workspace".into(),
            deployment_mode: DeploymentMode::SelfHosted,
            runtime_generation: 1,
        };
        let mut config: alt_pg::Config = admin_dsn.parse().unwrap();
        config.set_dbname(&database);
        let key = SigningKey::from_bytes(&signing_seed);
        let mut store = Store::initialize(
            config.connect().unwrap(),
            volume(&root.path().join("bytes"), &spec, &key),
            spec.clone(),
            key,
            limits(),
        )
        .unwrap();
        store.email_keys(Some(email_keys()));
        let token = store.bootstrap_admin("owner", future()).unwrap();
        let credential = store.authenticate(&token).unwrap();
        store
            .create_repository(&credential, "repository", 100_000_000)
            .unwrap();
        store
            .set_grants(&credential, "repository", "owner", true, true, &grants())
            .unwrap();
        Self {
            admin_dsn,
            database,
            root,
            spec,
            signing_seed,
            store,
            token,
            credential,
        }
    }
    fn client(&self) -> Client {
        let mut config: alt_pg::Config = self.admin_dsn.parse().unwrap();
        config.set_dbname(&self.database);
        config.connect().unwrap()
    }
    fn reopen(&self) -> Store {
        Store::open(
            self.client(),
            ByteStore::open(&self.root.path().join("bytes")).unwrap(),
            self.spec.clone(),
            SigningKey::from_bytes(&self.signing_seed),
            limits(),
        )
        .unwrap()
    }
    fn counts(&self) -> (i64, i64, i64) {
        let row=self.client().query_one("SELECT (SELECT count(*) FROM alt_refs),(SELECT count(*) FROM alt_audit),(SELECT count(*) FROM alt_outbox)",&[]).unwrap();
        (row.get(0), row.get(1), row.get(2))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let mut client = Client::connect(&self.admin_dsn).unwrap();
        client
            .batch_execute(&format!("DROP DATABASE {} WITH (FORCE)", self.database))
            .unwrap();
    }
}
struct Payload {
    publication: Publication,
    manifest: Manifest,
    contents: Vec<Vec<u8>>,
    commit: ObjectId,
}
impl Payload {
    fn new(request: &str, parent: Option<ObjectId>) -> Self {
        let tree = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Tree, b"");
        let parents = parent.map(|p| format!("parent {p}\n")).unwrap_or_default();
        let commit_bytes=format!("tree {tree}\n{parents}author A <a@example.test> 1 +0000\ncommitter A <a@example.test> 1 +0000\n\n{request}\n").into_bytes();
        let commit = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Commit, &commit_bytes);
        let contents = vec![vec![], commit_bytes];
        let entries = contents
            .iter()
            .zip([(ContentKind::Tree, tree), (ContentKind::Commit, commit)])
            .map(|(bytes, (kind, oid))| {
                let digest = alt_hash::blake3::hash(bytes).to_hex().to_string();
                ContentEntry {
                    kind,
                    blake3: digest.clone(),
                    bytes: bytes.len() as u64,
                    git_oid: Some(oid.to_string()),
                    chunks: if bytes.is_empty() {
                        vec![]
                    } else {
                        vec![Chunk {
                            offset: 0,
                            bytes: bytes.len() as u64,
                            blake3: digest,
                        }]
                    },
                }
            })
            .collect();
        let manifest = Manifest {
            protocol_version: VERSION,
            object_format: ObjectFormat::Sha1,
            entries,
        };
        let publication = Publication {
            protocol_version: VERSION,
            key: RequestKey {
                scope: Scope {
                    installation_id: "installation".into(),
                    repository_instance_id: "repository".into(),
                    recovery_epoch: 1,
                },
                actor_id: "owner".into(),
                request_id: request.into(),
            },
            attribution: Attribution {
                kind: ActorKind::Human,
                on_behalf_of: None,
                delegation_id: None,
                agent_session: None,
            },
            object_format: ObjectFormat::Sha1,
            refs: vec![RefUpdate {
                name: "refs/heads/main".into(),
                expected: parent.map(|p| p.to_string()),
                new: Some(commit.to_string()),
                force: false,
            }],
            record_roots: vec![],
            content_manifest: manifest.id(limits()).unwrap(),
        };
        Self {
            publication,
            manifest,
            contents,
            commit,
        }
    }
    fn upload(&self, store: &mut Store, credential: &Credential) {
        store
            .begin(credential, &self.publication, &self.manifest, 3_600_000)
            .unwrap();
        for (entry, bytes) in self.manifest.entries.iter().zip(&self.contents) {
            let proof = store
                .bytes()
                .put(
                    &self.publication.key.scope,
                    &entry.blake3,
                    entry.bytes,
                    limits().object_bytes,
                    &mut Cursor::new(bytes),
                )
                .unwrap();
            store
                .register_content(credential, &self.publication.key, entry, &proof)
                .unwrap();
        }
    }
    fn publish_new(&self, store: &mut Store, credential: &Credential) -> Receipt {
        self.upload(store, credential);
        self.publish(store, credential)
    }
    fn publish(&self, store: &mut Store, credential: &Credential) -> Receipt {
        let work = store
            .acquire_publication(credential, &self.publication.key, 30_000, 1000)
            .unwrap();
        let graph = verify_graph(
            work.source(),
            HashAlgo::Sha1,
            &work.roots().unwrap(),
            graph_limits(),
        )
        .unwrap();
        store.mark_ready(credential, &work, &graph).unwrap();
        store.publish(credential, &work, &graph).unwrap()
    }
}

mod portable;
