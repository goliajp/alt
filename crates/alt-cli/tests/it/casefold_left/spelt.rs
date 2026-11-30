//! The two names that are one file to the file system these tests run
//! on. A test is written of `a` and `A`, and run of each pair of names
//! and in each place where the pair is one: names that differ in case
//! where case is folded, and a name composed and decomposed there and
//! where case is told apart and the two forms are one name all the same.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Output;

const COMPOSED: &str = "caf\u{e9}";
const DECOMPOSED: &str = "cafe\u{301}";

thread_local! {
    /// the names `a` and `A` stand for, and the place stores are made in
    static NOW: RefCell<Option<((&'static str, &'static str), PathBuf)>> =
        const { RefCell::new(None) };
}

/// Runs `body` once for each pair of names and place.
pub(super) fn each(body: impl Fn()) {
    let folding = crate::casefold::place();
    let mut all = vec![
        (("a", "A"), folding.clone()),
        ((COMPOSED, DECOMPOSED), folding),
    ];
    let made = std::env::temp_dir();
    let probe = alt_os::temp::tempdir_in(&made).unwrap();
    std::fs::write(probe.path().join(COMPOSED), "").unwrap();
    if probe.path().join(DECOMPOSED).exists() {
        all.push(((COMPOSED, DECOMPOSED), made));
    }
    for (names, place) in all {
        eprintln!("{names:?} in {}", place.display());
        NOW.with(|now| *now.borrow_mut() = Some((names, place)));
        body();
    }
    NOW.with(|now| *now.borrow_mut() = None);
}

fn now<T>(of: impl Fn(&((&'static str, &'static str), PathBuf)) -> T) -> T {
    NOW.with(|now| of(now.borrow().as_ref().expect("within `each`")))
}

/// The place stores are made in.
pub(super) fn place() -> PathBuf {
    now(|(_, place)| place.clone())
}

/// Whether the two names differ in case, and the place folds case.
pub(super) fn in_case() -> bool {
    now(|(names, _)| *names == ("a", "A"))
}

/// Whether the place folds case.
pub(super) fn folds_case() -> bool {
    place() == crate::casefold::place()
}

/// `word`, a path or any other word of a command, with each step of it
/// that is `a` or `A` as the name that stands for now.
pub(super) fn spell(word: &str) -> String {
    let (one, other) = now(|(names, _)| *names);
    let step = |step: &str| match step {
        "a" => one.to_owned(),
        "A" => other.to_owned(),
        step => step.to_owned(),
    };
    word.split('/').map(step).collect::<Vec<_>>().join("/")
}

/// The file `name` is, in the tree at `repo`.
pub(super) fn named(repo: &Path, name: &str) -> PathBuf {
    repo.join(spell(name))
}

pub(super) fn read(repo: &Path, name: &str) -> String {
    std::fs::read_to_string(named(repo, name)).unwrap()
}

/// What a command says of the two names where it writes nothing at the
/// one over the file of the other.
pub(super) fn one_file() -> String {
    format!("'{}' and '{}' are one file here", spell("A"), spell("a"))
}

/// `alt` with the words of `args` spelled for now.
pub(super) fn alt(repo: &Path, args: &[&str]) -> Output {
    let spelled: Vec<String> = args.iter().map(|word| spell(word)).collect();
    let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
    crate::like_git::alt(repo, &spelled)
}
