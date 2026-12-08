//! The names of paths, kept step by step: the names another name may be
//! a spelling of are found among them without the file system, however
//! many there are, and only of those is anything asked.

use std::collections::HashMap;

use super::near::lowered;
use super::spelled::steps;
use super::*;

/// A file, to the file system.
pub(in crate::native) type File = (u64, u64);

/// One step of the paths kept, in one directory of them.
#[derive(Default)]
struct Step {
    name: Vec<u8>,
    /// the steps beneath it, by their names
    spelled: HashMap<Vec<u8>, u32>,
    /// those of them that are of plain letters, by those letters in
    /// lower case
    plain: HashMap<Vec<u8>, Vec<u32>>,
    /// those with a letter beyond the plain ones
    wide: Vec<u32>,
    /// the path that ends here
    ends: Option<u32>,
    /// a path that goes on beneath
    beneath: Option<u32>,
}

/// Paths, by their steps.
#[derive(Default)]
pub(in crate::native) struct Names {
    steps: Vec<Step>,
    paths: Vec<BString>,
    /// the steps beneath a step by the file each reaches, those with a
    /// letter beyond the plain ones and the others: found out once
    reached: HashMap<(u32, bool), HashMap<Option<File>, Vec<u32>>>,
}

/// How a path meets one of the paths kept, of which it is none.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(in crate::native) enum Met<'n> {
    /// it is that path, spelled otherwise
    One(&'n BString),
    /// it is a file where that path needs a directory, or needs a
    /// directory where that path is a file
    Across(&'n BString),
}

/// What the file system tells of the names in a directory, each given
/// by the path of the directory.
pub(in crate::native) trait Told {
    /// Whether any two names are one name there.
    fn any(&mut self, dir: &[u8]) -> Res<bool>;
    /// Which file `name` reaches there.
    fn reaches(&mut self, dir: &[u8], name: &[u8]) -> Res<Option<File>>;
    /// Whether `a` and `b`, which reach one file or reach none either,
    /// are one name there.
    fn one(&mut self, dir: &[u8], a: &[u8], b: &[u8]) -> Res<bool>;
}

impl Names {
    pub(in crate::native) fn of<'p>(paths: impl Iterator<Item = &'p BString>) -> Names {
        let mut names = Names {
            steps: vec![Step::default()],
            ..Names::default()
        };
        for path in paths {
            names.keep(path);
        }
        names
    }

    pub(in crate::native) fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub(in crate::native) fn keep(&mut self, path: &BString) {
        let id = self.paths.len() as u32;
        self.paths.push(path.clone());
        let mut at = 0;
        for step in steps(path) {
            self.steps[at].beneath.get_or_insert(id);
            at = match self.steps[at].spelled.get(step) {
                Some(found) => *found as usize,
                None => self.begin(at, step),
            };
        }
        self.steps[at].ends = Some(id);
    }

    fn begin(&mut self, above: usize, name: &[u8]) -> usize {
        let made = self.steps.len();
        self.steps.push(Step {
            name: name.to_vec(),
            ..Step::default()
        });
        let above = &mut self.steps[above];
        above.spelled.insert(name.to_vec(), made as u32);
        match name.is_ascii() {
            true => {
                let alike = above.plain.entry(name.to_ascii_lowercase());
                alike.or_default().push(made as u32);
            }
            false => above.wide.push(made as u32),
        }
        made
    }

    /// The steps beneath `above`, those with a letter beyond the plain
    /// ones or the others as `wide` says, that reach `file`: each of the
    /// kind is asked once what it reaches, however many names ask.
    fn reaching(
        &mut self,
        (above, wide): (u32, bool),
        dir: &[u8],
        file: Option<File>,
        told: &mut dyn Told,
    ) -> Res<Vec<u32>> {
        if !self.reached.contains_key(&(above, wide)) {
            let step = &self.steps[above as usize];
            let kind: Vec<u32> = match wide {
                true => step.wide.clone(),
                false => step.plain.values().flatten().copied().collect(),
            };
            let mut by: HashMap<Option<File>, Vec<u32>> = HashMap::new();
            for id in kind {
                let reached = told.reaches(dir, &self.steps[id as usize].name)?;
                by.entry(reached).or_default().push(id);
            }
            self.reached.insert((above, wide), by);
        }
        let by = &self.reached[&(above, wide)];
        Ok(by.get(&file).cloned().unwrap_or_default())
    }

    /// The steps beneath `above` that are one name with `name` in the
    /// directory at `dir`, the step so spelled among them. Nothing is
    /// asked where no step may be: of plain letters, one that differs
    /// from the name in case alone may; so may whatever has a letter
    /// beyond the plain ones, and all where the name has one. Of those
    /// only the steps that reach what the name reaches are asked about.
    fn one_with(
        &mut self,
        above: u32,
        dir: &[u8],
        name: &[u8],
        told: &mut dyn Told,
    ) -> Res<Vec<u32>> {
        let step = &self.steps[above as usize];
        let mut found: Vec<u32> = step.spelled.get(name).copied().into_iter().collect();
        let cased = step.plain.get(&name.to_ascii_lowercase());
        let cased = cased
            .filter(|_| name.is_ascii())
            .cloned()
            .unwrap_or_default();
        let kinds: Vec<bool> = [true, false]
            .into_iter()
            .filter(|wide| match wide {
                true => !step.wide.is_empty(),
                false => !name.is_ascii() && !step.plain.is_empty(),
            })
            .collect();
        let others = cased.iter().any(|id| !found.contains(id)) || !kinds.is_empty();
        if !others || !told.any(dir)? {
            return Ok(found);
        }
        let mut near = cased;
        if !kinds.is_empty() {
            let file = told.reaches(dir, name)?;
            for wide in kinds {
                near.extend(self.reaching((above, wide), dir, file, told)?);
            }
        }
        for id in near {
            let other = &self.steps[id as usize].name;
            if !found.contains(&id) && told.one(dir, name, other)? {
                found.push(id);
            }
        }
        Ok(found)
    }

    /// What `path` meets among the paths kept, as `told` of the names
    /// in each directory on the way; the directory is given as `path`
    /// spells it.
    pub(in crate::native) fn meets(
        &mut self,
        path: &[u8],
        told: &mut dyn Told,
    ) -> Res<Vec<Met<'_>>> {
        let (count, mut met) = (steps(path).count(), Vec::new());
        // the steps reached, each with whether it is spelled as the path is
        let mut reached = vec![(0u32, true)];
        let mut from = 0;
        for (at, name) in steps(path).enumerate() {
            let (last, dir) = (at + 1 == count, &path[..from.max(1) - 1]);
            let mut next = Vec::new();
            for (above, same) in reached {
                for id in self.one_with(above, dir, name, told)? {
                    let step = &self.steps[id as usize];
                    let same = same && step.name == name;
                    if !same {
                        let ends = step.ends.map(|path| (path, last));
                        let beneath = step.beneath.filter(|_| last).map(|path| (path, false));
                        met.extend(ends.into_iter().chain(beneath));
                    }
                    next.push((id, same));
                }
            }
            reached = next;
            from += name.len() + 1;
        }
        let met = met.into_iter().map(|(path, one)| match one {
            true => Met::One(&self.paths[path as usize]),
            false => Met::Across(&self.paths[path as usize]),
        });
        Ok(met.collect())
    }
}

/// The hash [`lowered`] gives each path that `path` is or lies beneath,
/// the longest last.
fn lowered_above(path: &[u8]) -> impl Iterator<Item = u64> + '_ {
    let ends = (0..path.len()).filter(|at| path[*at] == b'/');
    ends.chain([path.len()]).map(|end| lowered(&path[..end]))
}

/// Those of `kept` that one of the paths `new` may meet, told from the
/// names alone: every one where a path of `new` has a letter beyond the
/// plain ones; else those that have such a letter, and those that differ
/// in case alone from a path of `new` or one above it, or lie beneath
/// such a spelling of a path of `new`.
pub(in crate::native) fn worth<'p>(
    new: &[&BString],
    kept: impl Iterator<Item = &'p BString>,
) -> Vec<&'p BString> {
    if new.iter().any(|path| !path.is_ascii()) {
        return kept.collect();
    }
    let whole: std::collections::HashSet<u64> = new.iter().map(|path| lowered(path)).collect();
    let above: std::collections::HashSet<u64> =
        new.iter().flat_map(|path| lowered_above(path)).collect();
    let near = |path: &&BString| {
        !path.is_ascii()
            || above.contains(&lowered(path))
            || lowered_above(path).any(|hash| whole.contains(&hash))
    };
    kept.filter(near).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file system that folds case, with the files `there`, and what
    /// was asked of it.
    #[derive(Default)]
    struct Folding {
        there: Vec<String>,
        asked: Vec<String>,
    }

    impl Folding {
        fn at(&self, dir: &[u8], name: &[u8]) -> Option<usize> {
            let path = [dir, name].join(&b"/"[..]);
            let path = String::from_utf8_lossy(&path).to_lowercase();
            let path = path.trim_start_matches('/');
            self.there
                .iter()
                .position(|there| there.to_lowercase() == path)
        }
    }

    impl Told for Folding {
        fn any(&mut self, dir: &[u8]) -> Res<bool> {
            self.asked
                .push(format!("any {}", String::from_utf8_lossy(dir)));
            Ok(true)
        }

        fn reaches(&mut self, dir: &[u8], name: &[u8]) -> Res<Option<File>> {
            self.asked
                .push(format!("reaches {}", String::from_utf8_lossy(name)));
            Ok(self.at(dir, name).map(|at| (0, at as u64)))
        }

        fn one(&mut self, _: &[u8], a: &[u8], b: &[u8]) -> Res<bool> {
            let text = |name: &[u8]| String::from_utf8_lossy(name).into_owned();
            self.asked.push(format!("one {} {}", text(a), text(b)));
            Ok(text(a).to_lowercase() == text(b).to_lowercase())
        }
    }

    fn names(paths: &[&str]) -> (Vec<BString>, Names) {
        let paths: Vec<BString> = paths.iter().map(|path| BString::from(*path)).collect();
        let names = Names::of(paths.iter());
        (paths, names)
    }

    /// What `path` meets among `names` where case is folded and nothing
    /// is on disk, as text, and what was asked.
    fn met(names: &mut Names, path: &str) -> (Vec<String>, Vec<String>) {
        let mut told = Folding::default();
        let met = names.meets(path.as_bytes(), &mut told).unwrap();
        let met = met.iter().map(|met| match met {
            Met::One(path) => format!("one {path}"),
            Met::Across(path) => format!("across {path}"),
        });
        (met.collect(), told.asked)
    }

    #[test]
    fn a_path_meets_the_paths_it_is_another_spelling_of_or_lies_across() {
        let (_, mut names) = names(&["a", "d/x", "d/sub/y", "keep"]);
        let mut met = |path: &str| met(&mut names, path).0;
        assert_eq!(met("A"), ["one a"]);
        assert_eq!(met("D/x"), ["one d/x"]);
        assert_eq!(met("d/X"), ["one d/x"]);
        // a file where a directory is needed, and a directory where a file is
        assert_eq!(met("A/x"), ["across a"]);
        assert_eq!(met("D"), ["across d/x"]);
        assert_eq!(met("d/SUB"), ["across d/sub/y"]);
        assert_eq!(met("d/X/z"), ["across d/x"]);
        // a new file in a directory spelled otherwise meets nothing
        assert!(met("D/new").is_empty());
    }

    #[test]
    fn nothing_is_asked_of_a_path_no_name_of_which_is_near_another() {
        let (_, mut plain) = names(&["a", "d/x", "d/sub/y", "keep"]);
        for path in ["b", "d/y", "d/sub/z", "new/a", "a", "d/x", "keep/under"] {
            let (met, asked) = met(&mut plain, path);
            assert!(met.is_empty() && asked.is_empty(), "{path}: {asked:?}");
        }
        // one question for the one name that is near, in its directory
        let (_, asked) = met(&mut plain, "d/SUB/z");
        assert_eq!(asked, ["any d", "one SUB sub"]);
    }

    #[test]
    fn the_names_of_a_directory_are_asked_once_what_they_reach_however_many_come() {
        let wide: Vec<String> = (0..50).map(|n| format!("d/\u{e9}{n}")).collect();
        let kept: Vec<&str> = wide.iter().map(String::as_str).chain(["d/x"]).collect();
        let (_, mut names) = names(&kept);
        // every path kept has its file
        let mut told = Folding {
            there: kept.iter().map(|path| (*path).to_owned()).collect(),
            asked: Vec::new(),
        };
        // a name of plain letters is near those with a letter beyond
        // them, and one with such a letter is near every name
        for new in 0..50 {
            let plain = format!("d/new{new}");
            assert!(names.meets(plain.as_bytes(), &mut told).unwrap().is_empty());
            let wide = format!("d/\u{e8}{new}");
            assert!(names.meets(wide.as_bytes(), &mut told).unwrap().is_empty());
        }
        let reaches = told
            .asked
            .iter()
            .filter(|asked| asked.starts_with("reaches"));
        // each of the fifty-one names kept once, and each name that comes once
        assert_eq!(reaches.count(), 51 + 100, "{:?}", told.asked);
        // a name that reaches nothing is asked about beside none that
        // reaches a file
        assert!(!told.asked.iter().any(|asked| asked.starts_with("one")));
        let met = names.meets("d/\u{c9}7".as_bytes(), &mut told).unwrap();
        assert_eq!(met, [Met::One(&BString::from(wide[7].as_str()))]);
    }

    #[test]
    fn the_paths_worth_keeping_are_those_a_new_path_may_meet() {
        let kept: Vec<BString> = ["a", "d/x", "d/sub/y", "keep", "w/\u{e9}", "A/under"]
            .iter()
            .map(|path| BString::from(*path))
            .collect();
        let worth_of = |new: &[&str]| -> Vec<String> {
            let new: Vec<BString> = new.iter().map(|path| BString::from(*path)).collect();
            let new: Vec<&BString> = new.iter().collect();
            let worth = worth(&new, kept.iter());
            worth.into_iter().map(|path| path.to_string()).collect()
        };
        assert_eq!(worth_of(&["other", "d/y"]), ["w/\u{e9}"]);
        assert_eq!(worth_of(&["A"]), ["a", "w/\u{e9}", "A/under"]);
        assert_eq!(worth_of(&["a/x"]), ["a", "w/\u{e9}"]);
        assert_eq!(worth_of(&["D/SUB"]), ["d/sub/y", "w/\u{e9}"]);
        assert_eq!(worth_of(&["\u{e9}"]).len(), kept.len());
    }
}
