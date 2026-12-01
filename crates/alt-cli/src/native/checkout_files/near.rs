//! Which names a file system may take for one, told from the names
//! alone: what is told so is only which paths are worth asking the file
//! system about.

use super::spelled::steps;

/// Whether the letters of `wide` may come apart into `plain`, a name of
/// plain letters alone. Where case is told apart a file system takes two
/// names for one only by taking each letter apart into those it is made
/// of. A plain letter is made of none but itself, and stays where it
/// is among the others; any other letter comes apart into one letter or
/// more, which ones only the file system knows. So `plain` has the
/// plain letters of `wide` in their order, and between them a letter at
/// least for each other letter of `wide`.
fn comes_apart_into(wide: &[u8], plain: &[u8]) -> bool {
    // a name that is no text is not reasoned about
    let Ok(wide) = std::str::from_utf8(wide) else {
        return true;
    };
    let (mut at, mut owed) = (0, 0);
    for letter in wide.chars() {
        if !letter.is_ascii() {
            owed += 1;
            continue;
        }
        let rest = plain.get(at + owed..).unwrap_or_default();
        let Some(found) = rest.iter().position(|b| *b == letter as u8) else {
            return false;
        };
        (at, owed) = (at + owed + found + 1, 0);
    }
    at + owed <= plain.len()
}

/// Whether a file system may take the two paths for one, one that takes
/// the forms of a name for one and `folds` case or does not. Step by
/// step: two names of plain letters are the same but for their case
/// where it `folds`, and are one name in no other way, a plain letter
/// being all there is of it in either form; two names with letters
/// beyond those may always be one; and of a plain name and another,
/// the other may fold to it, or come apart into it.
pub(super) fn may_be_one(a: &[u8], b: &[u8], folds: bool) -> bool {
    let step = |(a, b): (&[u8], &[u8])| match (a.is_ascii(), b.is_ascii()) {
        (true, true) => a == b || (folds && a.eq_ignore_ascii_case(b)),
        (false, false) => true,
        (true, false) => folds || comes_apart_into(b, a),
        (false, true) => folds || comes_apart_into(a, b),
    };
    steps(a).count() == steps(b).count() && steps(a).zip(steps(b)).all(step)
}

/// A number two plain names that differ in case alone have in common.
pub(super) fn lowered(path: &[u8]) -> u64 {
    let step = |hash: u64, byte: &u8| {
        (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x0000_0100_0000_01b3)
    };
    path.iter().fold(0xcbf2_9ce4_8422_2325, step)
}

/// What [`lowered`] gives each path that `path` is or lies beneath, the
/// shortest first, with where that path ends in it: all in one pass.
pub(super) fn lowered_ends(path: &[u8]) -> impl Iterator<Item = (u64, usize)> + '_ {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    (0..=path.len()).filter_map(move |at| {
        let ended = (at == path.len() || path[at] == b'/').then_some((hash, at));
        if let Some(byte) = path.get(at) {
            hash =
                (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x0000_0100_0000_01b3);
        }
        ended
    })
}

/// The directory the first name of `path` with a letter beyond the
/// plain ones is in, by what [`lowered`] gives it; `None` for a path of
/// plain letters alone.
fn wide_in(path: &[u8]) -> Option<u64> {
    let within = lowered_ends(path).map(|(hash, end)| (hash, end + 1));
    for (hash, begin) in std::iter::once((lowered(b""), 0)).chain(within) {
        let step = path.get(begin..)?.split(|b| *b == b'/').next()?;
        if !step.is_ascii() {
            return Some(hash);
        }
    }
    None
}

/// Which of some paths that come may be, or lie beneath or above,
/// another spelling of another path, told from the names alone: those
/// that are the same as another path down to some step but for the case
/// of their letters, and not the same; and those with a name in a
/// directory where a path has a name with a letter beyond the plain
/// ones, of which only the file system knows what other name it is.
pub(super) struct Nearby<'p> {
    /// the directories with such a name, each by what [`lowered`] gives it
    wide: std::collections::HashSet<u64>,
    /// each path that a path which comes is or lies beneath, by what
    /// [`lowered`] gives it, and whether it is spelled in two ways
    spelled: std::collections::HashMap<u64, (&'p [u8], bool)>,
}

impl<'p> Nearby<'p> {
    pub(super) fn of(
        come: impl Iterator<Item = &'p [u8]> + Clone,
        others: impl Iterator<Item = &'p [u8]>,
    ) -> Self {
        let mut spelled: std::collections::HashMap<u64, (&[u8], bool)> = Default::default();
        let mut wide = std::collections::HashSet::new();
        for path in come.clone() {
            wide.extend(wide_in(path));
            for (hash, end) in lowered_ends(path) {
                let known = spelled.entry(hash).or_insert((&path[..end], false));
                known.1 |= known.0 != &path[..end];
            }
        }
        for path in others {
            wide.extend(wide_in(path));
            for (hash, end) in lowered_ends(path) {
                if let Some(known) = spelled.get_mut(&hash) {
                    known.1 |= known.0 != &path[..end];
                }
            }
        }
        Nearby { wide, spelled }
    }

    /// Whether any path that comes is near another.
    pub(super) fn any(&self) -> bool {
        !self.wide.is_empty() || self.spelled.values().any(|(_, two)| *two)
    }

    /// Whether `path`, one of those that come, is near another.
    pub(super) fn near(&self, path: &[u8]) -> bool {
        let two = |(hash, _)| self.spelled.get(&hash).is_some_and(|(_, two)| *two);
        let above = std::iter::once(lowered(b"")).chain(lowered_ends(path).map(|(hash, _)| hash));
        lowered_ends(path).any(two)
            || above
                .take(steps(path).count())
                .any(|d| self.wide.contains(&d))
    }
}

/// The names among `names` that the file system is asked about: all of
/// them where it `folds` case, and else those with a letter beyond the
/// plain ones and the plain names such a one may come apart into. No
/// other is one name with another where case is told apart.
pub(super) fn to_ask<'n>(names: impl Iterator<Item = &'n [u8]>, folds: bool) -> Vec<&'n [u8]> {
    if folds {
        return names.collect();
    }
    let (plain, wide): (Vec<&[u8]>, Vec<&[u8]>) = names.partition(|name| name.is_ascii());
    let apart = |plain: &&[u8]| wide.iter().any(|wide| comes_apart_into(wide, plain));
    let apart = plain.into_iter().filter(apart);
    wide.iter().copied().chain(apart).collect()
}

/// The names among `names` that a file system which folds case may
/// take for one name with another of them: those of plain letters that
/// differ from another in case alone, and all of them where one has a
/// letter beyond the plain ones.
pub(super) fn alike<'n>(names: impl Iterator<Item = &'n [u8]>) -> Vec<&'n [u8]> {
    let names: Vec<&[u8]> = names.collect();
    if names.iter().any(|name| !name.is_ascii()) {
        return names;
    }
    let mut spelled: std::collections::HashMap<Vec<u8>, usize> = Default::default();
    for name in &names {
        *spelled.entry(name.to_ascii_lowercase()).or_default() += 1;
    }
    let shared = |name: &&[u8]| spelled[&name.to_ascii_lowercase()] > 1;
    names.into_iter().filter(shared).collect()
}

#[cfg(test)]
mod tests {
    use super::{alike, may_be_one, to_ask};

    #[test]
    fn a_path_is_lowered_at_each_of_its_ends_as_the_path_to_there_is() {
        let path = b"Dir/sub/File";
        let ends: Vec<(u64, usize)> = super::lowered_ends(path).collect();
        let whole = |end: usize| (super::lowered(&path[..end]), end);
        assert_eq!(ends, [whole(3), whole(7), whole(12)]);
        assert_eq!(super::lowered(b"dir"), ends[0].0);
    }

    #[test]
    fn names_are_alike_that_differ_in_case_or_stand_beside_a_letter_beyond_the_plain_ones() {
        let plain: [&[u8]; 4] = [b"a", b"b", b"A", b"c"];
        assert_eq!(alike(plain.into_iter()), [&b"a"[..], b"A"]);
        assert!(alike(plain[1..].iter().copied()).is_empty());
        let wide: [&[u8]; 3] = [b"a", b"b", "\u{e9}".as_bytes()];
        assert_eq!(alike(wide.into_iter()), wide);
    }

    #[test]
    fn a_path_is_near_another_by_its_case_or_by_a_wide_name_in_a_directory_of_its_own() {
        let come: [&[u8]; 5] = [b"src/a.rs", b"doc/Kelvin", b"far/deep/x", b"Src/b.rs", b"k"];
        let wide = "doc/\u{212a}elvin/more";
        let others: [&[u8]; 3] = [wide.as_bytes(), b"far/other", "deep/\u{e9}/y".as_bytes()];
        let nearby = super::Nearby::of(come.into_iter(), others.into_iter());
        assert!(nearby.any());
        // spelled in two ways down to a step
        assert!(nearby.near(b"src/a.rs") && nearby.near(b"Src/b.rs"));
        // in the directory of a name only the file system knows the like of
        assert!(nearby.near(b"doc/Kelvin"));
        // and in no such directory
        assert!(!nearby.near(b"far/deep/x") && !nearby.near(b"k"));
        assert_eq!(super::wide_in(b"plain/path"), None);
        assert_eq!(
            super::wide_in("\u{e9}".as_bytes()),
            Some(super::lowered(b""))
        );
        assert_eq!(
            super::wide_in("D/s/\u{e9}/x".as_bytes()),
            Some(super::lowered(b"d/s"))
        );
        let none = super::Nearby::of([&b"a/b"[..], b"c"].into_iter(), [&b"a/c"[..]].into_iter());
        assert!(!none.any());
    }

    #[test]
    fn two_paths_may_be_one_only_where_each_step_may() {
        assert!(may_be_one(b"Dir/a", b"dir/A", true));
        assert!(!may_be_one(b"Dir/a", b"dir/A", false));
        assert!(!may_be_one(b"dir/a", b"dir/b", true));
        assert!(!may_be_one(b"dir/a", b"a", true));
        // a name composed in one way and in the other
        let (composed, apart) = ("d/\u{e9}", "d/e\u{301}");
        assert!(may_be_one(composed.as_bytes(), apart.as_bytes(), false));
        assert!(!may_be_one(composed.as_bytes(), b"D/e", false));
        // a letter beyond the plain ones may fold to a plain one
        assert!(may_be_one("\u{212a}x".as_bytes(), b"k", true));
        assert!(!may_be_one("\u{212a}x".as_bytes(), b"k", false));
    }

    #[test]
    fn a_letter_may_come_apart_into_plain_ones_where_case_is_told_apart() {
        // each of the three is one plain letter to a file system that
        // takes the forms of a name for one
        for (wide, plain) in [("\u{212a}", "K"), ("\u{37e}", ";"), ("\u{1fef}", "`")] {
            assert!(may_be_one(wide.as_bytes(), plain.as_bytes(), false));
            assert!(may_be_one(plain.as_bytes(), wide.as_bytes(), false));
            let (within, beside) = (format!("d/{wide}/x"), format!("d/{plain}/x"));
            assert!(may_be_one(within.as_bytes(), beside.as_bytes(), false));
        }
        // a plain letter keeps its place, and no letter comes to nothing
        assert!(may_be_one("x\u{212a}y".as_bytes(), b"xKy", false));
        assert!(may_be_one("\u{fb01}x".as_bytes(), b"fix", false));
        assert!(!may_be_one("x\u{212a}y".as_bytes(), b"xy", false));
        assert!(!may_be_one("x\u{212a}y".as_bytes(), b"yKx", false));
        assert!(!may_be_one("\u{212a}\u{212a}".as_bytes(), b"K", false));
        assert!(!may_be_one("\u{212a}x".as_bytes(), b"K", false));
    }

    #[test]
    fn where_case_is_told_apart_no_name_of_plain_letters_is_asked_about_but_beside_another() {
        let (composed, apart) = ("caf\u{e9}", "cafe\u{301}");
        let names: [&[u8]; 5] = [
            b"a",
            b"A",
            composed.as_bytes(),
            apart.as_bytes(),
            "\u{e9}t\u{e9}".as_bytes(),
        ];
        assert_eq!(to_ask(names.into_iter(), true), names);
        let mut asked = to_ask(names.into_iter(), false);
        asked.sort();
        assert_eq!(asked, [apart.as_bytes(), names[2], names[4]]);
        assert!(to_ask(names[..2].iter().copied(), false).is_empty());
        // a letter that is a plain one to a file system which takes the
        // forms of a name for one, beside that plain letter
        for (wide, plain) in [("\u{212a}", "K"), ("\u{37e}", ";"), ("\u{1fef}", "`")] {
            let names: [&[u8]; 2] = [plain.as_bytes(), wide.as_bytes()];
            assert_eq!(to_ask(names.into_iter(), false), [names[1], names[0]]);
            // beside a name that has another plain letter than it
            let other = format!("x{wide}");
            let names: [&[u8]; 2] = [plain.as_bytes(), other.as_bytes()];
            assert_eq!(to_ask(names.into_iter(), false), [names[1]]);
        }
    }
}
