//! Where `alt rev-parse` says the repository and the working tree are.

use std::io::Write;
use std::path::{Component, Path, PathBuf};

use alt_repo::Repository;

use super::{Res, RevParse};
use crate::native::pathspec::Place;

/// `to` as it is named from the directory `from`; both are absolute.
fn relative(from: &Path, to: &Path) -> PathBuf {
    let (from, to): (Vec<Component>, Vec<Component>) =
        (from.components().collect(), to.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut named: PathBuf = from[shared..].iter().map(|_| "..").collect();
    named.extend(&to[shared..]);
    match named.as_os_str().is_empty() {
        true => PathBuf::from("."),
        false => named,
    }
}

impl RevParse {
    /// The line the option `id` prints about where the repository is;
    /// nothing for an option that prints none of its own.
    pub(super) fn place(
        &self,
        out: &mut impl Write,
        repo: &Repository,
        at: &Place,
        id: &str,
    ) -> Res<()> {
        let here = at.root.join(&at.prefix);
        let format = self.path_format.as_deref();
        // a directory by the rule of its option where no format is asked for
        let dir = |path: &Path, by_default: bool| -> String {
            let from_here = match format {
                Some("relative") => true,
                Some(_) => false,
                None => by_default,
            };
            match from_here {
                true => relative(&here, path).display().to_string(),
                false => path.display().to_string(),
            }
        };
        // every workspace shares the directory of the repository and has
        // one of its own under it
        let shared = repo.git_dir();
        let own = match at.head.strip_suffix("/HEAD") {
            Some(workspace) => shared.join(workspace),
            None => shared.to_owned(),
        };
        let in_workspace = own != shared;
        match id {
            "show_toplevel" => {
                // the tree from where the command runs ends in a slash, as for git
                let slash = if format == Some("relative") { "/" } else { "" };
                writeln!(out, "{}{slash}", dir(&at.root, false))?;
            }
            "show_git_dir" => {
                let at_root = at.prefix.is_empty() && own.parent() == Some(at.root.as_path());
                writeln!(out, "{}", dir(&own, at_root))?;
            }
            "absolute_git_dir" => writeln!(out, "{}", own.display())?,
            "git_common_dir" => writeln!(out, "{}", dir(shared, !in_workspace))?,
            "show_prefix" => {
                let slash = if at.prefix.is_empty() { "" } else { "/" };
                writeln!(out, "{}{slash}", at.prefix)?;
            }
            "is_inside_work_tree" => writeln!(out, "true")?,
            _ => {}
        }
        Ok(())
    }
}
