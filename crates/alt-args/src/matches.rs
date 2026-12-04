//! What a command line said, before it is read into typed fields.

/// The values of one argument or the members of one group.
#[derive(Clone)]
pub struct Matched {
    pub id: &'static str,
    /// a flag holds `true` or `false`; a group holds the ids of its members
    /// that appeared, one per appearance
    pub values: Vec<String>,
    /// given on the command line rather than filled in from a default
    pub(crate) explicit: bool,
}

/// One command level; the chosen subcommand is the next level.
pub struct Matches {
    pub(crate) name: &'static str,
    /// the ids of the arguments this level declares for every level below
    pub(crate) globals: Vec<&'static str>,
    pub(crate) entries: Vec<Matched>,
    pub(crate) subcommand: Option<Box<Matches>>,
    /// `--` was written among the words of this level
    pub(crate) dashed: bool,
    /// `--` was written where a positional is kept for the words after
    /// it, and none followed
    pub(crate) dashes_alone: bool,
    /// the id of each value given, in the order of the words
    pub(crate) order: Vec<&'static str>,
}

const CHECKED: &str = "values are checked while parsing";

impl Matches {
    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn entries(&self) -> &[Matched] {
        &self.entries
    }

    pub fn subcommand(&self) -> Option<&Matches> {
        self.subcommand.as_deref()
    }

    /// The subcommand level of a command that requires one.
    pub fn sub(&self) -> &Matches {
        self.subcommand().expect("a subcommand is required")
    }

    /// Whether `--` was written among the words of this level.
    pub fn dashed(&self) -> bool {
        self.dashed
    }

    /// Whether `--` was written with no word after it, where a positional
    /// is kept for those words: the only place the two dashes alone change
    /// what a command line says.
    pub fn dashes_alone(&self) -> bool {
        self.dashes_alone
    }

    /// The id of each value given on the command line, one per value and
    /// a flag's appearance, in the order of the words.
    pub fn order(&self) -> &[&'static str] {
        &self.order
    }

    pub(crate) fn entry(&self, id: &str) -> Option<&Matched> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub(crate) fn upsert(&mut self, matched: Matched) {
        match self.entries.iter_mut().find(|entry| entry.id == matched.id) {
            Some(entry) => *entry = matched,
            None => self.entries.push(matched),
        }
    }

    pub fn flag(&self, id: &str) -> bool {
        self.one(id) == Some("true")
    }

    /// How many times a counted flag was given.
    pub fn count(&self, id: &str) -> usize {
        self.all(id).len()
    }

    pub fn one(&self, id: &str) -> Option<&str> {
        self.all(id).first().map(String::as_str)
    }

    pub fn all(&self, id: &str) -> &[String] {
        self.entry(id).map_or(&[], |entry| &entry.values)
    }

    pub fn required<T, E>(&self, id: &str, parse: impl Fn(&str) -> Result<T, E>) -> T {
        self.optional(id, parse)
            .expect("a required argument is present")
    }

    pub fn optional<T, E>(&self, id: &str, parse: impl Fn(&str) -> Result<T, E>) -> Option<T> {
        self.one(id).map(|text| parse(text).ok().expect(CHECKED))
    }

    pub fn repeated<T, E>(&self, id: &str, parse: impl Fn(&str) -> Result<T, E>) -> Vec<T> {
        self.all(id)
            .iter()
            .map(|text| parse(text).ok().expect(CHECKED))
            .collect()
    }
}
