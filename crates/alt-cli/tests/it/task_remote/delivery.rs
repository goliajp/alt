//! The second half of one task carried across two clients: the delivery is
//! proposed, inspected and approved in the browser and by a reviewer,
//! published, received back by alice, and still received after recovery.
use super::handover::{Clients, Continued, Integrated, Started};
use super::*;
use crate::scene::Scene;

pub(super) struct Proposed {
    pub(super) final_id: String,
    pub(super) final_digest: String,
    pub(super) cookie: String,
}

/// Bob prepares the final publication; the browser review shows it the
/// same while leased, refuses a stale approval and accepts the current one.
pub(super) fn propose_and_approve_in_browser(
    server: &Server,
    clients: &Clients,
    started: &Started,
    continued: &Continued,
    integrated: &Integrated,
    root: &Scene,
) -> Proposed {
    let Clients { bw, .. } = clients;
    let task_id = string(&started.task, "task_id");
    let continued = &continued.continued;
    let Integrated {
        attestation,
        delivered,
        ..
    } = integrated;
    let integrated = &integrated.integrated;
    let integration = &integrated["integration"];
    let final_plan = json!({"selection":{"roots":[{"kind":"delivery","id":delivered["delivery_id"]}],"companions":[],"omissions":[],"attestations":[attestation["attestation"]]},"refs":[{"name":integration["target"],"expected":integration["before"],"new":integration["commit"],"force":false},{"name":"refs/notes/alt/meta","expected":integration["notes_before"],"new":integration["notes_after"],"force":false}]});
    let final_preview = preview(
        bw,
        &server.bob,
        "origin",
        &final_plan,
        &root.path().join("final-plan.json"),
    );
    let final_id = string(&final_preview, "publication_id");
    let final_digest = string(&final_preview, "request_digest");
    assert_eq!(
        value(
            bw,
            &server.bob,
            &[
                "task",
                "remote",
                "publish",
                final_id,
                "--prepare-only",
                "--json"
            ]
        )["state"],
        "ready"
    );
    let web_base = format!("/web/repositories/repository/epochs/1/requests/bob/{final_id}");
    let (cookie, browser_session) = browser_login(server);
    let (status, browser_review) =
        browser_json(server, &format!("{web_base}/review"), &cookie, None, None);
    assert_eq!(status, 200, "{browser_review}");
    assert_eq!(browser_review["candidate_id"], continued["candidate_id"]);
    assert_eq!(browser_review["historical_reviewer"], "bob");
    assert_eq!(browser_review["eligible"], true, "{browser_review}");
    assert!(
        browser_review["changes"][0]["patch"]
            .as_str()
            .unwrap()
            .contains("+second-client")
    );
    // beside the two whole versions, what changed between them
    let compared = &browser_review["changes"][0]["compared"];
    assert!(browser_review["changes"][0]["uncompared"].is_null());
    assert!(compared["additions"].as_u64().unwrap() > 0, "{compared}");
    assert!(
        compared["hunks"].to_string().contains("+second-client"),
        "{compared}"
    );
    assert_eq!(browser_review["evidence"][0]["accepted"], true);
    // the page is read while the request is leased to a worker, and takes no
    // lease of its own: it is the same then, and the lease is as it was
    let leased = |until: &str| {
        let lease =
            format!("UPDATE alt_requests SET worker_lease_until={until} WHERE request_id=$1");
        let mut config: alt_pg::Config = server.admin_dsn.parse().unwrap();
        config.set_dbname(&server.database);
        let mut client = config.connect().unwrap();
        assert_eq!(client.execute(&lease, &[&final_id]).unwrap(), 1);
    };
    leased("floor(extract(epoch FROM clock_timestamp())*1000)::bigint+60000");
    let (status, while_leased) =
        browser_json(server, &format!("{web_base}/review"), &cookie, None, None);
    assert_eq!(status, 200, "{while_leased}");
    assert_eq!(while_leased["candidate_id"], browser_review["candidate_id"]);
    assert_eq!(while_leased["eligible"], true, "{while_leased}");
    leased("0");
    let mut stale = browser_review["inspected"].clone();
    stale["request_digest"] = json!("0".repeat(64));
    assert_eq!(
        browser_json(
            server,
            &format!("{web_base}/approve"),
            &cookie,
            browser_session["csrf"].as_str(),
            Some(json!({"integration_id":integrated["integration_id"],"inspected":stale}))
        )
        .0,
        409
    );
    // Optional real-browser acceptance consumes this same live task and service.
    if let Some(script) = std::env::var_os("ALT_WORKBENCH_ACCEPTANCE") {
        let result = Command::new("node")
            .arg(script)
            .env("ALT_BROWSER_ORIGIN", &server.url)
            .env("ALT_BROWSER_REVIEW", &web_base)
            .env("ALT_BROWSER_TASK", task_id)
            .status()
            .unwrap();
        assert!(result.success(), "real workbench acceptance failed");
    }
    assert_eq!(browser_json(server, &format!("{web_base}/approve"), &cookie, browser_session["csrf"].as_str(), Some(json!({"integration_id":integrated["integration_id"],"inspected":browser_review["inspected"]}))).0, 200);
    Proposed {
        final_id: final_id.to_owned(),
        final_digest: final_digest.to_owned(),
        cookie,
    }
}

/// A reviewer inspects and approves the request, bob publishes it, and the
/// task and delivery records show in the browser.
pub(super) fn approve_and_publish(
    server: &Server,
    clients: &Clients,
    started: &Started,
    integrated: &Integrated,
    proposed: &Proposed,
) {
    let Clients { aw, bw, .. } = clients;
    let task_id = string(&started.task, "task_id");
    let Integrated {
        reviewed,
        delivered,
        ..
    } = integrated;
    let integrated = &integrated.integrated;
    let final_id = proposed.final_id.as_str();
    let final_digest = proposed.final_digest.as_str();
    let cookie = &proposed.cookie;
    connect(aw, server, &server.reviewer, "reviewer");
    let inspected = value(
        aw,
        &server.reviewer,
        &[
            "task",
            "remote",
            "review",
            "reviewer",
            "--actor",
            "bob",
            "--request",
            final_id,
            "--json",
        ],
    );
    assert_eq!(inspected["request_digest"], final_digest);
    assert_eq!(inspected["reviews"][0]["review_id"], reviewed["review_id"]);
    assert_eq!(
        inspected["reviews"][0]["changes"]["changes"][0]["after"]["utf8"],
        "second-client\n"
    );
    value(
        aw,
        &server.reviewer,
        &[
            "task",
            "remote",
            "approve",
            "reviewer",
            "--actor",
            "bob",
            "--request",
            final_id,
            "--integration",
            string(integrated, "integration_id"),
            "--digest",
            final_digest,
            "--json",
        ],
    );
    let committed = value(
        bw,
        &server.bob,
        &["task", "remote", "publish", final_id, "--json"],
    );
    assert_eq!(committed["state"], "committed");
    assert_eq!(
        value(
            bw,
            &server.bob,
            &["task", "remote", "status", final_id, "--json"]
        )["observation"]["result"]["receipt"],
        committed["receipt"]
    );
    let (status, task_page) = browser_json(
        server,
        &format!("/web/repositories/repository/records/task/{task_id}"),
        cookie,
        None,
        None,
    );
    assert_eq!(status, 200, "{task_page}");
    assert_eq!(task_page["summary"]["id"], task_id);
    assert!(
        task_page["attachments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "original-record.json")
    );
    let (status, deliveries) = browser_json(
        server,
        "/web/repositories/repository/records/delivery",
        cookie,
        None,
        None,
    );
    assert_eq!(status, 200, "{deliveries}");
    assert_eq!(deliveries["items"][0]["id"], delivered["delivery_id"]);
}

/// The published history clones as exported; alice receives the delivery
/// without it touching her work or replaying bob's request, and the task's
/// original record is unchanged.
pub(super) fn verify_delivery(
    server: &mut Server,
    clients: &Clients,
    started: &Started,
    continued: &Continued,
    integrated: &Integrated,
    proposed: &Proposed,
    root: &Scene,
) {
    let Clients {
        alice,
        bob,
        aw,
        url,
        ..
    } = clients;
    let task_id = string(&started.task, "task_id");
    let definition = &started.definition;
    let original_record = &continued.original_record;
    let Integrated {
        export, delivered, ..
    } = integrated;
    let integration = &integrated.integrated["integration"];
    let final_digest = proposed.final_digest.as_str();
    let final_git = root.path().join("final-git");
    git(
        root.path(),
        &server.token,
        &["clone", url, final_git.to_str().unwrap()],
    );
    assert_eq!(
        git(&final_git, &server.token, &["rev-parse", "HEAD"]),
        git(export, &server.token, &["rev-parse", "main"])
    );
    assert_eq!(
        git(&final_git, &server.token, &["show", "HEAD:source.txt"]),
        b"second-client\n"
    );
    value(
        aw,
        &server.token,
        &[
            "task",
            "remote",
            "receive",
            "origin",
            "--kind",
            "delivery",
            "--id",
            string(delivered, "delivery_id"),
            "--publication",
            final_digest,
            "--json",
        ],
    );
    assert_eq!(
        std::fs::read(aw.join("source.txt")).unwrap(),
        b"first-client\n"
    );
    let b_request = string(integration, "creator_request");
    assert!(!alice.join(".alt/requests").join(b_request).exists());
    assert_eq!(
        value(aw, &server.token, &["task", "show", task_id, "--json"])["state"],
        "integrated"
    );
    assert_eq!(
        &std::fs::read(
            bob.join(".alt/task-data/records/task")
                .join(format!("{task_id}.json"))
        )
        .unwrap(),
        original_record
    );
    changes::inspect_delivery(
        server,
        aw,
        "origin",
        string(delivered, "delivery_id"),
        definition,
        alice,
    );
}

/// A recovery transaction revokes credentials and advances the current scope;
/// the original signed publication remains historical evidence of epoch 1.
pub(super) fn recover(
    server: &mut Server,
    started: &Started,
    integrated: &Integrated,
    proposed: &Proposed,
    root: &Scene,
) {
    let task_id = string(&started.task, "task_id");
    let delivered = &integrated.delivered;
    let final_digest = proposed.final_digest.as_str();
    server.activate_recovery(10);
    assert!(server.store.authenticate(&server.token).is_err());
    let (fresh_cookie, _) = browser_login(server);
    let fresh_token = fresh_cookie.split_once('=').unwrap().1;
    let recovered = root.path().join("recovered-client");
    std::fs::create_dir(&recovered).unwrap();
    ok(&recovered, fresh_token, &["init", "."]);
    connect(&recovered, server, fresh_token, "restored");
    value(
        &recovered,
        fresh_token,
        &[
            "task",
            "remote",
            "receive",
            "restored",
            "--kind",
            "delivery",
            "--id",
            string(delivered, "delivery_id"),
            "--publication",
            final_digest,
            "--json",
        ],
    );
    assert_eq!(
        value(
            &recovered,
            fresh_token,
            &["task", "show", task_id, "--json"]
        )["state"],
        "integrated",
    );
}
