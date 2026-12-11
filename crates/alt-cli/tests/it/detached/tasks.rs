//! A task made in a workspace whose HEAD is detached is made as in one on
//! a branch apart from the target; one on the target is refused.

use std::path::Path;
use std::process::Output;

use alt_json::{Value, json};

fn run(root: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(root)
        .args(args)
        .env("ALT_NO_DAEMON", "1")
        .env("USER", "runner-test")
        .env("GIT_AUTHOR_NAME", "runner-test")
        .env("GIT_AUTHOR_EMAIL", "runner@test")
        .env_remove("ALT_PROTECTED_OVERRIDE")
        .output()
        .unwrap()
}

fn ok(root: &Path, args: &[&str]) -> Value {
    let o = run(root, args);
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{args:?}: {said}");
    alt_json::from_slice(&o.stdout).unwrap_or(Value::Null)
}

/// What a made task is, but for the ids and refs that differ from one
/// workspace to another: the keys given, and of the task, the commit it
/// starts at, its spec and the target it expects.
fn shape(made: &Value) -> (Vec<String>, [String; 3]) {
    let keys = made.as_object().unwrap().keys().cloned().collect();
    let at = |pointer: &str| made.pointer(pointer).unwrap().to_string();
    let task = [
        at("/task/baseline/head"),
        at("/task/spec"),
        at("/task/target_expected"),
    ];
    (keys, task)
}

#[test]
fn a_task_is_made_on_a_detached_head_as_on_a_branch_apart() {
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    // on a disk task execution supports, outside every repository
    let dir = crate::scene::Scene::new_in(env!("CARGO_TARGET_TMPDIR"));
    let scratch = crate::scene::Scene::new();
    let main = dir.path().join("main");
    std::fs::create_dir(&main).unwrap();
    ok(&main, &["init", "."]);
    std::fs::write(main.join("source.txt"), "base\n").unwrap();
    std::fs::write(main.join("gate.sh"), "test -s source.txt\n").unwrap();
    ok(&main, &["add", "."]);
    ok(&main, &["commit", "-m", "base"]);
    let tools = json!([{"name":"bash","path":"/bin/bash","version_args":["--version"]}]);
    let environment = json!({"PATH":"/usr/bin:/bin"});
    let probe = [
        "runner",
        "probe",
        "--bindings",
        &tools.to_string(),
        "--environment",
        &environment.to_string(),
        "--json",
    ];
    let runner = ok(scratch.path(), &probe);
    let definition = json!({"purpose":"made where HEAD is","authority":"owner","allowed_paths":["source.txt"],"auxiliary":[],"exclusions":[],"validation":{"commands":[["bash","gate.sh"]],"cwd":".","environment":{"values":environment,"complete":true},"tools":runner["tools"],"external":[],"validation":{"outputs":[]}}}).to_string();
    let create = [
        "task",
        "create",
        "--definition",
        &definition,
        "--target",
        "refs/heads/main",
        "--json",
    ];
    let made = |name: &str, rest: &[&str]| {
        let tree = dir.path().join(name);
        let mut add = vec!["workspace", "add", name, tree.to_str().unwrap()];
        add.extend(rest);
        ok(&main, &add);
        (tree.clone(), run(&tree, &create))
    };
    let (_, apart) = made("apart", &[]);
    let (detached_tree, detached) = made("detached", &["--detach"]);
    let shown = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(apart.status.success(), "{}", shown(&apart));
    assert!(detached.status.success(), "{}", shown(&detached));
    let read = |o: &Output| alt_json::from_slice::<Value>(&o.stdout).unwrap();
    assert_eq!(shape(&read(&detached)), shape(&read(&apart)));
    // and HEAD is where it was: detached at the commit
    let head = run(&detached_tree, &["symbolic-ref", "-q", "HEAD"]);
    assert_eq!(head.status.code(), Some(1));

    // a workspace on the target itself is refused
    ok(&main, &["switch", "-c", "elsewhere"]);
    let (_, on_target) = made("on-target", &["main"]);
    assert_eq!(on_target.status.code(), Some(1));
    assert!(
        shown(&on_target)
            .contains("task workspace branch must be separate from its integration target"),
        "{}",
        shown(&on_target)
    );
}
