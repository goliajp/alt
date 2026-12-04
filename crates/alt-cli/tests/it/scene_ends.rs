//! A scene ends the processes noted in it by their numbers, and no
//! other: what a process runs is not looked at.

use std::process::Command;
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
