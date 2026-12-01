//! A refusal in git's own words.

use super::*;

/// The failure of a command that changed nothing and says `text` of it,
/// which is written as it is: the lines git writes, each with its own
/// `error:` or `fatal:`. The command ends with `code`.
pub(crate) fn refused(text: &str, code: u8) -> Box<dyn std::error::Error> {
    if let Err(e) = crate::diagnostics::emit(text.as_bytes()) {
        return e.into();
    }
    let first = text.lines().next().unwrap_or_default();
    let first = first
        .strip_prefix("error: ")
        .or_else(|| first.strip_prefix("fatal: "))
        .unwrap_or(first);
    let refusal = crate::machine::Failure::refusal(crate::machine::REFUSED_AS_SAID, first);
    Box::new(crate::machine::Failure {
        exit_code: code,
        ..refusal
    })
}

/// Whether `error` is the refusal of a command that changed nothing.
pub(crate) fn changed_nothing(error: &(dyn std::error::Error + 'static)) -> bool {
    let refusal = error.downcast_ref::<crate::machine::Failure>();
    refusal.is_some_and(|refusal| refusal.outcome == "not_applied")
}

/// `error` with `hint` said after it, where it is the refusal of a
/// command that changed nothing while something is under way: the hint
/// says that it still is, and how it goes on or is left.
pub(crate) fn hinted(error: Box<dyn std::error::Error>, hint: &str) -> Box<dyn std::error::Error> {
    let mut refusal = match error.downcast::<crate::machine::Failure>() {
        Ok(refusal) if refusal.outcome == "not_applied" => refusal,
        Ok(other) => return other,
        Err(other) => return other,
    };
    if refusal.kind != crate::machine::REFUSED_AS_SAID {
        refusal.message = format!("{}\nhint: {hint}", refusal.message);
    } else if let Err(e) = crate::diagnostics::emit(format!("hint: {hint}\n").as_bytes()) {
        return e.into();
    }
    refusal
}

/// Why `alt checkout <name>` checks nothing out where `name` is a commit
/// and no branch: git leaves HEAD at the commit itself, on no branch,
/// which a store does not have. Says how a branch is made there.
pub(crate) fn no_branch_at(name: &str) -> Box<dyn std::error::Error> {
    let said = format!(
        "invalid reference: {name}: it names a commit and no branch, and a commit is checked \
         out on a branch only; `alt switch -c <new-branch> {name}` makes one at it"
    );
    crate::machine::Failure::refusal("precondition_failed", said).into()
}

/// git's lines for the files at `paths` that a command it calls `verb`
/// would write over, with `advice` on what to do first.
pub(super) fn overwritten(what: &str, paths: &[BString], verb: &str, advice: &str) -> String {
    let mut said = format!("error: {what} would be overwritten by {verb}:\n");
    for path in paths {
        said.push_str(&format!("\t{path}\n"));
    }
    said.push_str(advice);
    said.push('\n');
    said
}

/// git's lines for the directories at `paths`, which a file would take
/// the place of while they hold files nothing tracks.
pub(super) fn losing(paths: &[BString]) -> String {
    let mut said =
        "error: Updating the following directories would lose untracked files in them:\n"
            .to_owned();
    for path in paths {
        said.push_str(&format!("\t{path}\n"));
    }
    said.push('\n');
    said
}

/// git's lines for what stands, tracked by nothing, in the way of the
/// command `words` name: the directories a file would take the place
/// of, then the files.
pub(super) fn standing(standing: &checkout_plan::Standing, words: &switch::Words) -> String {
    let mut said = String::new();
    if !standing.directories.is_empty() {
        said.push_str(&losing(&standing.directories));
    }
    if !standing.files.is_empty() {
        let what = "The following untracked working tree files";
        let files = &standing.files;
        said.push_str(&overwritten(what, files, words.verb, words.move_first));
    }
    said
}

/// git's refusal to write over what is not committed at `paths`, for the
/// command it calls `verb`, with `advice` on what to do first: ended as
/// git 2.56 ends a stash it does not bring back for that.
pub(super) fn would_overwrite(
    what: &str,
    paths: &[BString],
    verb: &str,
    advice: &str,
) -> Box<dyn std::error::Error> {
    let said = overwritten(what, paths, verb, advice);
    refused(&format!("{said}Aborting\n"), 128)
}
