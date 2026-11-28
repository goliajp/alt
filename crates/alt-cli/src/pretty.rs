//! A commit laid out by a format of the user's: `--format=<format>` and
//! `--pretty=format:<format>`, with git's placeholders.

use std::cell::OnceCell;

use alt_bytes::ByteSlice;
use alt_git_codec::ObjectId;
use alt_repo::Repository;

mod args;
mod color;
mod commit;
mod decorate;
mod describe;
mod ident;
mod message;
mod options;
mod pad;
mod trailers;
mod width_table;
mod wrap;

pub(crate) use ident::{Clock, Ident};
pub(crate) use message::subject;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// How a log lays its commits out.
pub(crate) enum Layout {
    Oneline,
    Raw,
    User(Format),
}

/// A format with placeholders.
pub(crate) struct Format {
    template: Vec<u8>,
    /// `format:` sets commits apart with a newline; `tformat:` and
    /// `--format` end each with one
    pub(crate) separates: bool,
}

impl Layout {
    /// What `--pretty=<pretty>` asks for; `--format=<format>` is
    /// `--pretty=tformat:<format>`.
    pub(crate) fn of(pretty: &str, format: Option<&str>) -> Res<Layout> {
        let user = |template: &str, separates| {
            Layout::User(Format {
                template: template.as_bytes().to_vec(),
                separates,
            })
        };
        if let Some(format) = format {
            return Ok(user(format, false));
        }
        Ok(match pretty {
            "oneline" => Layout::Oneline,
            "raw" => Layout::Raw,
            _ => match (
                pretty.strip_prefix("format:"),
                pretty.strip_prefix("tformat:"),
            ) {
                (Some(template), _) => user(template, true),
                (_, Some(template)) => user(template, false),
                _ if pretty.contains('%') => user(pretty, false),
                _ => {
                    let said = format!(
                        "unsupported --pretty={pretty} (supported: raw, oneline, format:<format>)"
                    );
                    return Err(said.into());
                }
            },
        })
    }
}

/// How the commit a log started from is named, for `%S`.
pub(crate) enum Source {
    /// the one start of a log, as it was given
    Named(String),
    /// the command keeps no names: the placeholder stays as written
    Untold,
    /// a log of both sides of `A...B`
    Several,
}

/// What a format reads that is not of one commit.
pub(crate) struct Around<'a> {
    /// the repository, but for a format filled in from a commit alone
    repo: Option<&'a Repository>,
    /// the ref that is HEAD where the command runs
    head: &'a str,
    pub(crate) source: Source,
    pub(crate) clock: Clock,
    names: OnceCell<decorate::Names>,
    /// the notes git shows with a log; `None` for a command that shows none
    notes: Option<OnceCell<Option<crate::meta::Notes>>>,
}

/// The notes git shows with a log.
const SHOWN_NOTES: &str = "refs/notes/commits";

impl<'a> Around<'a> {
    /// For a command that runs `at` a place, in the zone `TZ` names
    /// there.
    pub(crate) fn of(
        repo: &'a Repository,
        at: &'a crate::native::pathspec::Place,
        source: Source,
    ) -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.map_or(0, |since| since.as_secs() as i64);
        let east = alt_os::zone::Zone::of(at.tz.as_deref()).offset_at(now);
        Around {
            repo: Some(repo),
            head: &at.head,
            source,
            clock: Clock { now, east },
            names: OnceCell::new(),
            notes: Some(OnceCell::new()),
        }
    }

    /// The id `id` cut as short as tells it apart.
    fn short(&self, id: &str) -> Res<String> {
        Ok(
            match self.repo.map(Repository::abbrev).transpose()?.flatten() {
                Some(abbrev) => abbrev.of(&id.parse()?)?,
                None => id[..7.min(id.len())].to_owned(),
            },
        )
    }

    /// `commit` as `git describe` names it, with nothing where no tag
    /// leads to it.
    fn described(&self, commit: &ObjectId, options: &describe::Options) -> Res<String> {
        let Some(repo) = self.repo else {
            return Ok(String::new());
        };
        let short = |oid: &ObjectId| match (options.abbrev, repo.abbrev()?) {
            (Some(digits), Some(abbrev)) => Ok(abbrev.from_len(digits.max(4)).of(oid)?),
            _ => self.short(&oid.to_string()),
        };
        Ok(describe::describe(repo, *commit, options, &short)?.unwrap_or_default())
    }

    /// The refs that name commits, read the first time one is asked for.
    fn names(&self) -> Res<&decorate::Names> {
        if self.names.get().is_none() {
            let names = match self.repo {
                Some(repo) => decorate::Names::read(repo, self.head)?,
                None => decorate::Names::default(),
            };
            let _ = self.names.set(names);
        }
        Ok(self.names.get().expect("just set"))
    }

    /// The same for a command that shows no notes.
    pub(crate) fn without_notes(mut self) -> Self {
        self.notes = None;
        self
    }

    /// The note git shows with `commit`, empty where it has none; `None`
    /// for a command that shows no notes.
    fn note(&self, commit: &ObjectId) -> Res<Option<Vec<u8>>> {
        let (Some(repo), Some(notes)) = (self.repo, &self.notes) else {
            return Ok(self.notes.as_ref().map(|_| Vec::new()));
        };
        if notes.get().is_none() {
            let _ = notes.set(crate::meta::Notes::at(repo, SHOWN_NOTES)?);
        }
        Ok(Some(match notes.get().expect("just set") {
            Some(notes) => notes.text(repo, *commit)?.unwrap_or_default(),
            None => Vec::new(),
        }))
    }
}

/// A commit as a format reads it.
pub(crate) struct Shown<'a> {
    pub(crate) oid: &'a ObjectId,
    /// the object, its message in the encoding of the output
    pub(crate) payload: &'a [u8],
    /// the encoding the object says its message is in
    pub(crate) encoding: Option<&'a [u8]>,
    pub(crate) around: &'a Around<'a>,
}

/// The encoding the commit object `data` names for its message.
pub(crate) fn encoding_of(data: &[u8]) -> Option<&[u8]> {
    let headers = data.find(b"\n\n").map_or(data, |at| &data[..at]);
    let mut lines = headers.lines();
    lines.find_map(|line| line.strip_prefix(b"encoding "))
}

impl Format {
    pub(crate) fn is_empty(&self) -> bool {
        self.template.is_empty()
    }

    /// The format with each placeholder filled in from `commit`. What
    /// is no placeholder of git's stays as it is written.
    pub(crate) fn expand(&self, out: &mut Vec<u8>, commit: &Shown) -> Res<()> {
        let parsed = commit::Parsed::of(commit);
        let mut state = commit::State::default();
        // columns and wrapping are counted from where the commit starts
        let mut laid = Vec::new();
        let mut rest = &self.template[..];
        while let Some(at) = rest.find_byte(b'%') {
            laid.extend_from_slice(&rest[..at]);
            rest = &rest[at + 1..];
            let taken = match rest.first() {
                Some(b'%') => 1,
                _ => parsed.item(&mut laid, rest, &mut state)?,
            };
            if taken == 0 || rest.first() == Some(&b'%') {
                laid.push(b'%');
            }
            rest = &rest[taken..];
        }
        laid.extend_from_slice(rest);
        state.wrapping.rewrap(&mut laid, wrap::Wrap::default());
        out.extend_from_slice(&laid);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(template: &str, payload: &[u8]) -> String {
        let oid: ObjectId = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        let Layout::User(format) = Layout::of("oneline", Some(template)).unwrap() else {
            unreachable!()
        };
        let mut out = Vec::new();
        let around = Around {
            repo: None,
            head: "HEAD",
            source: Source::Untold,
            clock: Clock {
                now: 1_700_000_000,
                east: 0,
            },
            names: OnceCell::new(),
            notes: Some(OnceCell::new()),
        };
        let commit = Shown {
            oid: &oid,
            payload,
            encoding: None,
            around: &around,
        };
        format.expand(&mut out, &commit).unwrap();
        String::from_utf8(out).unwrap()
    }

    const COMMIT: &[u8] = b"tree aaaaaaaaaabbbbbbbbbbccccccccccdddddddddd\n\
parent 1111111111222222222233333333334444444444\n\
parent 5555555555666666666677777777778888888888\n\
author A U Thor <a@e.x> 1700000120 +0900\n\
committer C O Mitter <c@e.x> 1699999999 -0330\n\
\n\
\n  \nfirst  \nline\n\n\nbody one\n\nbody two\n";

    #[test]
    fn placeholders_are_filled_in_and_the_rest_stays() {
        assert_eq!(
            filled("%H %h|%T %t|%P|%p", COMMIT),
            "0123456789abcdef0123456789abcdef01234567 0123456|\
             aaaaaaaaaabbbbbbbbbbccccccccccdddddddddd aaaaaaa|\
             1111111111222222222233333333334444444444 5555555555666666666677777777778888888888|\
             1111111 5555555"
        );
        assert_eq!(
            filled("%an <%ae> %at|%cn <%ce> %ct", COMMIT),
            "A U Thor <a@e.x> 1700000120|C O Mitter <c@e.x> 1699999999"
        );
        assert_eq!(
            filled("[%s][%b]", COMMIT),
            "[first line][body one\n\nbody two\n]"
        );
        assert_eq!(
            filled("%B", COMMIT),
            "\n  \nfirst  \nline\n\n\nbody one\n\nbody two\n"
        );
        assert_eq!(
            filled("a%nb%%c%x41%x1f%xzz%Q%", COMMIT),
            "a\nb%cA\x1f%xzz%Q%"
        );
        assert_eq!(filled("[%az%cq]", COMMIT), "[%az%cq]");
    }

    #[test]
    fn what_comes_before_a_placeholder_lays_it_out() {
        assert_eq!(filled("[%<(12)%an]", COMMIT), "[A U Thor    ]");
        assert_eq!(filled("[%>(12)%an]", COMMIT), "[    A U Thor]");
        assert_eq!(filled("[%><(12)%an]", COMMIT), "[  A U Thor  ]");
        assert_eq!(filled("[%<(6,trunc)%an]", COMMIT), "[A U ..]");
        assert_eq!(filled("[%<(6,ltrunc)%an]", COMMIT), "[..Thor]");
        assert_eq!(filled("[%<(6,mtrunc)%an]", COMMIT), "[A ..or]");
        assert_eq!(filled("ab%<|(8)%ae|", COMMIT), "aba@e.x |");
        assert_eq!(filled("a   %>>(6)%an|", COMMIT), "a A U Thor|");
        assert_eq!(
            filled("%s%+b|%s% s|x%n%-e|", COMMIT),
            "first line\nbody one\n\nbody two\n|first line first line|x|"
        );
        assert_eq!(
            filled("%w(9,1,2)%s %s%w()|", COMMIT),
            " first\n  line\n  first\n  line|"
        );
        assert_eq!(
            filled("%m|%G?|%GT|%GS|%gd|%f|%al", COMMIT),
            ">|N|undefined|||first|a"
        );
        assert_eq!(
            filled("%Cred%C(bold)a%C(always,bold red)b%Creset", COMMIT),
            "a\x1b[1;31mb"
        );
    }

    #[test]
    fn dates_are_in_the_zone_the_commit_carries() {
        assert_eq!(filled("%ad", COMMIT), "Wed Nov 15 07:15:20 2023 +0900");
        assert_eq!(filled("%aD", COMMIT), "Wed, 15 Nov 2023 07:15:20 +0900");
        assert_eq!(filled("%ai", COMMIT), "2023-11-15 07:15:20 +0900");
        assert_eq!(filled("%aI", COMMIT), "2023-11-15T07:15:20+09:00");
        assert_eq!(filled("%as", COMMIT), "2023-11-15");
        assert_eq!(filled("%cd", COMMIT), "Tue Nov 14 18:43:19 2023 -0330");
        assert_eq!(filled("%cI", COMMIT), "2023-11-14T18:43:19-03:30");
    }

    #[test]
    fn a_layout_is_named_or_given_as_a_format() {
        let separates = |pretty, format| match Layout::of(pretty, format).unwrap() {
            Layout::User(format) => Some(format.separates),
            _ => None,
        };
        assert_eq!(separates("oneline", None), None);
        assert_eq!(separates("raw", None), None);
        assert_eq!(separates("format:%h", None), Some(true));
        assert_eq!(separates("tformat:%h", None), Some(false));
        assert_eq!(separates("%h", None), Some(false));
        assert_eq!(separates("oneline", Some("")), Some(false));
        assert!(Layout::of("medium", None).is_err());
    }
}
