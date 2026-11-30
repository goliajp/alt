//! Where a search for last changes is, as an answer says it for the next to
//! go on from.
use crate::git_packs::id;
use alt_git_codec::ObjectId;
use alt_pack_segment::Oid;
use alt_server_store::{Error, Result};
use std::collections::BTreeMap;

pub(super) const CURSOR: &str = "last change cursor";

/// the commits the search is at, the latest last, each with the entries sought
/// at it by their places in the directory, in order
pub(super) type Frontier = BTreeMap<(u32, Oid), Vec<usize>>;

/// what an answer says to go on from: each commit with the entries sought at it
pub(super) fn written(frontier: &Frontier) -> String {
    let mut all = Vec::new();
    for ((_, commit), sought) in frontier {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for index in sought {
            match runs.last_mut() {
                Some(run) if run.1 + 1 == *index => run.1 = *index,
                _ => runs.push((*index, *index)),
            }
        }
        let runs: Vec<String> = (runs.iter())
            .map(|(first, last)| match first == last {
                true => first.to_string(),
                false => format!("{first}-{last}"),
            })
            .collect();
        all.push(format!("{}:{}", id(commit), runs.join(".")));
    }
    all.join(",")
}

/// [`written`] read back: commits by their ids, and at each the places of
/// entries of `window`, no place twice.
pub(super) fn read(
    more: &str,
    window: &std::ops::Range<usize>,
) -> Result<Vec<(ObjectId, Vec<usize>)>> {
    let bad = || Error::Precondition(CURSOR);
    let number = |text: &str| -> Result<usize> {
        let number = text.parse::<usize>().map_err(|_| bad())?;
        (number.to_string() == text && window.contains(&number))
            .then_some(number)
            .ok_or_else(bad)
    };
    let mut seen = vec![false; window.len()];
    let mut all = Vec::new();
    for item in more.split(',') {
        let (commit, runs) = item.split_once(':').ok_or_else(bad)?;
        let lower = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if commit.len() != 40 || !commit.bytes().all(lower) {
            return Err(bad());
        }
        let mut sought = Vec::new();
        for run in runs.split('.') {
            let (first, last) = run.split_once('-').unwrap_or((run, run));
            for index in number(first)?..=number(last)? {
                if std::mem::replace(&mut seen[index - window.start], true) {
                    return Err(bad());
                }
                sought.push(index);
            }
        }
        if sought.is_empty() {
            return Err(bad());
        }
        all.push((commit.parse().map_err(|_| bad())?, sought));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_search_goes_on_from_is_read_back_as_it_was_written() {
        let commit = |n: u8| -> Oid { [n; 20] };
        let mut frontier = Frontier::new();
        frontier.insert((7, commit(1)), vec![200, 201, 202, 250]);
        frontier.insert((9, commit(2)), vec![203]);
        let more = written(&frontier);
        let (one, two) = ("01".repeat(20), "02".repeat(20));
        assert_eq!(more, format!("{one}:200-202.250,{two}:203"));
        let back = read(&more, &(200..400)).unwrap();
        assert_eq!(back[0], (id(&commit(1)), vec![200, 201, 202, 250]));
        assert_eq!(back[1], (id(&commit(2)), vec![203]));
        for bad in [
            String::new(),
            format!("{one}:"),
            format!("{one}:199"),
            format!("{one}:400"),
            format!("{one}:0200"),
            format!("{one}:202-200"),
            format!("{one}:200-202,{two}:202"),
            format!("{one}:200,"),
            format!("{}:200", &one[1..]),
            format!("{}:200", one.to_uppercase().replace('0', "A")),
            format!("{one}200"),
        ] {
            let read = read(&bad, &(200..400));
            assert!(matches!(read, Err(Error::Precondition(CURSOR))), "{bad}");
        }
    }
}
