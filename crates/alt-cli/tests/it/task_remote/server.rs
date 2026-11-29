//! The service the two clients of a task work against: a database of its own, a
//! byte store, and the HTTP service with the browser API.
use super::*;

pub(crate) struct Server {
    pub(crate) url: String,
    pub(crate) token: String,
    pub(super) bob: String,
    pub(super) reviewer: String,
    pub(super) store: Store,
    pub(super) admin: Credential,
    pub(super) admin_dsn: String,
    pub(super) database: String,
    pub(super) _root: alt_os::temp::TempDir,
    pub(super) factory: StoreFactory,
    pub(super) options: HttpOptions,
    pub(super) browser: alt_server::WebOptions,
    pub(super) shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    pub(super) thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub(crate) fn new() -> Self {
        assert_eq!(
            std::env::var("ALT_SERVER_TEST_ISOLATED").as_deref(),
            Ok("1"),
            "requires isolated PostgreSQL"
        );
        let admin_dsn = std::env::var("ALT_SERVER_TEST_ADMIN_DSN").unwrap();
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let database = format!(
            "alt_cli_remote_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Client::connect(&admin_dsn)
            .unwrap()
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .unwrap();
        let root = alt_os::temp::tempdir().unwrap();
        let spec = InstanceSpec {
            installation_id: "installation".into(),
            workspace_id: "workspace".into(),
            deployment_mode: DeploymentMode::SelfHosted,
            runtime_generation: 1,
        };
        let mut config: alt_pg::Config = admin_dsn.parse().unwrap();
        config.set_dbname(&database);
        let bytes = ByteStore::open(&root.path().join("bytes")).unwrap();
        let mut store = Store::initialize(
            config.connect().unwrap(),
            bytes.clone(),
            spec.clone(),
            SigningKey::from_bytes(&[7; 32]),
            limits(),
        )
        .unwrap();
        let token = store.bootstrap_admin("alice", future()).unwrap();
        let admin = store.authenticate(&token).unwrap();
        store
            .create_repository(&admin, "repository", 512 * 1024 * 1024)
            .unwrap();
        let attribution = Attribution {
            kind: ActorKind::Human,
            on_behalf_of: None,
            delegation_id: None,
            agent_session: None,
        };
        let bob = store
            .issue_local_token(&admin, "bob", &attribution, future(), false)
            .unwrap();
        let reviewer = store
            .issue_local_token(&admin, "reviewer", &attribution, future(), false)
            .unwrap();
        let grants = vec![Grant {
            refs: RefSelector::Namespace("refs/".into()),
            create: true,
            update: true,
            delete: true,
            force: true,
            paths: None,
        }];
        for actor in ["alice", "bob"] {
            store
                .set_grants(&admin, "repository", actor, true, true, &grants)
                .unwrap();
        }
        store
            .set_grants(&admin, "repository", "reviewer", true, false, &[])
            .unwrap();
        store
            .set_review_grant(&admin, "repository", "reviewer", true)
            .unwrap();
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let origin = alt_browser_auth::PublicOrigin::parse(&format!(
            "http://{}",
            socket.local_addr().unwrap()
        ))
        .unwrap();
        store.enable_browser(&admin, &origin).unwrap();
        browser::reviewer_account(&mut store);
        let asset_dir = std::env::var_os("ALT_WORKBENCH_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                let assets = root.path().join("web-assets");
                std::fs::create_dir(&assets).unwrap();
                std::fs::write(
                    assets.join("index.html"),
                    "<!doctype html><title>alt acceptance</title>",
                )
                .unwrap();
                assets
            });
        let browser = alt_server::WebOptions {
            origin,
            assets: alt_server::WebAssets::load(&asset_dir).unwrap(),
            session_ttl_ms: 600_000,
        };
        let factory = StoreFactory {
            change_links: Vec::new().into(),
            cloud: None,
            database: config,
            bytes,
            instance: spec,
            signing_key: SigningKey::from_bytes(&[7; 32]),
            limits: limits(),
            connect_timeout: Duration::from_secs(3),
            statement_timeout: Duration::from_secs(10),
            gate: Default::default(),
            email_keys: alt_server_store::EmailKeyFile::Keys(email_keys()),
        };
        let options = served::options();
        let (url, shutdown, thread) =
            Self::start(socket, factory.clone(), options.clone(), browser.clone());
        Self {
            url,
            token,
            bob,
            reviewer,
            store,
            admin,
            admin_dsn,
            database,
            _root: root,
            factory,
            options,
            browser,
            shutdown: Some(shutdown),
            thread: Some(thread),
        }
    }
    pub(super) fn start(
        socket: std::net::TcpListener,
        factory: StoreFactory,
        options: HttpOptions,
        browser: alt_server::WebOptions,
    ) -> (
        String,
        tokio::sync::oneshot::Sender<()>,
        std::thread::JoinHandle<()>,
    ) {
        let (address_tx, address_rx) = std::sync::mpsc::channel();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let listener = tokio::net::TcpListener::from_std(socket).unwrap();
                    address_tx.send(listener.local_addr().unwrap()).unwrap();
                    alt_server::serve_with_browser(
                        listener,
                        factory,
                        options,
                        Some(browser),
                        async {
                            let _ = shutdown_rx.await;
                        },
                    )
                    .await
                    .unwrap();
                });
        });
        (
            format!("http://{}", address_rx.recv().unwrap()),
            shutdown_tx,
            thread,
        )
    }
    pub(super) fn activate_recovery(&mut self, generation: u64) {
        self.shutdown.take().unwrap().send(()).unwrap();
        self.thread.take().unwrap().join().unwrap();
        self.store
            .activate_restored(generation, &"ab".repeat(32))
            .unwrap();
        self.factory.instance = self.store.spec().clone();
        let socket =
            std::net::TcpListener::bind(self.url.strip_prefix("http://").unwrap()).unwrap();
        socket.set_nonblocking(true).unwrap();
        let (url, shutdown, thread) = Self::start(
            socket,
            self.factory.clone(),
            self.options.clone(),
            self.browser.clone(),
        );
        assert_eq!(url, self.url);
        self.shutdown = Some(shutdown);
        self.thread = Some(thread);
    }
    pub(super) fn receipt_key(&self) -> String {
        alt_input::hex(SigningKey::from_bytes(&[7; 32]).verifying_key().as_bytes())
    }
    /// every browser session proved to be its account a quarter of an hour ago
    pub(super) fn aged_sessions(&self) {
        let mut config: alt_pg::Config = self.admin_dsn.parse().unwrap();
        config.set_dbname(&self.database);
        (config.connect().unwrap())
            .batch_execute("UPDATE alt_web_sessions SET confirmed_at=confirmed_at-900000")
            .unwrap();
    }
    pub(super) fn counts(&self) -> (i64, i64) {
        let mut config: alt_pg::Config = self.admin_dsn.parse().unwrap();
        config.set_dbname(&self.database);
        let row = config
            .connect()
            .unwrap()
            .query_one(
                "SELECT (SELECT count(*) FROM alt_audit),(SELECT count(*) FROM alt_outbox)",
                &[],
            )
            .unwrap();
        (row.get(0), row.get(1))
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
        Client::connect(&self.admin_dsn)
            .unwrap()
            .batch_execute(&format!("DROP DATABASE {} WITH (FORCE)", self.database))
            .unwrap();
    }
}

/// the email keys of the service under test
pub(super) fn email_keys() -> alt_server_store::EmailKeys {
    alt_server_store::EmailKeys::parse(format!("1 {}\n", "5a".repeat(32)).as_bytes()).unwrap()
}
