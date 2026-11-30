//! What a request for the bytes of a file says of the file it has already
//! and of the part it wants, read as HTTP has these headers read.

/// the headers of such a request, each as it was sent; several lines of one
/// header are one list
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conditions {
    pub if_match: Option<String>,
    pub none_match: Option<String>,
    pub range: Option<String>,
    pub if_range: Option<String>,
}

/// the part of a file a request wants
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Part {
    Whole,
    /// from a byte to another, both counted
    Within(u64, u64),
    /// nothing of the file is where the request says
    Beyond,
}

/// what a request is answered with by its headers alone
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Wanted {
    /// the file is not the one the request says to act on
    Unmet,
    /// the one asking has the file already
    Has,
    Part(Part),
}

/// A number of a range: digits and nothing else. One too large to count
/// with is past the end of any file.
fn number(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().unwrap_or(u64::MAX))
}

/// The part `range` asks for of a file of `len` bytes. One run of bytes is
/// given. A header that is not written as a range of bytes is, says nothing:
/// the answer is the whole file, as it is to one that asks for several runs.
pub(super) fn part(range: &str, len: u64) -> Part {
    let Some((unit, run)) = range.split_once('=') else {
        return Part::Whole;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Part::Whole;
    }
    let Some((first, last)) = run.trim().split_once('-') else {
        return Part::Whole;
    };
    match (number(first), number(last)) {
        // the last so many bytes
        (None, Some(count)) if first.is_empty() => match count.min(len) {
            0 => Part::Beyond,
            count => Part::Within(len - count, len - 1),
        },
        (Some(first), None) if last.is_empty() && first < len => Part::Within(first, len - 1),
        (Some(first), Some(last)) if first <= last && first < len => {
            Part::Within(first, last.min(len - 1))
        }
        (Some(_), None) if last.is_empty() => Part::Beyond,
        (Some(first), Some(last)) if first <= last => Part::Beyond,
        _ => Part::Whole,
    }
}

/// The tags `listed` names, each with whether it is a weak one. A tag has no
/// comma in it here: the tag of a file is its id.
fn tags(listed: &str) -> impl Iterator<Item = (bool, &str)> {
    (listed.split(',').map(str::trim)).map(|one| match one.strip_prefix("W/") {
        Some(weak) => (true, weak),
        None => (false, one),
    })
}

/// What the headers of a request come to for a file of `len` bytes whose tag
/// is `tag`, in the order HTTP has them weighed: `If-Match`, then
/// `If-None-Match`, then `Range` under `If-Range`. `If-Match` and `If-Range`
/// name a file by a strong tag alone; `If-Range` names one tag, and a date
/// in it is the date of no file here.
pub(super) fn wanted(asked: &Conditions, tag: &str, len: u64) -> Wanted {
    let strong = |listed: &str| tags(listed).any(|(weak, one)| !weak && one == tag);
    if (asked.if_match.as_deref()).is_some_and(|listed| listed.trim() != "*" && !strong(listed)) {
        return Wanted::Unmet;
    }
    let has = |listed: &str| listed.trim() == "*" || tags(listed).any(|(_, one)| one == tag);
    if asked.none_match.as_deref().is_some_and(has) {
        return Wanted::Has;
    }
    let current = (asked.if_range.as_deref()).is_none_or(|named| named.trim() == tag);
    Wanted::Part(match (&asked.range, current) {
        (Some(range), true) => part(range, len),
        _ => Part::Whole,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::*;

    #[test]
    fn one_run_of_the_bytes_of_a_file_is_given_and_none_past_its_end() {
        assert_eq!(part("bytes=0-3", 10), Within(0, 3));
        assert_eq!(part("bytes=4-", 10), Within(4, 9));
        assert_eq!(part("bytes=-3", 10), Within(7, 9));
        assert_eq!(part("bytes=-30", 10), Within(0, 9));
        assert_eq!(part("bytes=2-99", 10), Within(2, 9));
        assert_eq!(part("bytes=9-9", 10), Within(9, 9));
        assert_eq!(part("BYTES=0-3", 10), Within(0, 3));
        assert_eq!(part("bytes=2-99999999999999999999", 10), Within(2, 9));
        for beyond in [
            "bytes=10-",
            "bytes=10-12",
            "bytes=-0",
            "bytes=99999999999999999999-",
        ] {
            assert_eq!(part(beyond, 10), Beyond, "{beyond}");
        }
        assert_eq!(part("bytes=0-", 0), Beyond);
        assert_eq!(part("bytes=-1", 0), Beyond);
    }

    #[test]
    fn a_range_that_is_not_written_as_one_says_nothing_wherever_it_begins() {
        for whole in [
            "bytes=0-1,4-5",
            "bytes=5-2",
            "lines=0-3",
            "bytes=a-b",
            "bytes=-",
            "bytes=",
            "bytes=1",
            "bytes",
            "bytes=1-abc",
            "bytes=99-abc",
            "bytes=99-98",
            "bytes=abc-",
            "bytes=-abc",
            "bytes=1 - 3",
            "bytes=+1-3",
            "",
        ] {
            assert_eq!(part(whole, 10), Whole, "{whole}");
        }
    }

    const TAG: &str = "\"0123456789abcdef0123456789abcdef01234567\"";
    fn of(set: impl FnOnce(&mut Conditions)) -> Wanted {
        let mut asked = Conditions::default();
        set(&mut asked);
        wanted(&asked, TAG, 10)
    }

    #[test]
    fn one_who_has_the_file_by_any_tag_of_it_is_told_so() {
        for listed in [
            TAG.to_owned(),
            format!("W/{TAG}"),
            format!("\"x\", {TAG}"),
            format!("\"x\",W/{TAG}"),
            "*".into(),
        ] {
            let has = of(|asked| asked.none_match = Some(listed.clone()));
            assert_eq!(has, Wanted::Has, "{listed}");
        }
        let other = of(|asked| asked.none_match = Some("\"another\"".into()));
        assert_eq!(other, Wanted::Part(Whole));
    }

    #[test]
    fn a_part_is_given_of_the_file_a_strong_tag_names_and_of_no_other() {
        let ranged = |named: &str| {
            of(|asked| {
                asked.range = Some("bytes=2-4".into());
                asked.if_range = Some(named.into());
            })
        };
        assert_eq!(ranged(TAG), Wanted::Part(Within(2, 4)));
        for other in [
            "\"another\"".to_owned(),
            format!("W/{TAG}"),
            "*".into(),
            format!("\"x\", {TAG}"),
            "Sun, 06 Nov 1994 08:49:37 GMT".into(),
            String::new(),
        ] {
            assert_eq!(ranged(&other), Wanted::Part(Whole), "{other}");
        }
        // without a range it says nothing
        let alone = of(|asked| asked.if_range = Some("\"another\"".into()));
        assert_eq!(alone, Wanted::Part(Whole));
    }

    #[test]
    fn a_request_to_act_on_another_file_than_this_is_not_met() {
        let matched = |listed: &str| of(|asked| asked.if_match = Some(listed.into()));
        assert_eq!(matched(TAG), Wanted::Part(Whole));
        assert_eq!(matched("*"), Wanted::Part(Whole));
        assert_eq!(matched(&format!("\"x\", {TAG}")), Wanted::Part(Whole));
        assert_eq!(matched("\"another\""), Wanted::Unmet);
        assert_eq!(matched(&format!("W/{TAG}")), Wanted::Unmet);
        // it is weighed before what the one asking has
        let both = of(|asked| {
            asked.if_match = Some("\"another\"".into());
            asked.none_match = Some(TAG.into());
        });
        assert_eq!(both, Wanted::Unmet);
        // and one who has the file is told so before any part is given
        let has = of(|asked| {
            asked.none_match = Some(TAG.into());
            asked.range = Some("bytes=0-1".into());
        });
        assert_eq!(has, Wanted::Has);
    }
}
