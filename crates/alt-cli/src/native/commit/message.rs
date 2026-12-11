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
const SPACE: [u8; 4] = [b' ', b'\t', b'\n', b'\r'];

const SIGNED_OFF: &[u8] = b"Signed-off-by: ";

/// The line git cuts a message at, after its comment string and a space.
const SCISSORS: &str = "------------------------ >8 ------------------------\n";

/// Where `needle` is first found in `text`.
fn find(text: &[u8], needle: &[u8]) -> Option<usize> {
    text.windows(needle.len()).position(|at| at == needle)
}

/// git's `stripspace`: each line without its trailing whitespace, runs of
/// empty lines as one, none at the start or the end, every line ended;
/// where `comment` is given, the lines that begin with it go. The bytes
/// are any: only those of git's whitespace and the comment are read.
fn stripspace(text: &[u8], comment: Option<&[u8]>) -> Vec<u8> {
    let mut kept = Vec::with_capacity(text.len() + 1);
    let mut empties = 0;
    for line in text.split_inclusive(|b| *b == b'\n') {
        if comment.is_some_and(|comment| line.starts_with(comment)) {
            continue;
        }
        let end = line.iter().rposition(|b| !SPACE.contains(b));
        let Some(end) = end else {
            empties += 1;
            continue;
        };
        if empties > 0 && !kept.is_empty() {
            kept.push(b'\n');
        }
        empties = 0;
        kept.extend_from_slice(&line[..=end]);
        kept.push(b'\n');
    }
    kept
}

/// Whether git takes `text` for no message: nothing in it but whitespace
/// and sign-offs.
fn is_empty(text: &[u8]) -> bool {
    text.split(|b| *b == b'\n')
        .filter(|line| !line.starts_with(SIGNED_OFF))
        .all(|line| line.iter().all(|b| SPACE.contains(b)))
}

/// How many bytes at the end of `text` git leaves out when it picks a
/// comment character: from the scissors line on, or the comments and
/// empty lines it ends with, with an old `Conflicts:` list among them.
fn ignored_at_end(text: &[u8]) -> usize {
    let cut = format!("# {SCISSORS}");
    let cutoff = match text.starts_with(cut.as_bytes()) {
        true => 0,
        false => find(text, format!("\n{cut}").as_bytes()).map_or(text.len(), |at| at + 1),
    };
    let (mut begun, mut conflicts) = (None, false);
    let mut at = 0;
    while at < cutoff {
        let line = &text[at..];
        let next = find(line, b"\n").map_or(text.len(), |end| at + end + 1);
        if text[at..cutoff].starts_with(b"#") || line.starts_with(b"\n") {
            begun.get_or_insert(at);
        } else if line.starts_with(b"Conflicts:\n") {
            conflicts = true;
            begun.get_or_insert(at);
        } else if conflicts && line.starts_with(b"\t") {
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
fn picked_comment(text: &[u8]) -> Res<String> {
    let mut candidates = b"#;@!$%^&|:".map(|c| (c, true));
    if !text.contains(&b'#') {
        return Ok("#".to_owned());
    }
    let bytes = text;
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
    pub(super) fn cleaned(&self, message: &[u8], cleanup: Cleanup) -> Res<(Vec<u8>, bool)> {
        let text = match cleanup {
            Cleanup::Composed => {
                let mut text = message.to_vec();
                if !text.ends_with(b"\n") {
                    text.push(b'\n');
                }
                return Ok((text, false));
            }
            Cleanup::Verbatim => return Ok((message.to_vec(), message.is_empty())),
            Cleanup::Whitespace => stripspace(message, None),
            Cleanup::Strip => {
                let spaced = stripspace(message, None);
                let comment = self.comment_string(&spaced)?;
                stripspace(&spaced, Some(comment.as_bytes()))
            }
        };
        let empty = is_empty(&text);
        Ok((text, empty))
    }

    /// What a line of a comment in `text` begins with: the last of
    /// `core.commentChar` and `core.commentString` set, picked for the
    /// text where it is `auto`, else `#`.
    fn comment_string(&self, text: &[u8]) -> Res<String> {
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
        let strip = |text: &str, comment: Option<&str>| {
            let kept = stripspace(text.as_bytes(), comment.map(str::as_bytes));
            String::from_utf8(kept).unwrap()
        };
        let given = "  \n\nsubject  \t\n\n\n\nbody line \n# comment\n\t\n\n";
        let spaced = "subject\n\nbody line\n# comment\n";
        assert_eq!(strip(given, None), spaced);
        assert_eq!(strip(given, Some("#")), "subject\n\nbody line\n");
        assert_eq!(strip("a\n// gone\n/ kept", Some("//")), "a\n/ kept\n");
        assert_eq!(strip(" \n\t\n", None), "");
        // only git's whitespace goes, and what is not UTF-8 stays
        assert_eq!(strip("a\u{a0}\x0b\n", None), "a\u{a0}\x0b\n");
        assert_eq!(
            stripspace(b"caf\xe9 \n\n\n\xff", None),
            b"caf\xe9\n\n\xff\n"
        );
    }

    #[test]
    fn whitespace_and_sign_offs_are_no_message() {
        assert!(is_empty(b""));
        assert!(is_empty(b" \n\t\n"));
        assert!(is_empty(b"Signed-off-by: x <x@y>\n\nSigned-off-by: z\n"));
        assert!(!is_empty(b"Signed-off-by:\n"));
        assert!(!is_empty(b"a\n"));
        assert!(!is_empty(b"\xe9\n"));
    }

    #[test]
    fn auto_picks_a_character_no_line_begins_with() {
        assert_eq!(picked_comment(b"a\n; b\n").unwrap(), "#");
        assert_eq!(picked_comment(b"a\n# gone?\n; kept?\n").unwrap(), "@");
        assert_eq!(picked_comment(b"# a\n").unwrap(), ";");
        // comments at the end are left out of the choice
        assert_eq!(picked_comment(b"a\n;b\n# c\n\n#d\n").unwrap(), "#");
        assert_eq!(picked_comment(b"a\n#b\nc\n").unwrap(), ";");
        let every = b"#\n;\n@\n!\n$\n%\n^\n&\n|\n:\nend\n";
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
