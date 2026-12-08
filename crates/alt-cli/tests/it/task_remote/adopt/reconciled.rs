//! What an interrupted adoption leaves let through and refused, and its
//! explicit reauthorization under a new request.
use super::interrupted::{Adoption, Pending, Phase, paused};
use super::*;

/// Killed there, the original request is still pending, and neither a
/// candidate nor an ordinary adoption is let through.
pub(super) fn blocked(a: &Adoption, phase: &Phase, pending: &Pending) {
    let Phase { name, work, .. } = phase;
    assert!(!pending.old_files.contains_key("completed.json"));
    assert_eq!(
        pending.old_files.contains_key("response.bin"),
        *name == "response"
    );
    assert!(!candidate(a, work).status.success());
    let ordinary = run(
        work,
        &a.server.bob,
        &[
            "task",
            "remote",
            "adopt",
            a.id,
            "--publication",
            a.publication,
            "--json",
        ],
    );
    assert!(!ordinary.status.success());
    assert!(String::from_utf8_lossy(&ordinary.stderr).contains("already has an adoption record"));
    println!("CONFIRMED {name}: actual CLI killed; original pending and ordinary adoption blocked");
}

/// The arguments of an adoption that reconciles `request`, with `then`
/// before the last.
fn reconciling(a: &Adoption, request: &str, then: &[&str]) -> Vec<String> {
    let mut args = vec![
        "task",
        "remote",
        "adopt",
        a.id,
        "--publication",
        a.publication,
        "--reconcile-request",
        request,
    ];
    args.extend_from_slice(then);
    args.push("--json");
    args.into_iter().map(str::to_owned).collect()
}

/// Bob's attempt to create a candidate of the task in `work`.
fn candidate(a: &Adoption, work: &Path) -> Output {
    run(
        work,
        &a.server.bob,
        &["candidate", "create", a.id, "--json"],
    )
}

/// Reconciling a request other than the original is refused, and so is
/// reconciling the original while its lock is held; neither changes the
/// marker or the files of the request.
pub(super) fn refused(a: &Adoption, phase: &Phase, pending: &Pending) {
    let Phase {
        name,
        index,
        work,
        marker,
        ..
    } = phase;
    let wrong = format!("{:032x}", 300 + index);
    let wrong_args = reconciling(a, &wrong, &[]);
    let wrong_result = refusal_with_deadline(
        work,
        &a.server.bob,
        &wrong_args.iter().map(String::as_str).collect::<Vec<_>>(),
        &a.root.join(format!("{name}-wrong.log")),
    );
    assert!(
        wrong_result.contains("exact original request"),
        "{wrong_result}"
    );
    let active = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(pending.request.join("lock"))
        .unwrap();
    alt_os::sys::flock(&active, alt_os::sys::LOCK_EX | alt_os::sys::LOCK_NB).unwrap();
    let active_args = reconciling(a, &pending.old, &[]);
    let active_result = refusal_with_deadline(
        work,
        &a.server.bob,
        &active_args.iter().map(String::as_str).collect::<Vec<_>>(),
        &a.root.join(format!("{name}-active.log")),
    );
    assert!(
        active_result.contains("original request is still running"),
        "{active_result}"
    );
    drop(active);
    assert_eq!(std::fs::read(marker).unwrap(), pending.previous);
    assert_eq!(snapshot(&pending.request), pending.old_files);
}

/// A reconciliation of the original request, itself killed once its
/// response is written: its request is the one pending from then on.
pub(super) fn reconciliation_interrupted(a: &Adoption, phase: &Phase, pending: &mut Pending) {
    let Phase {
        index,
        work,
        marker,
        ..
    } = phase;
    let interrupted = format!("{:032x}", 400 + index);
    let next_request = a.bob.join(".alt/requests").join(&interrupted);
    let next_log = a.root.join("reconciliation-response.log");
    let args = reconciling(a, &pending.old, &["--request-id", &interrupted]);
    let (response, completed) = (
        next_request.join("response.bin"),
        next_request.join("completed.json"),
    );
    let at: [&Path; 3] = [next_request.as_path(), &response, &completed];
    let log = std::fs::File::create(&next_log).unwrap();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let command = paused(a, work, &args, at, log);
    interrupt_at_boundary(command, "reconciliation response", &next_log);
    pending.old = interrupted;
    pending.request = next_request;
    pending.previous = std::fs::read(marker).unwrap();
    pending.old_files = snapshot(&pending.request);
    assert!(pending.old_files.contains_key("response.bin"));
    assert!(!pending.old_files.contains_key("completed.json"));
    assert!(!candidate(a, work).status.success());
    assert_eq!(
        alt_json::from_slice::<Value>(&pending.previous).unwrap()["version"],
        2
    );
    println!("CONFIRMED reconciliation: actual second CLI killed before whole-command completion");
}

/// The pending request reconciled under a new one: the adoption names
/// what it supersedes, and the history keeps each marker it replaced and
/// leaves the files of each request as they were. The digest of the
/// marker superseded.
pub(super) fn reauthorized(
    a: &Adoption,
    phase: &Phase,
    pending: &Pending,
    first: &Pending,
) -> String {
    let Phase {
        work, parent, new, ..
    } = phase;
    let result = value(
        work,
        &a.server.bob,
        &[
            "task",
            "remote",
            "adopt",
            a.id,
            "--publication",
            a.publication,
            "--reconcile-request",
            &pending.old,
            "--request-id",
            new,
            "--json",
        ],
    );
    assert_eq!(result["adopted_task_id"], a.id);
    assert_eq!(result["supersedes"]["request"], pending.old);
    let digest = alt_hash::blake3::hash(&pending.previous)
        .to_hex()
        .to_string();
    assert_eq!(result["supersedes"]["digest"], digest);
    assert_eq!(
        std::fs::read(parent.join("history").join(format!("{digest}.json"))).unwrap(),
        pending.previous
    );
    assert_eq!(
        snapshot(&pending.request),
        pending.old_files,
        "old intent/response must remain unchanged"
    );
    assert_eq!(snapshot(&first.request), first.old_files);
    let first_digest = alt_hash::blake3::hash(&first.previous).to_hex().to_string();
    assert_eq!(
        std::fs::read(parent.join("history").join(format!("{first_digest}.json"))).unwrap(),
        first.previous
    );
    digest
}

/// A candidate is refused while the history of the marker superseded is
/// damaged, and let through once it is whole; the new request is not
/// reconciled again, and the source record stays the remote one.
pub(super) fn history_kept(
    a: &Adoption,
    phase: &Phase,
    pending: &Pending,
    digest: &str,
    task: &Value,
) {
    let Phase {
        name,
        work,
        parent,
        new,
        ..
    } = phase;
    let history = parent.join("history").join(format!("{digest}.json"));
    let mut corrupt = pending.previous.clone();
    corrupt.push(b' ');
    std::fs::write(&history, &corrupt).unwrap();
    assert!(!candidate(a, work).status.success());
    std::fs::write(&history, &pending.previous).unwrap();
    value(
        work,
        &a.server.bob,
        &["candidate", "create", a.id, "--json"],
    );
    let again = reconciling(a, new, &[]);
    let again: Vec<&str> = again.iter().map(String::as_str).collect();
    assert!(!run(work, &a.server.bob, &again).status.success());
    // A source record is still the original remote record, not a fabricated
    // successful creation request in this repository.
    let creator = task["task"]["creator_request"].as_str().unwrap();
    assert!(!a.bob.join(".alt/requests").join(creator).exists());
    println!("PASS {name}: new explicit authorization with original history retained");
}
