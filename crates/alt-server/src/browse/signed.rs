//! Who a commit says it is by, as a page shows it. Every response that names
//! the author or the committer of a commit is made here, and nowhere else: an
//! address that counts as an account is shown as that account shows itself, and
//! what the object says in its place is told to that account and to whoever
//! administers the instance, and to nobody else. An address that counts as no
//! account and that an account holds and does not show is left out for
//! everyone else, with nothing said of whose it is.
use super::display;
use alt_git_codec::{Commit, Ident};
use alt_server_store::{Credential, Result, Store, Whose};

#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct Signer {
    /// the name the account shows, or the one the object has
    pub(super) name: String,
    /// the address the account shows, where it shows one, or the one the object has
    pub(super) email: Option<String>,
    /// seconds since the epoch, as the object has them
    pub(super) at: Option<String>,
    /// the object has an address that is not shown, and no account is named for it
    #[json(skip_serializing_if = "is_false")]
    pub(super) email_withheld: bool,
    pub(super) account: Option<SignerAccount>,
    /// what the object says, where whoever asks may be told
    #[json(skip_serializing_if = "Option::is_none")]
    pub(super) written: Option<Written>,
}
fn is_false(value: &bool) -> bool {
    !value
}
/// the account an address counted as; its page is asked for by the login
/// name, or by the id where it goes by no name any more
#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct SignerAccount {
    pub(super) id: String,
    pub(super) login_name: Option<String>,
    pub(super) disabled: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct Written {
    pub(super) name: String,
    pub(super) email: String,
}

/// A line of an object as it is shown while nobody was asked whose it is, and
/// what to ask with.
pub(super) struct Line {
    pub(super) signer: Signer,
    asked: Option<(String, i64)>,
}

/// The author and the committer of `commit`, each the line Git reads as it.
pub(super) fn lines(commit: &Commit) -> [Line; 2] {
    let object = commit.serialize();
    [b"author".as_slice(), b"committer"].map(|name| line(Ident::line(&object, name)))
}

/// `line` as the object has it and as Git reads it: an `author`, `committer`
/// or `tagger` line, or none. A line that does not say when is asked of as one
/// signed before anyone had an address, as Git orders it before every other.
fn line(line: Option<&[u8]>) -> Line {
    let Some(ident) = line.and_then(Ident::parse) else {
        let name = line.map(display).unwrap_or_default();
        let signer = Signer {
            name,
            email: None,
            at: None,
            email_withheld: false,
            account: None,
            written: None,
        };
        return Line {
            signer,
            asked: None,
        };
    };
    let signer = Signer {
        name: display(ident.name),
        email: Some(display(ident.email)),
        at: ident.seconds.map(|seconds| seconds.to_string()),
        email_withheld: false,
        account: None,
        written: None,
    };
    // an address that is no text is no account's
    let email = std::str::from_utf8(ident.email).ok();
    let asked = email.map(|email| (email.to_owned(), ident.seconds.unwrap_or(0)));
    Line { signer, asked }
}

/// The lines of a page as `credential` is shown them: whose each is, asked of
/// the store once for all of them.
pub(super) fn shown(
    store: &mut Store,
    credential: &Credential,
    lines: Vec<Line>,
) -> Result<Vec<Signer>> {
    let asked: Vec<(&str, i64)> = (lines.iter())
        .filter_map(|line| line.asked.as_ref())
        .map(|(email, at)| (email.as_str(), *at))
        .collect();
    let mut found = store.attributed(credential, &asked)?.into_iter();
    let shown = lines.into_iter().map(|line| {
        let whose = line.asked.as_ref().and_then(|_| found.next());
        let written = line.signer;
        let account = match whose.unwrap_or(Whose::Nobody) {
            Whose::Account(account) => account,
            Whose::Nobody => return written,
            Whose::Withheld => {
                return Signer {
                    email: None,
                    email_withheld: true,
                    ..written
                };
            }
        };
        Signer {
            name: display(account.display_name.as_bytes()),
            email: account.public_email,
            at: written.at,
            email_withheld: false,
            written: account.told_written.then(|| Written {
                name: written.name,
                email: written.email.unwrap_or_default(),
            }),
            account: Some(SignerAccount {
                id: account.id,
                login_name: account.login_name,
                disabled: account.disabled,
            }),
        }
    });
    Ok(shown.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_shown_as_the_object_has_it_until_it_is_asked_whose_it_is() {
        let read = line(Some(b"A U Thor <A@Example.com> 1700000000 +0900"));
        assert_eq!(
            (read.signer.name.as_str(), read.signer.email.as_deref()),
            ("A U Thor", Some("A@Example.com"))
        );
        assert_eq!(read.signer.at.as_deref(), Some("1700000000"));
        assert_eq!(
            read.asked,
            Some(("A@Example.com".to_owned(), 1_700_000_000))
        );
        // a line without an address, and no line: shown as it is, and asked of nobody
        let bare = line(Some(b"somebody\x01"));
        assert_eq!(
            (bare.signer.name.as_str(), bare.asked),
            ("somebody\\u{1}", None)
        );
        let none = line(None);
        assert_eq!(
            (none.signer.name.as_str(), none.signer.email, none.asked),
            ("", None, None)
        );
        // an address that is no text; a line that does not say when
        assert_eq!(line(Some(b"A <\xff@example.com> 1 +0000")).asked, None);
        let undated = line(Some(b"A <a@example.com>"));
        assert_eq!(undated.asked, Some(("a@example.com".to_owned(), 0)));
        assert_eq!(undated.signer.at, None);
    }

    #[test]
    fn the_lines_of_a_commit_are_the_ones_git_reads() {
        let commit = b"tree 1\nauthor A <first@example.com> <a@example.com> 7 +0000\n\
            committer B <b@example.com> 8 +0000\ncommitter C <c@example.com> 9 +0000\n\nm\n";
        let [author, committer] = lines(&Commit::parse(commit).unwrap());
        assert_eq!(author.asked, Some(("first@example.com".to_owned(), 7)));
        assert_eq!(committer.asked, Some(("c@example.com".to_owned(), 9)));
    }
}
