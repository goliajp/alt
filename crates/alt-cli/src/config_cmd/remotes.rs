//! The remotes of a store, read and written as git reads and writes its
//! `remote.<name>.*` variables. The store keeps each remote in a file of
//! its own under `remotes/`, and what such a file says of a remote stands
//! over what the configuration says of it.

use std::borrow::Cow;
use std::path::PathBuf;

use alt_git_config::{Config, Entry};
use alt_repo::Repository;

use super::{Res, Several};

/// The variables of a remote that its file holds.
const HELD: [&str; 3] = ["url", "pushurl", "fetch"];

/// `cfg` with the variables of each remote the store has read from its
/// file: where the configuration names the remote too, in the place of
/// what it says of it, as git lists it there; after the rest otherwise.
pub(super) fn with_remotes<'a>(repo: &Repository, cfg: Cow<'a, Config>) -> Res<Cow<'a, Config>> {
    if !repo.is_native() {
        return Ok(cfg);
    }
    let dir = repo.git_dir().join("remotes");
    let listed = match std::fs::read_dir(&dir) {
        Ok(listed) => listed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(cfg),
        Err(e) => return Err(e.into()),
    };
    let mut names = Vec::new();
    for found in listed {
        let name = found?.file_name().into_string();
        names.push(name.map_err(|_| "non-utf8 remote name")?);
    }
    if names.is_empty() {
        return Ok(cfg);
    }
    names.sort();
    let mut held: Vec<(&str, Vec<Entry>)> = Vec::new();
    for name in &names {
        let body = std::fs::read_to_string(dir.join(name))?;
        let mut vars = Vec::new();
        for (key, value) in body.lines().filter_map(|line| line.split_once('=')) {
            let key = key.trim();
            if HELD.contains(&key) {
                vars.push(variable(name, key, value.trim()));
            }
        }
        held.push((name, vars));
    }
    let in_file = |e: &Entry| {
        let named = e.subsection.as_ref().filter(|_| e.section == "remote");
        let named = named.filter(|_| HELD.contains(&e.key.as_str()));
        named.and_then(|s| held.iter().position(|(n, _)| n.as_bytes() == &s[..]))
    };
    let mut placed = vec![false; held.len()];
    let mut entries = Vec::new();
    for entry in &cfg.entries {
        match in_file(entry) {
            Some(at) if !placed[at] => {
                placed[at] = true;
                entries.extend(held[at].1.iter().cloned());
            }
            Some(_) => {}
            None => entries.push(entry.clone()),
        }
    }
    for (at, (_, vars)) in held.iter().enumerate() {
        if !placed[at] {
            entries.extend(vars.iter().cloned());
        }
    }
    Ok(Cow::Owned(Config { entries }))
}

fn variable(name: &str, key: &str, value: &str) -> Entry {
    Entry {
        section: "remote".to_owned(),
        subsection: Some(name.into()),
        key: key.to_owned(),
        value: Some(value.into()),
        origin: None,
    }
}

/// The file of the remote whose variable `key` is, where it is one such
/// a file holds: the file the store has, or with `made` the one a set
/// makes, as git's makes a remote of a name it has not had.
pub(super) fn file_of(repo: &Repository, key: &super::Key, made: bool) -> Option<PathBuf> {
    let (section, subsection, name) = key;
    let remote = subsection.as_deref().filter(|_| section == "remote");
    let remote = std::str::from_utf8(remote?).ok()?;
    if !repo.is_native() || !HELD.contains(&name.as_str()) {
        return None;
    }
    let file = repo.git_dir().join("remotes").join(remote);
    let fits = made && crate::native::check_remote_name(remote).is_ok();
    (file.is_file() || fits).then_some(file)
}

/// Sets the variable `var` of the remote whose file is `file` to `value`,
/// where the file has several values for it as `how` says.
pub(super) fn set(file: &PathBuf, var: &str, value: &str, how: Several, key: &str) -> Res<()> {
    let body = read_or_none(file)?;
    let mut values = values_of(&body, var);
    match how {
        Several::Refused if values.len() > 1 => return Err(super::several(key, true)),
        Several::Added => values.push(value.to_owned()),
        Several::Refused | Several::Replaced => values = vec![value.to_owned()],
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write(file, &crate::native::with_values(&body, var, &values))
}

/// Takes the variable `var` out of the file of a remote, every value of
/// it as `how` says.
pub(super) fn unset(file: &PathBuf, var: &str, how: Several, key: &str) -> Res<()> {
    let body = read_or_none(file)?;
    match values_of(&body, var).len() {
        // as git's: nothing said, and 5
        0 => Err(crate::native::said::refused("", 5)),
        2.. if how == Several::Refused => Err(super::several(key, false)),
        _ => write(file, &crate::native::with_values(&body, var, &[])),
    }
}

fn read_or_none(file: &PathBuf) -> Res<String> {
    match std::fs::read_to_string(file) {
        Ok(body) => Ok(body),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

fn values_of(body: &str, var: &str) -> Vec<String> {
    let lines = body.lines().filter_map(|line| line.split_once('='));
    let ours = lines.filter(|(key, _)| key.trim() == var);
    ours.map(|(_, value)| value.trim().to_owned()).collect()
}

fn write(file: &PathBuf, body: &str) -> Res<()> {
    crate::durable::write(file, body)?;
    crate::git_settings::forget();
    Ok(())
}
