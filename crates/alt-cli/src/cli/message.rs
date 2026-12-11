//! The message `commit` is given on its command line.

use super::*;

/// Refuses `-m` with `-F`, as git does before it reads the cleanup the
/// command line names.
pub(super) fn one_source(args: &crate::commit_args::Commit) -> Res<()> {
    if args.file.is_some() && !args.message.is_empty() {
        let said = "options '-m' and '-F' cannot be used together";
        return Err(crate::git_settings::fatal(said.to_owned()));
    }
    Ok(())
}

/// The message the command line gives, as git puts it together: the text
/// of `-F`, or each `-m` as a paragraph of its own; `None` where neither
/// is given.
pub(super) fn given(
    args: &crate::commit_args::Commit,
    repo: &crate::native::NativeRepo,
) -> Res<Option<String>> {
    let Some(file) = &args.file else {
        let mut message = String::new();
        for given in &args.message {
            if !message.is_empty() {
                message.push('\n');
            }
            message.push_str(given);
            if !message.is_empty() && !message.ends_with('\n') {
                message.push('\n');
            }
        }
        return Ok((!args.message.is_empty()).then_some(message));
    };
    let read = match file.as_str() {
        "-" => {
            let mut text = Vec::new();
            std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut text).map(|_| text)
        }
        file => std::fs::read(file),
    };
    let text = read.map_err(|error| {
        // git's words for the error, without the number rust adds
        let error = error.to_string();
        let error = error.split(" (os error").next().unwrap_or_default();
        let named = repo.named_from_top(file);
        crate::git_settings::fatal(format!("could not read log file '{named}': {error}"))
    })?;
    let text = String::from_utf8(text).map_err(|_| "the commit message is not UTF-8")?;
    Ok(Some(text))
}
