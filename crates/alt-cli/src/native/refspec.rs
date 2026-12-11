//! The refspecs a fetch goes by: `[+]<src>[:<dst>]`, with a `*` in both
//! sides or in neither.

use super::Res;

/// A parsed refspec. Only the wildcard form `<prefix>*<suffix>:<prefix>*<suffix>`
/// and exact forms are taken: the default `+refs/heads/*:refs/remotes/<name>/*`,
/// pairs a user gives, and a source alone, which fetches what it names and
/// writes no ref of it.
pub(super) struct RefSpec {
    /// `+` allows non-fast-forward (mirrored from git; the local
    /// `commit_refs` force gate still applies for branches the policy
    /// covers).
    pub(super) force: bool,
    src_prefix: String,
    src_suffix: String,
    /// `None` for a refspec of a source alone
    dst: Option<(String, String)>,
    /// `true` iff this is a wildcard refspec (`*` appears in both sides).
    wildcard: bool,
}

impl RefSpec {
    pub(super) fn parse(s: &str) -> Res<Self> {
        let (force, rest) = match s.strip_prefix('+') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let (src, dst) = match rest.split_once(':') {
            Some((src, dst)) => (src, Some(dst)),
            None => (rest, None),
        };
        let src_star = src.find('*');
        let dst = match dst.filter(|dst| !dst.is_empty()) {
            None => None,
            Some(dst) => match (src_star.is_some(), dst.find('*')) {
                (true, Some(di)) => Some((dst[..di].to_owned(), dst[di + 1..].to_owned())),
                (false, None) => Some((local_name(dst), String::new())),
                _ => {
                    let said = format!("malformed refspec '{s}': wildcard must be on both sides");
                    return Err(said.into());
                }
            },
        };
        let (src_prefix, src_suffix) = match src_star {
            Some(si) => (src[..si].to_owned(), src[si + 1..].to_owned()),
            None => (src.to_owned(), String::new()),
        };
        Ok(RefSpec {
            force,
            wildcard: src_star.is_some(),
            src_prefix,
            src_suffix,
            dst,
        })
    }

    /// Each of `given`, parsed.
    pub(super) fn all(given: &[String]) -> Res<Vec<Self>> {
        given.iter().map(|s| Self::parse(s)).collect()
    }

    /// Whether the spec writes a ref here of what it fetches: git follows
    /// the tags of a fetch where one does.
    pub(super) fn writes(&self) -> bool {
        self.dst.is_some()
    }

    /// Whether the spec has a `*`.
    pub(super) fn is_wildcard(&self) -> bool {
        self.wildcard
    }

    /// The spec with a short name of its source made the full name of
    /// the ref of `server_refs` it names, as git finds it.
    pub(super) fn named_in(self, server_refs: &[alt_wire::RefRecord]) -> Self {
        let short = &self.src_prefix;
        if self.wildcard || short.starts_with("refs/") || short == "HEAD" {
            return self;
        }
        let rules = ["refs/", "refs/tags/", "refs/heads/", "refs/remotes/"];
        let named = rules.iter().map(|at| format!("{at}{short}"));
        let found = named
            .chain([format!("refs/remotes/{short}/HEAD")])
            .find(|full| server_refs.iter().any(|r| &r.name == full));
        match found {
            Some(src_prefix) => Self { src_prefix, ..self },
            None => self,
        }
    }

    /// What the spec names of the ref `server_ref`, `None` where it names
    /// none of it: the part `*` stands for, or nothing.
    fn matched<'a>(&self, server_ref: &'a str) -> Option<&'a str> {
        if !self.wildcard {
            return (server_ref == self.src_prefix).then_some("");
        }
        // a pattern stands for refs, which HEAD is not
        if server_ref == "HEAD" {
            return None;
        }
        server_ref
            .strip_prefix(&self.src_prefix)?
            .strip_suffix(&self.src_suffix)
    }

    /// Whether the spec fetches the server ref `server_ref`.
    pub(super) fn selects(&self, server_ref: &str) -> bool {
        self.matched(server_ref).is_some()
    }

    /// Map a server ref name to its local destination, or `None` if the
    /// ref doesn't match this spec or the spec writes no ref of it.
    pub(super) fn map(&self, server_ref: &str) -> Option<String> {
        let mid = self.matched(server_ref)?;
        let (prefix, suffix) = self.dst.as_ref()?;
        Some(format!("{prefix}{mid}{suffix}"))
    }

    /// The source of a spec with no `*`, as it was given where no ref of
    /// the remote has that name: git's name of the ref it could not find.
    pub(super) fn exact_source(&self) -> Option<&str> {
        (!self.wildcard).then_some(self.src_prefix.as_str())
    }

    /// The server ref the local ref `local` would be fetched from by this
    /// spec, or `None` if it is none this spec writes.
    pub(super) fn source_of(&self, local: &str) -> Option<String> {
        let (prefix, suffix) = self.dst.as_ref()?;
        if !self.wildcard {
            return (local == prefix).then(|| self.src_prefix.clone());
        }
        let mid = local
            .strip_prefix(prefix.as_str())?
            .strip_suffix(suffix.as_str())?;
        Some(format!("{}{}{}", self.src_prefix, mid, self.src_suffix))
    }
}

/// The ref here a destination with no `*` names, as git reads it: a
/// full name as it is, `heads/`, `tags/` and `remotes/` under `refs/`,
/// anything else a branch.
fn local_name(dst: &str) -> String {
    let under_refs = ["heads/", "tags/", "remotes/"];
    match () {
        _ if dst.starts_with("refs/") => dst.to_owned(),
        _ if under_refs.iter().any(|at| dst.starts_with(at)) => format!("refs/{dst}"),
        _ => format!("refs/heads/{dst}"),
    }
}

/// Whether `short` names the ref `full` by git's rules of what a short
/// name stands for.
pub(super) fn names(short: &str, full: &str) -> bool {
    let rules = ["", "refs/", "refs/tags/", "refs/heads/", "refs/remotes/"];
    rules.iter().any(|at| format!("{at}{short}") == full)
        || full
            .strip_suffix("/HEAD")
            .and_then(|r| r.strip_prefix("refs/remotes/"))
            == Some(short)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canonical wildcard refspec maps `refs/heads/<X>` →
    /// `refs/remotes/<remote>/<X>` for any branch name `<X>`.
    #[test]
    fn refspec_wildcard_maps_heads_to_remote_tracking() {
        let spec = RefSpec::parse("+refs/heads/*:refs/remotes/origin/*").unwrap();
        assert!(spec.wildcard);
        assert_eq!(
            spec.map("refs/heads/main").as_deref(),
            Some("refs/remotes/origin/main")
        );
        assert_eq!(
            spec.map("refs/heads/feature/x").as_deref(),
            Some("refs/remotes/origin/feature/x")
        );
        // out of scope: tags don't match a heads-only spec
        assert_eq!(spec.map("refs/tags/v1"), None);
        // out of scope: a ref that doesn't share the prefix
        assert_eq!(spec.map("HEAD"), None);
        assert_eq!(
            spec.source_of("refs/remotes/origin/x").as_deref(),
            Some("refs/heads/x")
        );
    }

    /// An exact (non-wildcard) refspec maps exactly one ref name; anything
    /// else returns `None`.
    #[test]
    fn refspec_exact_match_is_one_to_one() {
        let spec = RefSpec::parse("refs/heads/main:refs/remotes/origin/main").unwrap();
        assert!(!spec.wildcard);
        assert_eq!(
            spec.map("refs/heads/main").as_deref(),
            Some("refs/remotes/origin/main")
        );
        assert_eq!(spec.map("refs/heads/dev"), None);
    }

    /// A source alone fetches what it names and writes no ref of it.
    #[test]
    fn refspec_of_a_source_alone_selects_and_writes_nothing() {
        let spec = RefSpec::parse("refs/heads/main").unwrap();
        assert!(spec.selects("refs/heads/main") && !spec.selects("refs/heads/dev"));
        assert_eq!(spec.map("refs/heads/main"), None);
        assert_eq!(spec.source_of("refs/heads/main"), None);
        let spec = RefSpec::parse("+refs/heads/*").unwrap();
        assert!(spec.force && spec.selects("refs/heads/x"));
    }

    /// A destination with no `*` is the ref git makes of it.
    #[test]
    fn refspec_destination_is_the_ref_git_makes_of_it() {
        let map = |spec: &str| RefSpec::parse(spec).unwrap().map("refs/heads/main");
        assert_eq!(
            map("refs/heads/main:main").as_deref(),
            Some("refs/heads/main")
        );
        assert_eq!(
            map("refs/heads/main:tags/t").as_deref(),
            Some("refs/tags/t")
        );
        assert_eq!(
            map("refs/heads/main:remotes/o/m").as_deref(),
            Some("refs/remotes/o/m")
        );
        assert_eq!(map("refs/heads/main:refs/x").as_deref(), Some("refs/x"));
        assert_eq!(map("refs/heads/main:"), None);
        assert!(!RefSpec::parse("refs/heads/main:").unwrap().writes());
        assert!(!RefSpec::parse("+refs/*:refs/r/*").unwrap().selects("HEAD"));
    }

    /// A short name stands for the refs git's rules make of it.
    #[test]
    fn a_short_name_names_what_git_finds_by_it() {
        assert!(names("main", "refs/heads/main") && names("refs/heads/main", "refs/heads/main"));
        assert!(names("heads/main", "refs/heads/main") && names("o", "refs/remotes/o/HEAD"));
        assert!(!names("main", "refs/heads/mainline") && !names("ain", "refs/heads/main"));
    }

    /// A wildcard on one side only is a typed error, not a silent miss.
    #[test]
    fn refspec_malformed_input_is_rejected() {
        assert!(RefSpec::parse("refs/heads/*:refs/remotes/origin/main").is_err());
        assert!(RefSpec::parse("refs/heads/main:refs/remotes/origin/*").is_err());
    }
}
