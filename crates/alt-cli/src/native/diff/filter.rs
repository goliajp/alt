//! `--diff-filter`: which changes a diff lists, by the letters of their
//! statuses, as git reads them.

use super::*;

/// The statuses git has a letter for.
const LETTERS: &str = "ACDMRTUXB";

/// What `--diff-filter=<letters>` keeps.
pub(super) struct Filter {
    /// the letters kept; none for a filter that keeps all
    kept: String,
    /// `*`: all of the changes where one of them is kept, and else none
    all_or_none: bool,
}

impl Filter {
    /// Reads `letters`: a capital keeps its status, a small letter takes
    /// its status out of those kept, of all of them where no capital
    /// names any; `*` is all or none. Read `twice`, as git reads the
    /// filter of a patch, letters that end up keeping nothing keep all
    /// but those taken out.
    pub(super) fn of(letters: &str, twice: bool) -> Res<Filter> {
        let (mut kept, mut left_out) = (String::new(), String::new());
        let mut all_or_none = false;
        for letter in letters.chars() {
            let status = letter.to_ascii_uppercase();
            if letter == '*' {
                all_or_none = true;
            } else if !LETTERS.contains(status) {
                let said = format!("unknown change class '{letter}' in --diff-filter={letters}");
                return Err(crate::machine::Failure::usage(said).into());
            } else if letter.is_ascii_lowercase() {
                left_out.push(status);
            } else {
                kept.push(status);
            }
        }
        if !left_out.is_empty() && kept.is_empty() && !all_or_none {
            kept = LETTERS.to_owned();
        }
        kept.retain(|letter| !left_out.contains(letter));
        if twice && kept.is_empty() && !all_or_none && !left_out.is_empty() {
            kept = LETTERS.chars().filter(|l| !left_out.contains(*l)).collect();
        }
        Ok(Filter { kept, all_or_none })
    }

    /// Whether a change of the status `letter` is among those kept.
    fn has(&self, letter: &str) -> bool {
        self.kept.contains(letter)
    }

    /// Which of the changes with the statuses `letters` are listed.
    pub(super) fn keeps(&self, letters: &[&str]) -> Vec<bool> {
        let any = letters.iter().any(|letter| self.has(letter));
        let all = self.kept.is_empty() && !self.all_or_none;
        letters
            .iter()
            .map(|letter| {
                all || (self.all_or_none && any) || (!self.all_or_none && self.has(letter))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Filter;

    fn kept(filter: &str, letters: &[&str]) -> Vec<bool> {
        Filter::of(filter, false).unwrap().keeps(letters)
    }

    #[test]
    fn letters_keep_take_out_and_keep_all_or_none() {
        let changes = ["A", "M", "D"];
        assert_eq!(kept("", &changes), [true, true, true]);
        assert_eq!(kept("AM", &changes), [true, true, false]);
        assert_eq!(kept("a", &changes), [false, true, true]);
        assert_eq!(kept("Am", &changes), [true, false, false]);
        // a status kept and taken out is no filter at all
        assert_eq!(kept("aA", &changes), [true, true, true]);
        assert_eq!(kept("*", &changes), [false, false, false]);
        assert_eq!(kept("R*", &changes), [false, false, false]);
        assert_eq!(kept("*D", &changes), [true, true, true]);
        assert_eq!(kept("d*", &changes), [false, false, false]);
        assert_eq!(kept("XBC", &changes), [false, false, false]);
        assert!(Filter::of("AZ", false).is_err());
        assert!(Filter::of("z", false).is_err());
        // read a second time, what kept nothing keeps what it did not take out
        let twice = |filter: &str| Filter::of(filter, true).unwrap().keeps(&changes);
        assert_eq!(twice("aA"), [false, true, true]);
        assert_eq!(twice("aAm"), [false, false, true]);
        assert_eq!(twice("Am"), [true, false, false]);
        assert_eq!(twice(""), [true, true, true]);
    }
}
