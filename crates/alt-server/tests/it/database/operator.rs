mod accounts;
mod begun;
mod change_links;
mod keys;
mod maintenance;
mod observability;
mod observed;
mod provision;
mod quiet_proxy;
mod schema_21;
mod scrubbed;
mod secrets;
mod serving;
mod unread;
mod upgrade;
use super::*;
use alt_os::process::{Command, Stdio};
use alt_server::operator::{Config, HttpBounds};
use observed::{ObservedServer, ServerProcess};
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::Output,
};

struct OperatorDb {
    admin: String,
    name: String,
    root: alt_os::temp::TempDir,
    config: PathBuf,
    dsn: String,
}
impl OperatorDb {
    fn new() -> Self {
        let isolated = std::env::var("ALT_SERVER_TEST_ISOLATED");
        assert_eq!(isolated.as_deref(), Ok("1"));
        let admin = std::env::var("ALT_SERVER_TEST_ADMIN_DSN").unwrap();
        assert!(
            admin.contains("dbname=postgres"),
            "use the isolated PostgreSQL wrapper keyword DSN"
        );
        let name = format!(
            "alt_operator_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        Client::connect(&admin)
            .unwrap()
            .batch_execute(&format!("CREATE DATABASE {name}"))
            .unwrap();
        let dsn = admin.replace("dbname=postgres", &format!("dbname={name}"));
        let root = alt_os::temp::tempdir().unwrap();
        let config = root.path().join("server.json");
        let spec = Config {
            change_links: Vec::new(),
            portable: None,
            cloud: None,
            browser: None,
            version: 1,
            instance: InstanceSpec {
                installation_id: "operator-instance".into(),
                workspace_id: "operator-workspace".into(),
                deployment_mode: DeploymentMode::SelfHosted,
                runtime_generation: 1,
            },
            database_environment: "ALT_OPERATOR_DATABASE".into(),
            bytes_directory: root.path().join("bytes"),
            receipt_key_file: root.path().join("receipt.key"),
            email_key_file: None,
            listen: "127.0.0.1:0".parse().unwrap(),
            limits: limits(),
            tasks: task_limits(),
            http: HttpBounds {
                connections: 8,
                workers: 2,
                header_bytes: 16384,
                headers: 32,
                header_timeout_ms: 3000,
                body_timeout_ms: 5000,
                work_timeout_ms: 10000,
                connection_timeout_ms: 30000,
                database_connect_timeout_ms: 3000,
                database_statement_timeout_ms: 5000,
                upload_ttl_ms: 60000,
                worker_lease_ms: 30000,
                approval_ttl_ms: 60000,
                trusted_proxies: vec![],
                receiving_each: None,
                connections_each: None,
                receiving_megabytes: None,
                indexing_megabytes: None,
                sending_megabytes: None,
                large_sending_kib: None,
            },
        };
        std::fs::write(&config, alt_json::to_vec(&spec).unwrap()).unwrap();
        Self {
            admin,
            name,
            root,
            config,
            dsn,
        }
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alt-server"));
        alt_testutil::apart(&mut command);
        command
            .arg("--config")
            .arg(&self.config)
            .env("ALT_OPERATOR_DATABASE", &self.dsn);
        command
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    /// What is wrong with the tools of PostgreSQL on the path, where something is:
    /// a backup is made and read with them, and they refuse a server of a later
    /// version than their own. Said with the failure of a command that needs them,
    /// in place of whatever the command made of it.
    fn tools(&self) -> String {
        let server = Client::connect(&self.admin)
            .unwrap()
            .query_one("SHOW server_version_num", &[])
            .unwrap();
        let server = server.get::<_, String>(0).parse::<u32>().unwrap() / 10_000;
        let Ok(told) = Command::new("pg_dump").arg("--version").output() else {
            return "pg_dump is not on the path: a backup is made with it".into();
        };
        let told = String::from_utf8_lossy(&told.stdout).into_owned();
        let digits = told.trim_start_matches(|c: char| !c.is_ascii_digit());
        let major = digits.split(|c: char| !c.is_ascii_digit()).next();
        match major.and_then(|major| major.parse::<u32>().ok()) {
            Some(tool) if tool < server => format!(
                "pg_dump on the path is of PostgreSQL {tool} and the test server of {server}: \
                 run these tests with tools no older than the server, as with \
                 ALT_SERVER_TEST_POSTGRES_BIN=<the bin directory of a PostgreSQL {server}> \
                 scripts/with-test-postgres.sh and that directory first on PATH"
            ),
            _ => String::new(),
        }
    }
    fn ok(&self, args: &[&str]) -> alt_json::Value {
        let result = self.run(args);
        if !result.status.success() {
            let said = String::from_utf8_lossy(&result.stderr);
            let tools = match args.first() {
                Some(&"backup" | &"restore") => self.tools(),
                _ => String::new(),
            };
            panic!("{args:?}: {said}\n{tools}");
        }
        super::json::observe(&result.stdout);
        alt_json::from_slice(&result.stdout).unwrap()
    }
    fn path(&self, name: &str) -> String {
        self.root.path().join(name).to_str().unwrap().into()
    }
}
impl Drop for OperatorDb {
    fn drop(&mut self) {
        let dropped = format!("DROP DATABASE {} WITH (FORCE)", self.name);
        let mut client = Client::connect(&self.admin).unwrap();
        client.batch_execute(&dropped).unwrap();
    }
}
