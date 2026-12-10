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
        if !vars.iter().any(|v| v.key == "fetch") {
            let refspec = crate::native::default_fetch_refspec(name);
            vars.push(variable(name, "fetch", &refspec));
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
