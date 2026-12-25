//! Create a new local project and publish it under an unused name.

use std::ffi::OsStr;
use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::machine::Failure;

use super::{Res, init};

pub fn create(
    parent: &Path,
    mut name: Option<String>,
    mut input: Option<impl BufRead>,
    prompt: &mut impl Write,
    out: &mut impl Write,
) -> Res<()> {
    loop {
        let name = match name.take() {
            Some(name) => name,
            None => ask(input.as_mut(), prompt)?,
        };
        if !valid_name(&name) {
            let message = format!("not a project directory name: {name:?}");
            if input.is_none() {
                return Err(Failure::usage(message).into());
            }
            writeln!(prompt, "{message}")?;
            continue;
        }
        let destination = parent.join(&name);
        match publish(parent, &destination) {
            Ok(()) => {
                crate::durable::sync_at(parent)?;
                writeln!(
                    out,
                    "Initialized empty alt repository in {}",
                    destination.join(".alt").display()
                )?;
                return Ok(());
            }
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::AlreadyExists) =>
            {
                let message = format!("{name:?} already exists");
                if input.is_none() {
                    return Err(Failure::refusal("already_exists", message).into());
                }
                writeln!(prompt, "{message}")?;
            }
            Err(error) => return Err(error),
        }
    }
}

fn valid_name(name: &str) -> bool {
    Path::new(name).file_name() == Some(OsStr::new(name))
        && !name.trim().is_empty()
        && !name.eq_ignore_ascii_case(".alt")
        && !name.eq_ignore_ascii_case(".git")
}

fn ask(input: Option<&mut impl BufRead>, prompt: &mut impl Write) -> Res<String> {
    let input =
        input.ok_or_else(|| Failure::usage("a project name is required: alt create <NAME>"))?;
    write!(prompt, "Project name: ")?;
    prompt.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    let name = line.trim_end_matches(['\r', '\n']);
    if name.trim().is_empty() {
        return Err(Failure::refusal("cancelled", "project creation cancelled").into());
    }
    Ok(name.to_owned())
}

fn publish(parent: &Path, destination: &Path) -> Res<()> {
    match destination.symlink_metadata() {
        Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    make(parent, destination)
}

/// Makes the project beside `destination` and moves it there whole, where
/// nothing came there meanwhile.
fn make(parent: &Path, destination: &Path) -> Res<()> {
    let staging = alt_os::temp::Builder::new()
        .prefix(".alt-create-")
        .owner_only()
        .tempdir_in(parent)?;
    let project = staging.path().join("project");
    init(Some(project.clone()), &mut io::sink())?;
    alt_os::fs::rename_exclusive(&project, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interactive_collision_prompts_for_an_unused_name() {
        let parent = alt_os::temp::tempdir().unwrap();
        std::fs::create_dir(parent.path().join("taken")).unwrap();
        let mut prompt = Vec::new();
        let mut out = Vec::new();
        create(
            parent.path(),
            Some("taken".into()),
            Some(&b"chosen\n"[..]),
            &mut prompt,
            &mut out,
        )
        .unwrap();
        assert_eq!(prompt, b"\"taken\" already exists\nProject name: ");
        assert!(parent.path().join("chosen/.alt").is_dir());
        assert_eq!(
            std::fs::read_dir(parent.path().join("taken"))
                .unwrap()
                .count(),
            0,
        );
    }

    #[test]
    fn a_directory_that_came_meanwhile_is_not_replaced() {
        let parent = alt_os::temp::tempdir().unwrap();
        let taken = parent.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        let refused = make(parent.path(), &taken).unwrap_err();
        let refused = refused.downcast_ref::<io::Error>().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 1);
    }

    #[test]
    fn an_empty_name_or_eof_cancels_project_creation() {
        for input in [&b"\n"[..], &b""[..]] {
            let parent = alt_os::temp::tempdir().unwrap();
            let mut prompt = Vec::new();
            let result = create(
                parent.path(),
                None,
                Some(input),
                &mut prompt,
                &mut Vec::new(),
            );
            assert_eq!(prompt, b"Project name: ");
            assert_eq!(
                result.unwrap_err().to_string(),
                "project creation cancelled"
            );
            assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 0);
        }
    }
}
