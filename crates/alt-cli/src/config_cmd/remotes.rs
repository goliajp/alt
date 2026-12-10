//! The remotes of a store, read as git reads its `remote.<name>.*`
//! variables. The store keeps each remote in a file of its own under
//! `remotes/`, and what such a file says of a remote stands over what the
//! configuration says of it.

use std::borrow::Cow;

use alt_git_config::{Config, Entry};
use alt_repo::Repository;

use super::Res;

/// The variables of a remote that its file holds.
const HELD: [&str; 3] = ["url", "pushurl", "fetch"];

/// `cfg` with the variables of each remote the store has read from its
/// file, after the rest.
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
    let mut held = Vec::new();
    for name in &names {
        let body = std::fs::read_to_string(dir.join(name))?;
        let mut fetch = false;
        for (key, value) in body.lines().filter_map(|line| line.split_once('=')) {
            let key = key.trim();
            if HELD.contains(&key) {
                fetch |= key == "fetch";
                held.push(variable(name, key, value.trim()));
            }
        }
        if !fetch {
            let refspec = crate::native::default_fetch_refspec(name);
            held.push(variable(name, "fetch", &refspec));
        }
    }
    let in_file = |e: &Entry| {
        e.section == "remote"
            && HELD.contains(&e.key.as_str())
            && e.subsection
                .as_ref()
                .is_some_and(|s| names.iter().any(|n| n.as_bytes() == &s[..]))
    };
    let mut entries: Vec<Entry> = cfg
        .entries
        .iter()
        .filter(|e| !in_file(e))
        .cloned()
        .collect();
    entries.extend(held);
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
