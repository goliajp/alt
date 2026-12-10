//! `alt symbolic-ref <name> <ref>` and `alt symbolic-ref -d <name>`: a
//! symbolic ref set or deleted, as git sets and deletes one.

use super::*;
use crate::git_settings::fatal;
use crate::symbolic_ref::SymbolicRef;

/// Whether git takes `name` for the name of a ref, one of a single level
/// among them.
fn ref_name_ok(name: &str) -> bool {
    let bad_byte = |b: u8| b < 0x20 || b == 0x7f || b" ~^:?*[\\".contains(&b);
    !(name.is_empty()
        || name == "@"
        || name.ends_with(['/', '.'])
        || name.ends_with(".lock")
        || name.contains("..")
        || name.contains("@{")
        || name.bytes().any(bad_byte)
        || name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.')))
}

impl NativeRepo<'_> {
    /// Points the symbolic ref `args` names at the ref it gives, or
    /// deletes it with `-d`. `HEAD` is the HEAD of this workspace.
    pub fn symbolic_ref(&mut self, args: &SymbolicRef) -> Res<()> {
        let given = args.name.as_str();
        let name = match given {
            "HEAD" => self.head_ref.clone(),
            name => name.to_owned(),
        };
        let old = self.store.refs.get(&name).cloned();
        // what git keeps of its own HEAD holds for that of every workspace
        let head = workspace::is_workspace_head(given);
        let new = match &args.target {
            None if head => {
                return Err(fatal(format!("deleting '{given}' is not allowed")));
            }
            None => match old {
                Some(RefTarget::Symbolic(_)) => None,
                _ => return Err(fatal(format!("Cannot delete {given}, not a symbolic ref"))),
            },
            Some(target) if head && !target.starts_with("refs/") => {
                return Err(fatal(format!("Refusing to point {given} outside of refs/")));
            }
            Some(target) if !ref_name_ok(target) => {
                let said = format!("Refusing to set '{given}' to invalid ref '{target}'");
                return Err(fatal(said));
            }
            Some(target) => Some(RefTarget::Symbolic(target.clone())),
        };
        self.commit_refs("symbolic-ref", &[RefChange { name, old, new }])?;
        Ok(())
    }
}
