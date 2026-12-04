//! The task alice publishes and bob receives, and bob's adoption of it
//! killed at a durable boundary.
use super::*;

/// What each phase works with: bob's repository, the task alice published
/// and the library that stops a command at a durable boundary.
pub(super) struct Adoption<'a> {
    pub(super) server: &'a Server,
    pub(super) root: &'a Path,
    pub(super) bob: &'a Path,
    pub(super) id: &'a str,
    pub(super) publication: &'a str,
    pub(super) library: &'a Path,
}

/// One phase: the workspace bob adopts the task in, where its adoption
/// marker is, and the request that authorizes it anew.
pub(super) struct Phase<'a> {
    pub(super) name: &'a str,
    pub(super) index: usize,
    pub(super) work: PathBuf,
    pub(super) parent: PathBuf,
    pub(super) marker: PathBuf,
    pub(super) new: String,
}

/// The request whose adoption was interrupted, and the marker and request
/// files it left.
#[derive(Clone)]
pub(super) struct Pending {
    pub(super) old: String,
    pub(super) request: PathBuf,
    pub(super) previous: Vec<u8>,
    pub(super) old_files: BTreeMap<String, Vec<u8>>,
}

/// Alice's repository pushed to the service, bob's imported from a clone of
/// it, and a workspace of alice's: bob's repository and that workspace.
pub(super) fn clients(server: &Server, root: &Path) -> (PathBuf, PathBuf) {
    let alice = root.join("alice");
    let bob = root.join("bob");
    let aw = root.join("alice-work");
    std::fs::create_dir(&alice).unwrap();
    ok(&alice, &server.token, &["init", "."]);
    std::fs::write(alice.join("source.txt"), "base\n").unwrap();
    std::fs::write(alice.join("gate.sh"), "test -s source.txt\n").unwrap();
    ok(&alice, &server.token, &["add", "."]);
    ok(&alice, &server.token, &["commit", "-m", "base"]);
    let base = root.join("baseline-git");
    ok(&alice, &server.token, &["export", base.to_str().unwrap()]);
    let url = format!("{}/git/repository", server.url);
    git(
        &base,
        &server.token,
        &[
            "push",
            "--atomic",
            &url,
            "refs/heads/main",
            "refs/notes/alt/meta",
        ],
    );
    let bob_git = root.join("bob-git");
    git(
        root,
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
    (bob, aw)
}

/// The task alice creates in her workspace `aw`, validated by the tools a
/// runner finds from `scratch`.
pub(super) fn created(server: &Server, aw: &Path, scratch: &Path) -> Value {
    let tools = json!([{"name":"bash","path":"/bin/bash","version_args":["--version"]}]);
    let environment = json!({"PATH":"/usr/bin:/bin"});
    let runner = value(
        scratch,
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
    let definition = json!({"purpose":"resume an interrupted explicit adoption","authority":"owner","allowed_paths":["source.txt"],"auxiliary":[],"exclusions":[],"validation":{"commands":[["bash","gate.sh"]],"cwd":".","environment":{"values":environment,"complete":true},"tools":runner["tools"],"external":[],"validation":{"outputs":[]}}});
    value(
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
    )
}

/// Alice publishes `task` to the service: the digest of the request.
pub(super) fn published(server: &Server, aw: &Path, root: &Path, task: &Value) -> String {
    let id = string(task, "task_id");
    connect(aw, server, &server.token, "origin");
    let plan = json!({"selection":{"roots":[{"kind":"task","id":id}],"companions":[{"kind":"task-baseline","id":task["baseline_id"]}],"omissions":[],"attestations":[]},"refs":[]});
    let planned = preview(aw, &server.token, "origin", &plan, &root.join("plan.json"));
    let publication = string(&planned, "request_digest").to_owned();
    value(
        aw,
        &server.token,
        &[
            "task",
            "remote",
            "publish",
            string(&planned, "publication_id"),
            "--json",
        ],
    );
    publication
}

/// Bob's workspace of the phase `name`, in which he has received the task.
pub(super) fn received(a: &Adoption, name: &str, index: usize) -> PathBuf {
    let work = a.root.join(name);
    ok(
        a.bob,
        &a.server.bob,
        &["workspace", "add", name, work.to_str().unwrap()],
    );
    if index == 0 {
        connect(&work, a.server, &a.server.bob, "origin");
    }
    value(
        &work,
        &a.server.bob,
        &[
            "task",
            "remote",
            "receive",
            "origin",
            "--kind",
            "task",
            "--id",
            a.id,
            "--publication",
            a.publication,
            "--json",
        ],
    );
    work
}

/// Bob's adoption in `work` with `args`, stopped by the library once it
/// has synced `directory` with `present` there and `absent` not, and
/// saying what it says to `log`.
pub(super) fn paused(
    a: &Adoption,
    work: &Path,
    args: &[&str],
    [directory, present, absent]: [&Path; 3],
    log: std::fs::File,
) -> Command {
    let mut command = crate::alt_command();
    command
        .current_dir(work)
        .args(args)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_SERVER_TOKEN", &a.server.bob)
        .env("USER", "remote-test")
        .env("GIT_AUTHOR_NAME", "remote-test")
        .env("GIT_AUTHOR_EMAIL", "remote@test")
        .env_remove("ALT_PROTECTED_OVERRIDE")
        .env("LD_PRELOAD", a.library)
        .env("ALT_ADOPT_PAUSE_DIRECTORY", directory)
        .env("ALT_ADOPT_PAUSE_PRESENT", present)
        .env("ALT_ADOPT_PAUSE_ABSENT", absent)
        .stdout(Stdio::null())
        .stderr(Stdio::from(log));
    command
}

/// Bob receives the task in the workspace of the phase `name` and adopts
/// it, and the command is killed where it stops: once the marker is
/// written, or the response.
pub(super) fn interrupted<'a>(a: &Adoption, name: &'a str, index: usize) -> (Phase<'a>, Pending) {
    let work = received(a, name, index);
    let old = format!("{:032x}", 100 + index);
    let new = format!("{:032x}", 200 + index);
    let request = a.bob.join(".alt/requests").join(&old);
    let parent = a
        .bob
        .join(".alt/workspaces")
        .join(name)
        .join("task-adoptions");
    let marker = parent.join(format!("{}.json", a.id));
    let (selected, present) = match name {
        "marker" => (parent.clone(), marker.clone()),
        _ => (request.clone(), request.join("response.bin")),
    };
    let log = a.root.join(format!("{name}.log"));
    let args = [
        "task",
        "remote",
        "adopt",
        a.id,
        "--publication",
        a.publication,
        "--request-id",
        old.as_str(),
        "--json",
    ];
    let completed = request.join("completed.json");
    let at: [&Path; 3] = [selected.as_path(), &present, &completed];
    let command = paused(a, &work, &args, at, std::fs::File::create(&log).unwrap());
    interrupt_at_boundary(command, name, &log);
    let previous = std::fs::read(&marker).unwrap();
    let old_files = snapshot(&request);
    let phase = Phase {
        name,
        index,
        work,
        parent,
        marker,
        new,
    };
    let pending = Pending {
        old,
        request,
        previous,
        old_files,
    };
    (phase, pending)
}
