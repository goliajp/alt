//! A received task adopted in a workspace whose HEAD is detached is adopted
//! as in one on a branch apart from the target; one on the target is
//! refused.
use super::interrupted::{clients, created, published};
use super::*;

#[test]
#[ignore = "requires Linux x86_64/ext4, isolated PostgreSQL and Git; exercised by closing gate"]
fn a_task_is_adopted_on_a_detached_head_as_on_a_branch_apart() {
    let server = Server::new();
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = crate::scene::Scene::new_in(env!("CARGO_TARGET_TMPDIR"));
    let scratch = crate::scene::Scene::new();
    let (bob, aw) = clients(&server, root.path());
    let task = created(&server, &aw, scratch.path());
    let id = string(&task, "task_id");
    let publication = published(&server, &aw, root.path(), &task);
    let token = &server.bob;
    // bob's own tree leaves the target, for a workspace to be on it
    ok(&bob, token, &["switch", "-c", "elsewhere"]);
    let mut adopted = Vec::new();
    for (index, (name, rest)) in [
        ("apart", &[][..]),
        ("detached", &["--detach"]),
        ("on-target", &["main"]),
    ]
    .into_iter()
    .enumerate()
    {
        let work = root.path().join(name);
        let mut add = vec!["workspace", "add", name, work.to_str().unwrap()];
        add.extend(rest);
        ok(&bob, token, &add);
        if index == 0 {
            connect(&work, &server, token, "origin");
        }
        let receive = [
            "task",
            "remote",
            "receive",
            "origin",
            "--kind",
            "task",
            "--id",
            id,
            "--publication",
            &publication,
            "--json",
        ];
        value(&work, token, &receive);
        let adopt = [
            "task",
            "remote",
            "adopt",
            id,
            "--publication",
            &publication,
            "--json",
        ];
        adopted.push(run(&work, token, &adopt));
    }
    let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
    let keys = |o: &Output| {
        let made: Value = alt_json::from_slice(&o.stdout).unwrap();
        made.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    let [apart, detached, on_target] = &adopted[..] else {
        unreachable!()
    };
    assert!(apart.status.success(), "{}", said(apart));
    assert!(detached.status.success(), "{}", said(detached));
    assert_eq!(keys(detached), keys(apart));
    assert!(
        said(on_target).contains("task workspace branch must be separate from integration targets"),
        "{}",
        said(on_target)
    );
    assert!(!on_target.status.success());
}
