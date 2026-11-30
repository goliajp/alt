//! What a checkout found where it brings its paths, sorted by what each
//! thing is to it: what stops it, and what gives way.

use super::super::*;

/// What a file found in the working tree is to the checkout that meets it.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub(super) enum Found {
    /// the file of a tracked path, under another spelling
    Tracked,
    /// a file nothing tracks and no rule hides
    Untracked,
    Ignored,
}

/// What is where a path that comes is to be, or above it.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub(super) enum There {
    /// nothing, or the file of a tracked path that leaves for this
    /// spelling of its name
    Free,
    /// a directory, which `keeps` what does not give way or holds
    /// nothing but what does
    Directory {
        keeps: bool,
    },
    File(Found),
}

/// What stands where a checkout brings its paths.
#[derive(Default, Clone, Debug)]
pub(in crate::native) struct Standing {
    /// the files nothing tracks or ignores: they stop the checkout
    pub(in crate::native) files: Vec<BString>,
    /// the directories that hold such files, where a file comes
    pub(in crate::native) directories: Vec<BString>,
    /// the paths that come where the file of another tracked path is,
    /// reached under another spelling of its name: that path stays, or
    /// leaves for a name that is not this one to git. They stop the
    /// checkout
    shared: Vec<BString>,
    /// the ignored files where a path that comes needs a directory: they
    /// give way, as in git
    pub(in crate::native) given_way: Vec<BString>,
}

impl Standing {
    pub(in crate::native) fn gives_way(&self, path: &[u8]) -> bool {
        self.given_way.iter().any(|given| given.as_slice() == path)
    }

    /// The first file that stops the checkout by itself: one nothing
    /// tracks, or the file of another tracked path.
    pub(in crate::native) fn stops(&self) -> Option<&BString> {
        self.files.first().or(self.shared.first())
    }

    /// The paths that come where the file of another tracked path is.
    pub(in crate::native) fn shared(&self) -> &[BString] {
        &self.shared
    }

    /// Whether what is at `at` is sorted already.
    pub(super) fn knows(&self, at: &BString) -> bool {
        self.files.contains(at) || self.given_way.contains(at)
    }

    /// Sorts what is `there` at `at`: the path that comes, or the step
    /// `above` it that is no directory.
    pub(super) fn sort(&mut self, at: BString, above: bool, there: There) {
        match there {
            There::Free | There::Directory { keeps: false } => {}
            There::Directory { keeps: true } => self.directories.push(at),
            There::File(Found::Untracked) => self.files.push(at),
            There::File(Found::Tracked) if !above => self.shared.push(at),
            There::File(Found::Ignored) if above => self.given_way.push(at),
            // an ignored file at the path is written over, as by git; the
            // file of a tracked path above it is refused as a name that
            // meets another
            There::File(Found::Ignored | Found::Tracked) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What stands where `come` are brought beside the tracked paths
    /// `stay`, on a file system to which two names are one file where
    /// `one_file` says so, and nothing else is there.
    fn standing(stay: &[&str], come: &[&str], one_file: fn(&str, &str) -> bool) -> Standing {
        let mut standing = Standing::default();
        for path in come.iter().filter(|path| !stay.contains(path)) {
            let there = match stay.iter().any(|kept| one_file(path, kept)) {
                true => There::File(Found::Tracked),
                false => There::Free,
            };
            standing.sort(BString::from(*path), false, there);
        }
        standing
    }

    fn folded(a: &str, b: &str) -> bool {
        a.eq_ignore_ascii_case(b)
    }

    #[test]
    fn a_path_that_comes_where_the_file_of_one_that_stays_is_stops_the_checkout() {
        let found = standing(&["a", "keep"], &["A", "new"], folded);
        assert_eq!(found.stops(), Some(&BString::from("A")));
        assert_eq!(found.shared(), [BString::from("A")]);
        assert!(found.files.is_empty() && found.directories.is_empty());
        // where the two names are two files nothing stops it
        let apart = standing(&["a", "keep"], &["A", "new"], |a, b| a == b);
        assert_eq!(apart.stops(), None);
    }

    #[test]
    fn what_is_found_stops_the_checkout_or_gives_way_by_what_it_is() {
        let at = || BString::from("p");
        let sorted = |above, there| {
            let mut standing = Standing::default();
            standing.sort(at(), above, there);
            standing
        };
        for above in [false, true] {
            let untracked = sorted(above, There::File(Found::Untracked));
            assert_eq!(untracked.stops(), Some(&at()));
            assert_eq!(sorted(above, There::Free).stops(), None);
            let kept = sorted(above, There::Directory { keeps: true });
            assert_eq!((kept.stops(), &kept.directories[..]), (None, &[at()][..]));
            let hollow = sorted(above, There::Directory { keeps: false });
            assert!(hollow.directories.is_empty() && hollow.stops().is_none());
        }
        // the file of a tracked path stops it at the path that comes
        assert_eq!(
            sorted(false, There::File(Found::Tracked)).stops(),
            Some(&at())
        );
        assert_eq!(sorted(true, There::File(Found::Tracked)).stops(), None);
        // an ignored file gives way above the path, and is written over at it
        let above = sorted(true, There::File(Found::Ignored));
        assert!(above.gives_way(b"p") && above.knows(&at()) && above.stops().is_none());
        let at_it = sorted(false, There::File(Found::Ignored));
        assert!(!at_it.gives_way(b"p") && at_it.stops().is_none());
    }
}
