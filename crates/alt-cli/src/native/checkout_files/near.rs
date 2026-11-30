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
