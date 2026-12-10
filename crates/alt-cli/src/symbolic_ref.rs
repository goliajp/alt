//! `alt symbolic-ref`: read, set or delete a symbolic ref, as git does.

use std::io::Write;

use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// How many symbolic refs are followed one after another before the
/// chain is taken for none, as git stops.
const MOST_FOLLOWED: usize = 5;

#[derive(alt_args::Args)]
pub struct SymbolicRef {
    /// The symbolic ref: `HEAD`, or any ref
    #[arg(hint = none)]
    pub name: String,
    /// The ref to point it to; the ref is read where none is given
    #[arg(hint = none)]
    pub target: Option<String>,
    /// Print the ref by its short name: `main` for `refs/heads/main`
    #[arg(long)]
    pub short: bool,
    /// Say nothing where the ref is not symbolic, as where HEAD is
    /// detached; the status is 1 all the same
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Delete the symbolic ref
    #[arg(short = 'd', long, conflicts_with_all = ["target", "short", "no_recurse", "reason"])]
    pub delete: bool,
    /// Print the ref it points to, not the one at the end of a chain of
    /// symbolic refs
    #[arg(long)]
    pub no_recurse: bool,
    /// Why the ref is set
    #[arg(short = 'm', value_name = "REASON", hint = none)]
    pub reason: Option<String>,
}

impl SymbolicRef {
    /// Whether it sets or deletes a ref.
    pub fn writes(&self) -> bool {
        self.delete || self.target.is_some()
    }

    /// Reads the symbolic ref and prints where it points.
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let name = match self.name.as_str() {
            "HEAD" => at.head.as_str(),
            name => name,
        };
        let mut target = repo.symbolic_target(name)?;
        let mut followed = 1;
        while let Some(next) = target.as_ref().filter(|_| !self.no_recurse) {
            let Some(further) = repo.symbolic_target(&String::from_utf8_lossy(next))? else {
                break;
            };
            followed += 1;
            target = (followed <= MOST_FOLLOWED).then_some(further);
        }
        let Some(target) = target else {
            return Err(match self.quiet {
                true => crate::merge_base::no(),
                false => {
                    let said = format!("ref {} is not a symbolic ref", self.name);
                    crate::git_settings::fatal(said)
                }
            });
        };
        let target = String::from_utf8_lossy(&target).into_owned();
        let shown = match self.short {
            true => shortened(repo, &target)?,
            false => &target,
        };
        writeln!(out, "{shown}")?;
        Ok(())
    }
}

/// `full` by the shortest name that still names it alone, as git
/// shortens a ref: the first of git's ways of naming a ref, tried from
/// the last, by which no ref tried before names another.
fn shortened<'a>(repo: &Repository, full: &'a str) -> Res<&'a str> {
    shortened_by(full, |name| {
        Ok(repo.resolve_ref(name)?.is_some() || repo.symbolic_target(name)?.is_some())
    })
}

/// [`shortened`], where `is_ref` tells whether there is a ref of a name.
pub(crate) fn shortened_by<'a>(full: &'a str, is_ref: impl Fn(&str) -> Res<bool>) -> Res<&'a str> {
    let ways: [(&str, &str); 6] = [
        ("", ""),
        ("refs/", ""),
        ("refs/tags/", ""),
        ("refs/heads/", ""),
        ("refs/remotes/", ""),
        ("refs/remotes/", "/HEAD"),
    ];
    for (at, (front, back)) in ways.iter().enumerate().skip(1).rev() {
        let Some(short) = full
            .strip_prefix(front)
            .and_then(|rest| rest.strip_suffix(back))
        else {
            continue;
        };
        if short.is_empty() {
            continue;
        }
        let mut other = false;
        for (front, back) in &ways[..at] {
            other |= is_ref(&format!("{front}{short}{back}"))?;
        }
        if !other {
            return Ok(short);
        }
    }
    Ok(full)
}
