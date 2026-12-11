//! `alt remote set-url`: a remote's URLs changed as git changes them.

use super::*;

/// What `alt remote set-url` is asked: with `push` the URLs pushed to;
/// `words` are the remote's name, the URL, and the pattern of a URL.
pub struct SetUrl<'a> {
    pub push: bool,
    pub add: bool,
    pub delete: bool,
    pub words: &'a [String],
}

const USAGE: &str = "usage: alt remote set-url [--push] <name> <newurl> [<oldurl>]
   or: alt remote set-url --add <name> <newurl>
   or: alt remote set-url --delete <name> <url>";

impl NativeRepo<'_> {
    /// `alt remote set-url`: puts `<newurl>` for the one URL, or for the
    /// one the pattern `<oldurl>` matches; with `add` adds it; with
    /// `delete` drops each URL the pattern matches, though never the
    /// last one fetched from. Refused in git's words and with its codes.
    pub fn remote_set_url(&mut self, asked: &SetUrl) -> Res<()> {
        let fits = match (asked.add, asked.delete) {
            (true, true) => {
                return Err(said::refused(
                    "fatal: --add --delete doesn't make sense\n",
                    128,
                ));
            }
            (false, false) => matches!(asked.words.len(), 2 | 3),
            _ => asked.words.len() == 2,
        };
        if !fits {
            return Err(crate::machine::Failure::usage(USAGE).into());
        }
        let (name, url) = (&asked.words[0], &asked.words[1]);
        let remotes = self.read_remotes()?;
        let Some(remote) = remotes.iter().find(|remote| &remote.name == name) else {
            return Err(said::refused(
                &format!("error: No such remote '{name}'\n"),
                2,
            ));
        };
        let key = if asked.push { "pushurl" } else { "url" };
        let mut values = match asked.push {
            true => remote.push_urls.clone(),
            false => remote.urls.clone(),
        };
        let full = format!("remote.{name}.{key}");
        let pattern = match (asked.add, asked.delete) {
            (true, _) => None,
            (_, true) => Some(url),
            _ => asked.words.get(2),
        };
        let matcher = pattern.map(|pattern| url_pattern(pattern)).transpose()?;
        let matching = |value: &String| {
            matcher
                .as_ref()
                .is_some_and(|re| re.is_match(value.as_bytes()))
        };
        let matches = values.iter().filter(|value| matching(value)).count();
        let multiple = format!(
            "warning: {full} has multiple values\nfatal: could not set '{full}' to '{url}'\n"
        );
        if asked.add {
            check_url(url)?;
            values.push(url.clone());
        } else if asked.delete {
            if !asked.push && matches == values.len() {
                return Err(said::refused(
                    "fatal: Will not delete all non-push URLs\n",
                    128,
                ));
            }
            if matches == 0 {
                return Err(said::refused(
                    &format!("fatal: could not unset '{full}'\n"),
                    128,
                ));
            }
            values.retain(|value| !matching(value));
        } else if let Some(old) = pattern {
            check_url(url)?;
            match matches {
                0 => {
                    return Err(said::refused(
                        &format!("fatal: No such URL found: {old}\n"),
                        128,
                    ));
                }
                1 => {
                    let at = values.iter().position(&matching).unwrap_or_default();
                    values[at] = url.clone();
                }
                _ => return Err(said::refused(&multiple, 128)),
            }
        } else {
            check_url(url)?;
            if values.len() > 1 {
                return Err(said::refused(&multiple, 128));
            }
            values = vec![url.clone()];
        }
        let path = self.remote_path(name);
        let body = std::fs::read_to_string(&path)?;
        crate::durable::write(&path, with_values(&body, key, &values))?;
        Ok(())
    }
}

/// The pattern `<oldurl>` is, as git takes it: an extended regular
/// expression, matched anywhere in a URL.
fn url_pattern(pattern: &str) -> Res<alt_regex::Regex> {
    let options = alt_regex::Options {
        syntax: alt_regex::Syntax::Extended,
        ignore_case: false,
        newline: false,
        utf8: false,
    };
    alt_regex::Regex::with_options(pattern.as_bytes(), options)
        .map_err(|_| said::refused(&format!("fatal: Invalid old URL pattern: {pattern}\n"), 128))
}

fn check_url(url: &str) -> Res<()> {
    alt_wire_http::split_userinfo(url).map_err(|e| format!("the address {e}"))?;
    Ok(())
}

/// The file of a remote, `body`, with a line `<key>=<value>` for each of
/// `values` where the first line of `key` was, or at its end where there
/// was none, and every other line as it was.
pub(crate) fn with_values(body: &str, key: &str, values: &[String]) -> String {
    let ours = |line: &str| line.split_once('=').is_some_and(|(k, _)| k.trim() == key);
    let lines = values.iter().map(|value| format!("{key}={value}\n"));
    let new: String = lines.collect();
    let mut out = String::new();
    let mut placed = false;
    for line in body.lines() {
        if !ours(line) {
            out.push_str(line);
            out.push('\n');
        } else if !placed {
            out.push_str(&new);
            placed = true;
        }
    }
    if !placed {
        out.push_str(&new);
    }
    out
}
