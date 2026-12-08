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

/// How the tree of a store lies to the names of now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tier {
    /// the store and its tree in a place where the two names are one
    Whole,
    /// the root of the tree where the two names are two, and its
    /// directory `d` marked so that they are one in it
    WithinOne,
    /// the root where they are one, and `d` marked so that they are two
    WithinTwo,
    /// the store where the two names are two, and the tree, that of a
    /// parallel workspace, where they are one
    Beside,
}

type Now = ((&'static str, &'static str), PathBuf, Tier);

thread_local! {
    /// the names `a` and `A` stand for, the place stores are made in,
    /// and how their trees lie
    static NOW: RefCell<Option<Now>> = const { RefCell::new(None) };
}

/// Runs `body` once for each pair of names and place.
pub(super) fn each(body: impl Fn()) {
    each_of(&[("a", "A"), (COMPOSED, DECOMPOSED)], body);
}

/// Runs `body` of a plain letter and a letter that comes apart into it,
/// which are one name wherever the two forms of a name are.
pub(super) fn each_plain(body: impl Fn()) {
    let (kelvin, question, varia) = ("\u{212a}", "\u{37e}", "\u{1fef}");
    each_of(
        &[("K", kelvin), (kelvin, "K"), (";", question), (varia, "`")],
        body,
    );
}

fn each_of(pairs: &[(&'static str, &'static str)], body: impl Fn()) {
    let folding = crate::casefold::place();
    let made = std::env::temp_dir();
    let tried = crate::scene::Scene::new_in(&made);
    std::fs::write(tried.path().join(COMPOSED), "").unwrap();
    let forms = tried.path().join(DECOMPOSED).exists();
    for names in pairs {
        // told apart by its case alone, a pair is two names there
        let apart = forms && !names.0.eq_ignore_ascii_case(names.1);
        let places = [Some(folding.clone()), apart.then(|| made.clone())];
        for place in places.into_iter().flatten() {
            eprintln!("{names:?} in {}", place.display());
            NOW.with(|now| *now.borrow_mut() = Some((*names, place, Tier::Whole)));
            body();
        }
    }
    NOW.with(|now| *now.borrow_mut() = None);
}

/// Sets or clears on the empty directory `dir` the mark by which a
/// directory folds case for itself.
pub(super) fn mark(dir: &Path, folds: bool) {
    let mut chattr = alt_os::process::Command::new("chattr");
    chattr.arg(if folds { "+F" } else { "-F" }).arg(dir);
    let out = chattr.output().expect("chattr marks a directory");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: {said}", dir.display());
}

/// Runs `body` as [`each`] does, and then for each pair of names in
/// the places where the tree of a store lies otherwise: with a directory
/// that takes names otherwise than the root, where a file system has
/// each directory fold case for itself, and as a parallel workspace on
/// another file system than its store.
pub(super) fn each_tier(body: impl Fn()) {
    // `ALT_CASEFOLD_TIERS` names the ones to run, of `whole`, `beside`
    // and `within`: all of them where it is not set
    let only = std::env::var("ALT_CASEFOLD_TIERS").ok();
    let runs = |tier: &str| {
        let named = |only: &str| only.split(',').any(|named| named == tier);
        only.as_deref().is_none_or(named)
    };
    if runs("whole") {
        each(&body);
    }
    let folding = crate::casefold::place();
    let made = std::env::temp_dir();
    let mut tiers = Vec::new();
    if runs("beside") {
        tiers.push((Tier::Beside, made));
    }
    if cfg!(target_os = "linux") && runs("within") {
        // the directory above the one that folds is on its volume, and folds nothing
        let above = folding.parent().expect("a directory above").to_owned();
        assert!(
            !crate::casefold::folds(&above),
            "{} folds case: the directory above ALT_CASEFOLD_DIR is to tell case apart",
            above.display()
        );
        tiers.push((Tier::WithinOne, above));
        tiers.push((Tier::WithinTwo, folding));
    }
    for names in [("a", "A"), (COMPOSED, DECOMPOSED)] {
        for (tier, place) in &tiers {
            eprintln!("{names:?} in {}, {tier:?}", place.display());
            NOW.with(|now| *now.borrow_mut() = Some((names, place.clone(), *tier)));
            body();
        }
    }
    NOW.with(|now| *now.borrow_mut() = None);
}

fn now<T>(of: impl Fn(&Now) -> T) -> T {
    NOW.with(|now| of(now.borrow().as_ref().expect("within `each`")))
}

/// The place stores are made in.
pub(super) fn place() -> PathBuf {
    now(|(_, place, _)| place.clone())
}

pub(super) fn tier() -> Tier {
    now(|(_, _, tier)| *tier)
}

/// A place where names are taken as where the tracked path of now is.
pub(super) fn place_of_tracked() -> PathBuf {
    let folding = crate::casefold::place();
    match tier() {
        Tier::Whole => place(),
        Tier::WithinOne | Tier::Beside => folding,
        Tier::WithinTwo => folding.parent().expect("a directory above").to_owned(),
    }
}

/// Whether the two names differ in case, and the place folds case.
pub(super) fn in_case() -> bool {
    now(|(names, _, _)| *names == ("a", "A"))
}

/// Whether the place folds case.
pub(super) fn folds_case() -> bool {
    place() == crate::casefold::place()
}

/// `word`, a path or any other word of a command, with each step of it
/// that is `a` or `A` as the name that stands for now.
pub(super) fn spell(word: &str) -> String {
    let (one, other) = now(|(names, _, _)| *names);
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
