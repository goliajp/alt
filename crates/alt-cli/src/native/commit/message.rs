//! The message a commit is made with, cleaned up as git cleans one given
//! with `-m` or `-F`, or kept from the commit amended, where no editor is
//! opened.

use super::*;

/// How a message is cleaned up before it is committed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cleanup {
    /// a message alt composed itself: only its last line is ended
    #[default]
    Composed,
    Verbatim,
    /// lines lose their trailing whitespace, runs of empty lines become
    /// one, and none is kept at the start or the end
    Whitespace,
    /// as whitespace, and the lines that begin with the comment string go
    Strip,
}

/// What a cleanup named as git names it comes to where no editor is
/// opened: `default` and `scissors` clean whitespace only.
fn named(name: &str) -> Option<Cleanup> {
    match name {
        "default" | "whitespace" | "scissors" => Some(Cleanup::Whitespace),
        "verbatim" => Some(Cleanup::Verbatim),
        "strip" => Some(Cleanup::Strip),
        _ => None,
    }
}

/// git's whitespace: space, tab, line feed and carriage return
const SPACE: [char; 4] = [' ', '\t', '\n', '\r'];

const SIGNED_OFF: &str = "Signed-off-by: ";

/// The line git cuts a message at, after its comment string and a space.
const SCISSORS: &str = "------------------------ >8 ------------------------\n";

/// git's `stripspace`: each line without its trailing whitespace, runs of
/// empty lines as one, none at the start or the end, every line ended;
/// where `comment` is given, the lines that begin with it go.
fn stripspace(text: &str, comment: Option<&str>) -> String {
    let mut kept = String::with_capacity(text.len() + 1);
    let mut empties = 0;
    for line in text.split_inclusive('\n') {
        if comment.is_some_and(|comment| line.starts_with(comment)) {
            continue;
        }
        let line = line.trim_end_matches(SPACE);
        if line.is_empty() {
            empties += 1;
            continue;
        }
        if empties > 0 && !kept.is_empty() {
            kept.push('\n');
        }
        empties = 0;
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

/// Whether git takes `text` for no message: nothing in it but whitespace
/// and sign-offs.
fn is_empty(text: &str) -> bool {
    text.split('\n')
        .filter(|line| !line.starts_with(SIGNED_OFF))
        .all(|line| line.trim_matches(SPACE).is_empty())
}

/// How many bytes at the end of `text` git leaves out when it picks a
/// comment character: from the scissors line on, or the comments and
/// empty lines it ends with, with an old `Conflicts:` list among them.
fn ignored_at_end(text: &str) -> usize {
    let cut = format!("# {SCISSORS}");
    let cutoff = match text.starts_with(&cut) {
        true => 0,
        false => text
            .find(&format!("\n{cut}"))
            .map_or(text.len(), |at| at + 1),
    };
    let (mut begun, mut conflicts) = (None, false);
    let mut at = 0;
    while at < cutoff {
        let line = &text[at..];
        let next = line.find('\n').map_or(text.len(), |end| at + end + 1);
        if text[at..cutoff].starts_with('#') || line.starts_with('\n') {
            begun.get_or_insert(at);
        } else if line.starts_with("Conflicts:\n") {
            conflicts = true;
            begun.get_or_insert(at);
        } else if conflicts && line.starts_with('\t') {
            // a path in the old list of conflicts
        } else {
            begun = None;
            conflicts = false;
        }
        at = next;
    }
    text.len() - begun.unwrap_or(cutoff)
}

/// The comment character `core.commentChar=auto` takes for `text`: the
/// first of git's candidates that begins no line of it.
fn picked_comment(text: &str) -> Res<String> {
    let mut candidates = b"#;@!$%^&|:".map(|c| (c, true));
    if !text.contains('#') {
        return Ok("#".to_owned());
    }
    let bytes = text.as_bytes();
    let mut take = |c: u8| {
        if let Some(candidate) = candidates.iter_mut().find(|(at, _)| *at == c) {
            candidate.1 = false;
        }
    };
    take(bytes[0]);
    let cutoff = text.len() - ignored_at_end(text);
    for at in 0..cutoff.saturating_sub(1) {
        if matches!(bytes[at], b'\n' | b'\r') {
            take(bytes[at + 1]);
        }
    }
    match candidates.iter().find(|(_, free)| *free) {
        Some((c, _)) => Ok(char::from(*c).to_string()),
        None => Err(settings::fatal(
            "unable to select a comment character that is not used\n\
             in the current commit message"
                .to_owned(),
        )),
    }
}

impl NativeRepo<'_> {
    /// The file `file` given on the command line, as git names it: from
    /// the top of the tree where it is not absolute.
    pub fn named_from_top(&self, file: &str) -> String {
        match self.prefix.is_empty() || file.starts_with('/') {
            true => file.to_owned(),
            false => format!("{}/{file}", self.prefix),
        }
    }

    /// The cleanup `commit.cleanup` names, refused as git refuses the
    /// setting without a value.
    pub fn cleanup_set(&self) -> Res<Option<String>> {
        let settings = self.settings()?;
        match settings.get("commit", None, "cleanup") {
            Some(None) => Err(crate::git_settings::no_value(
                &settings, "commit", "cleanup",
            )?),
            set => Ok(set
                .flatten()
                .map(|set| String::from_utf8_lossy(set).into_owned())),
        }
    }

    /// The cleanup `given` names, else the one `set` names, else
    /// whitespace; a name git does not know is refused as git refuses it.
    pub fn cleanup_mode(&self, given: Option<&str>, set: Option<String>) -> Res<Cleanup> {
        let Some(name) = given.map(str::to_owned).or(set) else {
            return Ok(Cleanup::Whitespace);
        };
        named(&name).ok_or_else(|| settings::fatal(format!("Invalid cleanup mode {name}")))
    }

    /// `message` cleaned up as `cleanup` says, and whether git takes what
    /// is left for no message.
    pub(super) fn cleaned(&self, message: &str, cleanup: Cleanup) -> Res<(String, bool)> {
        let text = match cleanup {
            Cleanup::Composed => return Ok((with_newline(message), false)),
            Cleanup::Verbatim => return Ok((message.to_owned(), message.is_empty())),
            Cleanup::Whitespace => stripspace(message, None),
            Cleanup::Strip => {
                let spaced = stripspace(message, None);
                let comment = self.comment_string(&spaced)?;
                stripspace(&spaced, Some(&comment))
            }
        };
        let empty = is_empty(&text);
        Ok((text, empty))
    }

    /// What a line of a comment in `text` begins with: the last of
    /// `core.commentChar` and `core.commentString` set, picked for the
    /// text where it is `auto`, else `#`.
    fn comment_string(&self, text: &str) -> Res<String> {
        let settings = self.settings()?;
        let set = settings.entries.iter().rev().find(|entry| {
            let named = matches!(entry.key.as_str(), "commentchar" | "commentstring");
            entry.section == "core" && entry.subsection.is_none() && named
        });
        let value = set
            .and_then(|set| set.value.as_ref())
            .map(|value| value.to_string());
        match value {
            Some(value) if value.eq_ignore_ascii_case("auto") => picked_comment(text),
            Some(value) if !value.is_empty() => Ok(value),
            _ => Ok("#".to_owned()),
        }
    }

    /// The refusal of a commit whose message is nothing once cleaned up.
    pub(super) fn refuse_empty_message(&self) -> Box<dyn std::error::Error> {
        said::refused("Aborting commit due to empty commit message.\n", 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_cleaned_as_git_cleans_it() {
        let given = "  \n\nsubject  \t\n\n\n\nbody line \n# comment\n\t\n\n";
        let spaced = "subject\n\nbody line\n# comment\n";
        assert_eq!(stripspace(given, None), spaced);
        assert_eq!(stripspace(given, Some("#")), "subject\n\nbody line\n");
        assert_eq!(stripspace("a\n// gone\n/ kept", Some("//")), "a\n/ kept\n");
        assert_eq!(stripspace(" \n\t\n", None), "");
        // only git's whitespace goes
        assert_eq!(stripspace("a\u{a0}\x0b\n", None), "a\u{a0}\x0b\n");
    }

    #[test]
    fn whitespace_and_sign_offs_are_no_message() {
        assert!(is_empty(""));
        assert!(is_empty(" \n\t\n"));
        assert!(is_empty("Signed-off-by: x <x@y>\n\nSigned-off-by: z\n"));
        assert!(!is_empty("Signed-off-by:\n"));
        assert!(!is_empty("a\n"));
    }

    #[test]
    fn auto_picks_a_character_no_line_begins_with() {
        assert_eq!(picked_comment("a\n; b\n").unwrap(), "#");
        assert_eq!(picked_comment("a\n# gone?\n; kept?\n").unwrap(), "@");
        assert_eq!(picked_comment("# a\n").unwrap(), ";");
        // comments at the end are left out of the choice
        assert_eq!(picked_comment("a\n;b\n# c\n\n#d\n").unwrap(), "#");
        assert_eq!(picked_comment("a\n#b\nc\n").unwrap(), ";");
        let every = "#\n;\n@\n!\n$\n%\n^\n&\n|\n:\nend\n";
        assert!(picked_comment(every).is_err());
    }

    #[test]
    fn a_cleanup_is_named_as_git_names_it() {
        assert_eq!(named("default"), Some(Cleanup::Whitespace));
        assert_eq!(named("scissors"), Some(Cleanup::Whitespace));
        assert_eq!(named("strip"), Some(Cleanup::Strip));
        assert_eq!(named("verbatim"), Some(Cleanup::Verbatim));
        assert_eq!(named("Strip"), None);
    }
}
