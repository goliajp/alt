//! The first half of one task carried across two clients: alice starts it
//! and publishes, bob receives and adopts it, continues it, has it reviewed,
//! integrated and exported.
use super::*;
use crate::scene::Scene;
use std::path::PathBuf;

pub(super) struct Clients {
    pub(super) alice: PathBuf,
    pub(super) bob: PathBuf,
    pub(super) aw: PathBuf,
    pub(super) bw: PathBuf,
    pub(super) url: String,
}

/// Alice's repository pushed to the service, bob's imported from a clone of
/// it, and a workspace in each.
pub(super) fn clients(server: &Server, root: &Scene) -> Clients {
    let alice = root.path().join("alice");
    let bob = root.path().join("bob");
    let aw = root.path().join("alice-work");
    let bw = root.path().join("bob-work");
    std::fs::create_dir(&alice).unwrap();
    ok(&alice, &server.token, &["init", "."]);
    base::write(&alice);
    ok(&alice, &server.token, &["add", "."]);
    ok(&alice, &server.token, &["commit", "-m", "base"]);
    let baseline_git = root.path().join("baseline-git");
    ok(
        &alice,
        &server.token,
        &["export", baseline_git.to_str().unwrap()],
    );
    let url = format!("{}/git/repository", server.url);
    git(
        &baseline_git,
        &server.token,
        &[
            "push",
            "--atomic",
            &url,
            "refs/heads/main",
            "refs/notes/alt/meta",
        ],
    );
    let bob_git = root.path().join("bob-git");
    git(
        root.path(),
        &server.bob,
        &["clone", &url, bob_git.to_str().unwrap()],
    );
    git(
        &bob_git,
        &server.bob,
        &["fetch", "origin", "refs/notes/alt/meta:refs/notes/alt/meta"],
    );
    ok(&bob_git, &server.bob, &["import", bob.to_str().unwrap()]);
    ok(
        &alice,
        &server.token,
        &["workspace", "add", "work", aw.to_str().unwrap()],
    );
    ok(
        &bob,
        &server.bob,
        &["workspace", "add", "work", bw.to_str().unwrap()],
    );
    Clients {
        alice,
        bob,
        aw,
        bw,
        url,
    }
}

pub(super) struct Started {
    pub(super) profile: String,
    pub(super) definition: Value,
    pub(super) task: Value,
    pub(super) candidate: Value,
    pub(super) evidence: Value,
    pub(super) first_digest: String,
}

/// Alice creates the task, validates a first candidate and publishes the
/// evidence; publishing again commits nothing more.
pub(super) fn start(server: &Server, clients: &Clients, root: &Scene, scratch: &Scene) -> Started {
    let Clients { aw, bw, .. } = clients;
    let tools = json!([{"name":"bash","path":"/bin/bash","version_args":["--version"]}]);
    let environment = json!({"PATH":"/usr/bin:/bin"});
    let runner = value(
        scratch.path(),
        &server.token,
        &[
            "runner",
            "probe",
            "--bindings",
            &tools.to_string(),
            "--environment",
            &environment.to_string(),
            "--json",
        ],
    );
    let definition = json!({"purpose":"continue across two clients","authority":"owner","allowed_paths":["source.txt"],"auxiliary":[],"exclusions":[],"validation":{"commands":[["bash","gate.sh"]],"cwd":".","environment":{"values":environment,"complete":true},"tools":runner["tools"],"external":[],"validation":{"outputs":[]}}});
    let task = value(
        aw,
        &server.token,
        &[
            "task",
            "create",
            "--definition",
            &definition.to_string(),
            "--target",
            "refs/heads/main",
            "--json",
        ],
    );
    let task_id = string(&task, "task_id");
    std::fs::write(aw.join("source.txt"), "first-client\n").unwrap();
    ok(aw, &server.token, &["add", "source.txt"]);
    let candidate = value(
        aw,
        &server.token,
        &["candidate", "create", task_id, "--json"],
    );
    let profile = json!({"kind":"local","scratch":scratch.path(),"tools":tools,"timeout_ms":5000})
        .to_string();
    let evidence = value(
        aw,
        &server.token,
        &[
            "evidence",
            "run",
            string(&candidate, "candidate_id"),
            "--profile",
            &profile,
            "--json",
        ],
    );
    assert_eq!(evidence["validity"]["eligible"], true);
    connect(aw, server, &server.token, "origin");
    connect(bw, server, &server.bob, "origin");
    let plan = json!({"selection":{"roots":[{"kind":"evidence","id":evidence["evidence_id"]}],"companions":[{"kind":"task-baseline","id":task["baseline_id"]}],"omissions":[],"attestations":[]},"refs":[]});
    let first = preview(
        aw,
        &server.token,
        "origin",
        &plan,
        &root.path().join("first-plan.json"),
    );
    let first_id = string(&first, "publication_id");
    let first_digest = string(&first, "request_digest");
    let published = value(
        aw,
        &server.token,
        &["task", "remote", "publish", first_id, "--json"],
    );
    assert_eq!(published["state"], "committed");
    let counts = server.counts();
    assert_eq!(
        value(
            aw,
            &server.token,
            &["task", "remote", "publish", first_id, "--json"]
        )["receipt"],
        published["receipt"]
    );
    assert_eq!(server.counts(), counts);
    Started {
        first_digest: first_digest.to_owned(),
        profile,
        definition,
        task,
        candidate,
        evidence,
    }
}

pub(super) struct Continued {
    pub(super) continued: Value,
    pub(super) current: Value,
    pub(super) original_record: Vec<u8>,
}

/// Bob receives the evidence without running anything, adopts the original
/// task record unchanged, and continues it with a validated candidate.
pub(super) fn continue_on_second_client(
    server: &Server,
    clients: &Clients,
    started: &Started,
) -> Continued {
    let Clients { alice, bob, bw, .. } = clients;
    let Started {
        profile,
        task,
        candidate,
        evidence,
        ..
    } = started;
    let task_id = string(task, "task_id");
    let first_digest = started.first_digest.as_str();
    let original_request = task["task"]["creator_request"].as_str().unwrap();
    let received = value(
        bw,
        &server.bob,
        &[
            "task",
            "remote",
            "receive",
            "origin",
            "--kind",
            "evidence",
            "--id",
            string(evidence, "evidence_id"),
            "--publication",
            first_digest,
            "--json",
        ],
    );
    assert_eq!(received["execution"], "none");
    assert!(!bob.join(".alt/requests").join(original_request).exists());
    let before_adopt = run(bw, &server.bob, &["candidate", "create", task_id, "--json"]);
    assert!(!before_adopt.status.success());
    value(
        bw,
        &server.bob,
        &[
            "task",
            "remote",
            "adopt",
            task_id,
            "--publication",
            first_digest,
            "--json",
        ],
    );
    let original_record = std::fs::read(
        alice
            .join(".alt/task-data/records/task")
            .join(format!("{task_id}.json")),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(
            bob.join(".alt/task-data/records/task")
                .join(format!("{task_id}.json"))
        )
        .unwrap(),
        original_record
    );
    std::fs::write(bw.join("source.txt"), "second-client\n").unwrap();
    ok(bw, &server.bob, &["add", "source.txt"]);
    let continued = value(
        bw,
        &server.bob,
        &[
            "candidate",
            "create",
            task_id,
            "--parent",
            string(candidate, "candidate_id"),
            "--json",
        ],
    );
    let current = value(
        bw,
        &server.bob,
        &[
            "evidence",
            "run",
            string(&continued, "candidate_id"),
            "--profile",
            profile,
            "--json",
        ],
    );
    assert_eq!(current["validity"]["eligible"], true);
    Continued {
        continued,
        current,
        original_record,
    }
}

pub(super) struct Integrated {
    pub(super) attestation: Value,
    pub(super) reviewed: Value,
    pub(super) integrated: Value,
    pub(super) export: PathBuf,
    pub(super) delivered: Value,
}

/// Bob attests the evidence under a trusted collector, reviews, integrates
/// and exports the change to Git.
pub(super) fn review_and_export(
    server: &mut Server,
    clients: &Clients,
    continued: &Continued,
    root: &Scene,
) -> Integrated {
    use std::os::unix::fs::PermissionsExt;
    let Clients { bob, bw, .. } = clients;
    let Continued { current, .. } = continued;
    let continued = &continued.continued;
    let keyfile = root.path().join("collector.key");
    std::fs::write(&keyfile, [9u8; 32]).unwrap();
    std::fs::set_permissions(&keyfile, std::fs::Permissions::from_mode(0o600)).unwrap();
    let attestation = value(
        bw,
        &server.bob,
        &[
            "task",
            "remote",
            "attest",
            string(current, "evidence_id"),
            "--key-file",
            keyfile.to_str().unwrap(),
            "--json",
        ],
    );
    server
        .store
        .set_collector_policy(
            &server.admin,
            "repository",
            &alt_task_service::CollectorPolicy {
                keys: BTreeMap::from([(
                    string(&attestation["attestation"], "signing_key_id").into(),
                    alt_task_service::TrustedCollector {
                        public_key_hex: string(&attestation, "public_key").into(),
                        runners: BTreeSet::from([string(&current["evidence"], "runner").into()]),
                        expires_unix_ms: future(),
                    },
                )]),
            },
        )
        .unwrap();
    let reviewed = value(
        bw,
        &server.bob,
        &[
            "task",
            "review",
            string(continued, "candidate_id"),
            "--evidence",
            string(current, "evidence_id"),
            "--reviewer",
            "bob",
            "--reason",
            "inspected complete second-client change",
            "-m",
            "fix: continue original task",
            "--json",
        ],
    );
    ok(bob, &server.bob, &["switch", "-c", "hold"]);
    let integrated = value(
        bw,
        &server.bob,
        &[
            "task",
            "integrate",
            string(&reviewed, "review_id"),
            "--json",
        ],
    );
    let export = root.path().join("delivery");
    let delivered = value(
        bw,
        &server.bob,
        &[
            "task",
            "export",
            string(&integrated, "integration_id"),
            export.to_str().unwrap(),
            "--git",
            "/usr/bin/git",
            "--json",
        ],
    );
    assert_eq!(
        git(&export, &server.bob, &["show", "main:source.txt"]),
        b"second-client\n"
    );
    Integrated {
        attestation,
        reviewed,
        integrated,
        export,
        delivered,
    }
}
