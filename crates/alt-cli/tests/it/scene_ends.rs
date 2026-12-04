//! A scene ends the processes noted in it by their numbers, and no
//! other: what a process runs is not looked at.

use alt_os::process::Command;
use std::time::Duration;

use alt_os::process::Exit;

use crate::scene::{Kept, Scene, sleeper};

#[test]
fn a_noted_process_is_ended_by_its_number_whatever_it_runs() {
    let scene = Scene::new();
    let mut noted = sleeper();
    scene.note(noted.id());
    let exit = Exit::watch(noted.id()).unwrap().unwrap();
    drop(scene);
    assert!(exit.wait(Duration::ZERO).unwrap());
    assert!(!noted.wait().unwrap().success());
}

#[test]
fn a_process_that_names_the_scene_and_is_not_noted_is_left_to_its_own_test() {
    let scene = Scene::new();
    let other = Command::new("sh")
        .args(["-c", "sleep 60; :", "sh"])
        .arg(scene.path())
        .spawn();
    let mut other = Kept(other.unwrap());
    drop(scene);
    assert!(other.try_wait().unwrap().is_none());
}

#[test]
fn a_meta_that_names_the_test_itself_leaves_it_running() {
    let scene = Scene::new();
    let alt_dir = scene.path().join("r/.alt");
    std::fs::create_dir_all(&alt_dir).unwrap();
    let meta = format!("{}\n", std::process::id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    drop(scene);
}
