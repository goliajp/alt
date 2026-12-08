//! The files that stand where a stash entry brings a path the index
//! has not. None gives way: one that nothing tracks is refused as git
//! refuses it, and one that an ignore rule hides, which git writes
//! over, is kept as well.

use super::super::*;

impl NativeRepo<'_> {
    /// Refuses the entry that the files at `in_the_way` stop.
    pub(super) fn ensure_none_in_the_way(&self, in_the_way: Vec<BString>) -> Res<()> {
        let mut rules = self.rules();
        let mut hidden = Vec::new();
        for path in &in_the_way {
            hidden.push(self.rule_hides(path, &mut rules)?);
        }
        let mut hidden = hidden.into_iter();
        let (ignored, plain): (Vec<BString>, Vec<BString>) = in_the_way
            .into_iter()
            .partition(|_| hidden.next() == Some(true));
        if !plain.is_empty() {
            return Err(said::would_overwrite(
                "The following untracked working tree files",
                &plain,
                "merge",
                "Please move or remove them before you merge.",
            ));
        }
        if ignored.is_empty() {
            return Ok(());
        }
        let listed: String = ignored.iter().map(|path| format!("\t{path}\n")).collect();
        let said = format!(
            "error: the stash entry brings files where ignored files are, which are not written over:\n{listed}hint: move or remove them, and give the command again\n"
        );
        Err(said::refused(&said, 1))
    }
}
