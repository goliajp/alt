//! `alt config <key> [<value>] | --list | --unset <key>`, or git's
//! `set`, `get`, `unset` and `list` with what they take: reads the
//! configuration that applies to the repository and writes the store's
//! own file, `<alt-dir>/git-import/config`. What an import kept of the
//! git repository's configuration lies under that file and is never
//! written here: a value set here stands over it, and the next import
//! leaves it standing.
//!
//! A write changes the lines of the one variable or section it is about,
//! as `git config` does: comments, blank lines and every other line of
//! the file stay, and a value is quoted and escaped so that it reads
//! back as it was given.

use std::io::Write;

use alt_git_config::Name;
use alt_repo::Repository;

mod remotes;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The arguments of `alt config`, under the name its requests record.
#[derive(alt_args::Args)]
pub struct Config {
    /// Dotted key (e.g. `user.name`), or one of git's subcommands `set`,
    /// `get`, `unset`, `list` followed by what it takes. Omit when
    /// `--list` or `--unset` is set.
    #[arg(hint = "config-key")]
    pub key: Option<String>,
    /// New value. When supplied, the key is set (overwriting any
    /// existing value); when omitted, the key is read.
    #[arg(hint = none)]
    pub value: Option<String>,
    /// The new value given after `set <key>`
    #[arg(hint = none)]
    pub set_value: Option<String>,
    /// List every entry as `section.key=value` (git's default
    /// `--list` shape).
    #[arg(long)]
    pub list: bool,
    /// Remove a key from the config file.
    #[arg(long, hint = "config-key")]
    pub unset: Option<String>,
    /// Remove every value of a key that has several
    #[arg(long = "unset-all", hint = "config-key", conflicts_with = "unset")]
    pub unset_all: Option<String>,
    /// Leave the value given as the only one of a key that has several
    #[arg(long = "replace-all", conflicts_with_all = ["add", "unset", "unset_all", "list"])]
    pub replace_all: bool,
    /// Add the value to those the key has
    #[arg(long, conflicts_with_all = ["unset", "unset_all", "list"])]
    pub add: bool,
    /// Read the key, as without it
    #[arg(long, conflicts_with_all = ["unset", "unset_all", "list", "add", "replace_all"])]
    pub get: bool,
}

/// What is done about a variable the file sets more than once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Several {
    /// nothing: the command is refused, as by git
    Refused,
    /// all of its values go, for the one given where one is
    Replaced,
    /// the value given is one more
    Added,
}

/// git's refusal to change a variable with several values by one.
fn several(key: &str, set: bool) -> Box<dyn std::error::Error> {
    let mut said = format!("warning: {key} has multiple values\n");
    if set {
        said.push_str(&format!(
            "error: cannot overwrite multiple values with a single value\n       \
             Use a regexp, --add or --replace-all to change {key}.\n"
        ));
    }
    crate::native::said::refused(&said, 5)
}

const USAGE: &str = "usage: alt config <key> [<value>] | set <key> <value> | get <key> \
                     | unset <key> | --list | --unset <key>";

pub fn run(repo: &Repository, args: &Config, out: &mut impl Write) -> Res<()> {
    let how = match (args.replace_all, args.add) {
        (true, _) => Several::Replaced,
        (_, true) => Several::Added,
        _ => Several::Refused,
    };
    if let Some(key) = &args.unset {
        return unset_one(repo, key, Several::Refused);
    }
    if let Some(key) = &args.unset_all {
        return unset_one(repo, key, Several::Replaced);
    }
    let words = [&args.key, &args.value, &args.set_value];
    let words: Vec<&str> = words.into_iter().flatten().map(String::as_str).collect();
    // git's subcommands come first: none of them is a key, which has a dot
    let sub = |word: &str| matches!(word, "set" | "get" | "unset" | "list");
    match (args.list, &words[..]) {
        (true, []) | (false, ["list"]) => list_all(&*read(repo)?, out),
        (false, ["get", key] | [key]) if !sub(key) => get_one(repo, key, out),
        // what follows the key of --get is a pattern of the values git
        // reads it against
        (false, [key, _]) if args.get && !sub(key) => get_one(repo, key, out),
        (false, ["set", key, value] | [key, value]) if !sub(key) => set_one(repo, key, value, how),
        (false, ["unset", key]) if !sub(key) => unset_one(repo, key, how),
        _ => Err(USAGE.into()),
    }
}

/// The configuration that applies to `repo`, with its remotes as git
/// keeps them.
fn read(repo: &Repository) -> Res<std::borrow::Cow<'_, alt_git_config::Config>> {
    remotes::with_remotes(repo, crate::git_settings::repository(repo)?)
}

fn get_one(repo: &Repository, key: &str, out: &mut impl Write) -> Res<()> {
    let cfg = read(repo)?;
    let (section, subsection, name) = split_key(key)?;
    // a key that is not set ends the command with 1 and says nothing, as
    // git's does: scripts tell it from a value that way
    let Some(value) = cfg.get_str(&section, subsection.as_deref(), &name) else {
        return Err(crate::native::said::refused("", 1));
    };
    out.write_all(value.as_ref())?;
    out.write_all(b"\n")?;
    Ok(())
}

/// Refuses a variable that tells how the store is laid out: the hash of
/// its objects, the version of the format, an extension. The store has
/// it from where it was made, and what reads the store goes by it.
fn ensure_settable(key: &str) -> Res<()> {
    let (section, subsection, name) = split_key(key)?;
    let version = section == "core" && name == "repositoryformatversion";
    if subsection.is_none() && (section == "extensions" || version) {
        return Err(format!("'{key}' tells the format of the store and is not set by hand").into());
    }
    Ok(())
}

fn set_one(repo: &Repository, key: &str, value: &str, how: Several) -> Res<()> {
    ensure_settable(key)?;
    set_as(repo, key, value, how)
}

/// Rewrites the store's own file as `edit` makes it of its text, under
/// the lock of the file; whether it was written.
fn rewrite(repo: &Repository, edit: impl FnOnce(&[u8]) -> Res<Option<Vec<u8>>>) -> Res<bool> {
    // for an alt-backed repo, git_dir() is the `.alt` dir
    let written = alt_repo::kept_config::rewrite_own(repo.git_dir(), edit)?;
    crate::git_settings::forget();
    Ok(written)
}

/// Sets `key` to `value` in the store's own file; of several values
/// the file has for it, the one given is left.
pub(crate) fn set(repo: &Repository, key: &str, value: &str) -> Res<()> {
    set_as(repo, key, value, Several::Replaced)
}

/// Sets `key` to `value` in the store's own file, where the file has
/// several values for it as `how` says.
fn set_as(repo: &Repository, key: &str, value: &str, how: Several) -> Res<()> {
    let (section, subsection, name) = split_key(key)?;
    let named = Name {
        section: &section,
        subsection: subsection.as_deref(),
        key: &name,
    };
    rewrite(repo, |file| {
        let entries = alt_git_config::parse_file(file)?;
        if how == Several::Added {
            return Ok(Some(alt_git_config::add(file, named, value.as_bytes())?));
        }
        let many = entries.iter().filter(|e| Name::of(e) == named).count() > 1;
        let cleared = match (many, how) {
            (true, Several::Refused) => return Err(several(key, true)),
            (true, _) => alt_git_config::unset(file, named)?,
            (false, _) => None,
        };
        let file = cleared.as_deref().unwrap_or(file);
        Ok(Some(alt_git_config::set(file, named, value.as_bytes())?))
    })?;
    Ok(())
}

/// Both files a section of a branch is written in: the store's own, and
/// the copy an import kept of git's, which git would have written.
fn rewrite_both(repo: &Repository, edit: impl Fn(&[u8]) -> Res<Option<Vec<u8>>>) -> Res<()> {
    rewrite(repo, &edit)?;
    alt_repo::kept_config::rewrite_copy(repo.git_dir(), &edit)?;
    crate::git_settings::forget();
    Ok(())
}

/// Takes what is set in `[<section> "<subsection>"]` out of the store's
/// own file and out of the copy of git's.
pub(crate) fn drop_section(repo: &Repository, section: &str, subsection: &str) -> Res<()> {
    rewrite_both(repo, |file| {
        let removed = alt_git_config::remove_section(file, section, subsection.as_bytes());
        Ok(removed?)
    })
}

/// Has what is set in `[<section> "<from>"]` set in `[<section> "<to>"]`
/// instead, in the store's own file and in the copy of git's; what was
/// set for `to` goes from both.
pub(crate) fn rename_section(repo: &Repository, section: &str, from: &str, to: &str) -> Res<()> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    rewrite_both(repo, |file| {
        let cleared = alt_git_config::remove_section(file, section, to)?;
        let renamed = {
            let file = cleared.as_deref().unwrap_or(file);
            alt_git_config::rename_section(file, section, from, to)?
        };
        Ok(renamed.or(cleared))
    })
}

fn unset_one(repo: &Repository, key: &str, how: Several) -> Res<()> {
    ensure_settable(key)?;
    let (section, subsection, name) = split_key(key)?;
    let named = Name {
        section: &section,
        subsection: subsection.as_deref(),
        key: &name,
    };
    let unset = |file: &[u8]| -> Res<Option<Vec<u8>>> {
        let entries = alt_git_config::parse_file(file)?;
        let many = entries.iter().filter(|e| Name::of(e) == named).count() > 1;
        match many && how == Several::Refused {
            true => Err(several(key, false)),
            false => Ok(alt_git_config::unset(file, named)?),
        }
    };
    if !rewrite(repo, unset)? {
        let applies = crate::git_settings::repository(repo)?;
        if applies
            .get(&section, subsection.as_deref(), &name)
            .is_some()
        {
            let whose = "is set by the imported git configuration, which stays as it is";
            return Err(format!("'{key}' {whose}; `alt config {key} <value>` overrides it").into());
        }
        // as git's: nothing said, and 5
        return Err(crate::native::said::refused("", 5));
    }
    Ok(())
}

fn list_all(cfg: &alt_git_config::Config, out: &mut impl Write) -> Res<()> {
    for entry in &cfg.entries {
        let key = entry.display_key();
        match &entry.value {
            Some(v) => {
                write!(out, "{key}=")?;
                out.write_all(v.as_ref())?;
                out.write_all(b"\n")?;
            }
            None => writeln!(out, "{key}")?,
        }
    }
    Ok(())
}

/// Parse a dotted git config key. Two forms:
/// - `section.name` (no subsection)
/// - `section.subsection.name` (the middle part is the subsection,
///   case-preserved)
///
/// A leading or trailing dot, or fewer than two segments, is an error,
/// and so is what git takes for no key: a section or a name with
/// anything but letters, digits and `-` in it, a name that begins with
/// no letter, a subsection with a newline in it.
fn split_key(key: &str) -> Res<(String, Option<Vec<u8>>, String)> {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return Err(format!("bad config key '{key}'").into());
    }
    let section = parts[0].to_lowercase();
    let name = parts[parts.len() - 1].to_lowercase();
    let subsection = if parts.len() > 2 {
        // Subsections may be multi-segment if they contain dots; rejoin
        // the middle parts in their original case.
        let middle = parts[1..parts.len() - 1].join(".");
        Some(middle.into_bytes())
    } else {
        None
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let named = section.bytes().all(word)
        && name.bytes().all(word)
        && name.as_bytes()[0].is_ascii_alphabetic();
    let breaks = |sub: &Vec<u8>| sub.iter().any(|b| matches!(b, b'\n' | 0));
    if !named || subsection.as_ref().is_some_and(breaks) {
        return Err(format!("bad config key '{}'", key.escape_default()).into());
    }
    Ok((section, subsection, name))
}
