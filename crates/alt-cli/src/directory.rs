//! `-C <dir>` before the command: the command runs as if started in `dir`.

use std::ffi::OsString;

use crate::daemon::Response;
use crate::machine::Failure;

/// Enters each directory a `-C` before the command names, one after the
/// other so that a relative one is taken from the one before it, and
/// gives the arguments without them. An empty name is no directory, as
/// for git.
pub fn enter(mut args: Vec<OsString>) -> Result<Vec<OsString>, Response> {
    let mut at = 1;
    while let Some(word) = args.get(at) {
        match word.to_str() {
            Some("-C") if at + 1 < args.len() => {
                let dir = args.remove(at + 1);
                args.remove(at);
                if dir.is_empty() {
                    continue;
                }
                if let Err(error) = std::env::set_current_dir(&dir) {
                    let dir = dir.to_string_lossy();
                    let said = format!("cannot change to '{dir}': {}", reason(&error));
                    let failure = Failure {
                        exit_code: 128,
                        ..Failure::refusal("execution_error", said)
                    };
                    return Err(failure.response(false, None));
                }
            }
            Some("--workspace" | "--request-id") => at += 2,
            Some(option) if option.starts_with('-') && option != "-C" => at += 1,
            _ => break,
        }
    }
    Ok(args)
}

/// What the system says of `error`, without the number std adds to it.
fn reason(error: &std::io::Error) -> String {
    let said = error.to_string();
    match said.split_once(" (os error") {
        Some((reason, _)) => reason.to_owned(),
        None => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_a_directory_before_the_command_is_taken() {
        // nothing here names a directory to enter: the process stays where it is
        let kept = [
            &["alt", "status"][..],
            &["alt", "log", "-C", "x"],
            &["alt", "--workspace", "-C", "status"],
            &["alt", "-C"],
        ];
        for args in kept {
            assert_eq!(enter(words(args)).ok(), Some(words(args)));
        }
        let emptied = enter(words(&[
            "alt",
            "-C",
            "",
            "--workspace",
            "w",
            "-C",
            "",
            "log",
        ]));
        assert_eq!(
            emptied.ok(),
            Some(words(&["alt", "--workspace", "w", "log"]))
        );
    }

    #[test]
    fn a_directory_that_is_not_there_is_refused_as_git_refuses_it() {
        let refused = enter(words(&["alt", "-C", "/nowhere/at/all", "status"])).unwrap_err();
        assert_eq!(refused.exit_code, 128);
        assert_eq!(
            String::from_utf8(refused.stderr).unwrap(),
            "fatal: cannot change to '/nowhere/at/all': No such file or directory\n"
        );
    }
}
