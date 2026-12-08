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

#[test]
fn a_meta_older_than_the_process_it_names_leaves_that_process_alone() {
    let scene = Scene::new();
    let mut other = sleeper();
    let alt_dir = scene.path().join("r/.alt");
    std::fs::create_dir_all(&alt_dir).unwrap();
    let meta = alt_dir.join("daemon.meta");
    std::fs::write(&meta, format!("{}\n", other.id())).unwrap();
    // the meta of a daemon that left before this number was given again
    let written = std::time::SystemTime::now() - Duration::from_secs(10);
    let file = std::fs::File::options().write(true).open(&meta).unwrap();
    file.set_modified(written).unwrap();
    drop(scene);
    assert!(other.try_wait().unwrap().is_none());
}

#[test]
fn a_meta_written_after_the_process_it_names_began_ends_that_process() {
    let scene = Scene::new();
    let mut noted = sleeper();
    // long enough that the process plainly began before the meta
    std::thread::sleep(Duration::from_secs(3));
    let alt_dir = scene.path().join("r/.alt");
    std::fs::create_dir_all(&alt_dir).unwrap();
    std::fs::write(alt_dir.join("daemon.meta"), format!("{}\n", noted.id())).unwrap();
    drop(scene);
    assert!(!noted.wait().unwrap().success());
}

#[test]
fn an_elapsed_time_is_read_in_each_form_ps_writes() {
    use crate::scene::seconds;
    assert_eq!(seconds("00:07"), Some(7));
    assert_eq!(seconds("05:03"), Some(303));
    assert_eq!(seconds("01:00:00"), Some(3600));
    assert_eq!(
        seconds("2-03:04:05"),
        Some(((2 * 24 + 3) * 60 + 4) * 60 + 5)
    );
    assert_eq!(seconds(""), None);
    assert_eq!(seconds("7"), None);
}
