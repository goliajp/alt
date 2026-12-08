use super::*;
use alt_os::process::Stdio;
use std::{path::PathBuf, time::Instant};

mod interrupted;
mod reconciled;

use interrupted::{Adoption, clients, created, interrupted, published};
use reconciled::{blocked, history_kept, reauthorized, reconciliation_interrupted, refused};

struct ChildGuard(alt_os::process::Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub(super) fn pause_library(root: &Path) -> std::path::PathBuf {
    let source = root.join("pause-fsync.c");
    let library = root.join("pause-fsync.so");
    std::fs::write(&source,r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static _Atomic int fired=0;
int fsync(int fd) {
    int (*original)(int)=dlsym(RTLD_NEXT,"fsync");
    int result=original(fd);
    const char *directory=getenv("ALT_ADOPT_PAUSE_DIRECTORY");
    const char *present=getenv("ALT_ADOPT_PAUSE_PRESENT");
    const char *absent=getenv("ALT_ADOPT_PAUSE_ABSENT");
    if(result==0 && directory && present && !atomic_load(&fired)) {
        char link[64],path[4096];
        snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
        ssize_t n=readlink(link,path,sizeof(path)-1);
        if(n>=0) {
            path[n]=0;
            if(!strcmp(path,directory) && access(present,F_OK)==0 && (!absent || access(absent,F_OK)!=0)
                && !atomic_exchange(&fired,1)) raise(SIGSTOP);
        }
    }
    return result;
}
"#).unwrap();
    let result = Command::new("cc")
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&library)
        .arg(&source)
        .arg("-ldl")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    library
}
pub(super) fn snapshot(path: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(path)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}
pub(super) fn interrupt_at_boundary(mut command: Command, phase: &str, log: &Path) {
    let mut child = ChildGuard(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state =
            std::fs::read_to_string(format!("/proc/{}/status", child.0.id())).unwrap_or_default();
        if state
            .lines()
            .any(|l| l.starts_with("State:") && l.split_whitespace().nth(1) == Some("T"))
        {
            break;
        }
        assert!(
            child.0.try_wait().unwrap().is_none() && Instant::now() < deadline,
            "{phase}: not at durable boundary: {}",
            std::fs::read_to_string(log).unwrap()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
}
fn refusal_with_deadline(work: &Path, token: &str, args: &[&str], log: &Path) -> String {
    let output = std::fs::File::create(log).unwrap();
    let mut child = ChildGuard(
        crate::alt_command()
            .current_dir(work)
            .args(args)
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_SERVER_TOKEN", token)
            .env("USER", "remote-test")
            .env("GIT_AUTHOR_NAME", "remote-test")
            .env("GIT_AUTHOR_EMAIL", "remote@test")
            .env_remove("ALT_PROTECTED_OVERRIDE")
            .stdout(Stdio::from(output.try_clone().unwrap()))
            .stderr(Stdio::from(output))
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            assert!(!status.success(), "expected refusal");
            return std::fs::read_to_string(log).unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "refusal blocked waiting for the original request"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
#[test]
#[ignore = "requires Linux x86_64/ext4, isolated PostgreSQL, Git and C compiler; kills only owned CLI processes at durable adoption boundaries"]
fn interrupted_received_task_adoption_can_be_explicitly_reauthorized() {
    let server = Server::new();
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = crate::scene::Scene::new_in(env!("CARGO_TARGET_TMPDIR"));
    let scratch = crate::scene::Scene::new_in(std::env::var_os("HOME").unwrap());
    let (bob, aw) = clients(&server, root.path());
    let task = created(&server, &aw, scratch.path());
    let id = string(&task, "task_id");
    let publication = published(&server, &aw, root.path(), &task);
    let library = pause_library(root.path());
    let adoption = Adoption {
        server: &server,
        root: root.path(),
        bob: &bob,
        id,
        publication: &publication,
        library: &library,
    };
    for (index, name) in ["marker", "response"].into_iter().enumerate() {
        let (phase, mut pending) = interrupted(&adoption, name, index);
        blocked(&adoption, &phase, &pending);
        refused(&adoption, &phase, &pending);
        let first = pending.clone();
        if name == "response" {
            reconciliation_interrupted(&adoption, &phase, &mut pending);
        }
        let digest = reauthorized(&adoption, &phase, &pending, &first);
        history_kept(&adoption, &phase, &pending, &digest, &task);
    }
}
