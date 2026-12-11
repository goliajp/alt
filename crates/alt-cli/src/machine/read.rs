//! Reading the command line into a command, and what a line that is not
//! understood ends with.

use std::ffi::OsString;

use alt_args::{ErrorKind, Matches, Parser};
use alt_json::json;

use super::{Failure, Parsed, hex};
use crate::{cli::Cli, daemon::Response};

/// Parse without exiting or writing to inherited streams. An error path keeps
/// non-UTF-8 argument bytes distinct from the display string.
pub fn parse(args: Vec<OsString>) -> Result<Parsed, Response> {
    let json_mode = args
        .iter()
        .take_while(|a| *a != "--")
        .any(|a| a == "--json");
    let mut words = Vec::with_capacity(args.len());
    for (index, arg) in args.into_iter().enumerate() {
        match arg.into_string() {
            Ok(word) => words.push(word),
            Err(arg) => {
                let mut failure = Failure::usage("non-UTF-8 arguments are not supported");
                failure.kind = "unsupported_path";
                *failure.details = json!({
                    "argument_index": index,
                    "bytes_hex": hex(arg.as_encoded_bytes()),
                    "encoding": "os_bytes",
                });
                return Err(failure.response(json_mode, None));
            }
        }
    }
    let words = crate::log_count::with_count_option(words);
    let matches = alt_args::parse(Cli::command(), words).map_err(|error| match error.kind {
        ErrorKind::Help | ErrorKind::Version => Response {
            exit_code: 0,
            stdout: error.to_string().into_bytes(),
            stderr: Vec::new(),
        },
        ErrorKind::Usage => misread(&error, json_mode),
    })?;
    Ok(Parsed {
        cli: Cli::from_matches(&matches),
        json: matches_json(&matches),
        matches,
    })
}

/// What a command line the parser cannot read ends with: the parser's
/// words and the usage as they are, as git writes its own, or the usage
/// failure as JSON.
fn misread(error: &alt_args::Error, json_mode: bool) -> Response {
    let failure = match &error.unknown {
        Some(unknown) if walks(&unknown.command) => Failure {
            exit_code: 128,
            ..Failure::usage(format!(
                "fatal: unrecognized argument: {}\n",
                unknown.option
            ))
        },
        _ => Failure::usage(error.to_string()),
    };
    if json_mode {
        return failure.response(true, None);
    }
    let mut stderr = failure.message.into_bytes();
    if stderr.last() != Some(&b'\n') {
        stderr.push(b'\n');
    }
    Response {
        exit_code: failure.exit_code,
        stdout: Vec::new(),
        stderr,
    }
}

/// Whether `command` is one git hands the options it does not know to its
/// walk of the history, which ends with 128 and names the option.
fn walks(command: &str) -> bool {
    let mut names = command.split(' ').skip(1);
    let first = names.next();
    names.next().is_none() && matches!(first, Some("log" | "show" | "reflog"))
}

pub(super) fn matches_json(matches: &Matches) -> bool {
    matches.flag("json") || matches.subcommand().is_some_and(matches_json)
}
