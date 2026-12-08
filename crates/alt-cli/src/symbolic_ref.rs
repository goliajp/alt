//! `alt symbolic-ref`: the branch a symbolic ref names.

use std::io::Write;

use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(alt_args::Args)]
pub struct SymbolicRef {
    /// The symbolic ref to read: `HEAD`
    #[arg(hint = none)]
    pub name: String,
    /// Print the branch by its short name: `main` for `refs/heads/main`
    #[arg(long)]
    pub short: bool,
    /// Say nothing where the ref is not symbolic, as where HEAD is
    /// detached; the status is 1 all the same
    #[arg(short = 'q', long)]
    pub quiet: bool,
}

impl SymbolicRef {
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let branch = match self.name.as_str() {
            "HEAD" => repo.branch_of(&at.head)?,
            _ => None,
        };
        let Some(branch) = branch else {
            return Err(match self.quiet {
                true => crate::merge_base::no(),
                false => {
                    let said = format!("ref {} is not a symbolic ref", self.name);
                    crate::git_settings::fatal(said)
                }
            });
        };
        if !self.short {
            out.write_all(b"refs/heads/")?;
        }
        out.write_all(&branch)?;
        out.write_all(b"\n")?;
        Ok(())
    }
}
