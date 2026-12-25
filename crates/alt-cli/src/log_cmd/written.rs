//! A log written commit by commit: what is worked out once for all of
//! them, and what one commit comes to.

use std::io::Write;

use alt_git_codec::ObjectId;
use alt_repo::Repository;

use super::{LogArgs, Res};
use crate::log_format::{reencode, write_raw};
use crate::log_names::Listing;
use crate::native::pathspec::Place;
use crate::pretty::{Around, Layout, Shown, Source};

/// What a log carries from one commit to the next.
pub(super) struct Written<'a> {
    repo: &'a Repository,
    args: &'a LogArgs,
    /// the ref that is HEAD where the command runs
    head: &'a str,
    layout: Layout,
    around: Around<'a>,
    /// how the files of each commit are listed, where they are
    listing: Option<Listing>,
    /// read by the first commit of a one-line log, which alone shows the
    /// message a note has for a commit
    notes: Option<Option<crate::meta::Notes>>,
    pub(super) first: bool,
    converted: Vec<u8>,
    /// one for the whole log, made by the first patch: a log without
    /// patches reads neither the config nor the size of the store
    style: Option<crate::file_header::Style<'a>>,
}

impl<'a> Written<'a> {
    pub(super) fn new(
        repo: &'a Repository,
        args: &'a LogArgs,
        at: &'a Place,
        named: &str,
    ) -> Res<Self> {
        let pretty = if args.oneline {
            "oneline"
        } else {
            &args.pretty
        };
        let source = Source::of(named, args.rev(), args.first_parent);
        let listing = match args.name_only || args.name_status {
            true => Some(Listing::of(repo, args.name_status, args.merges())?),
            false => None,
        };
        Ok(Written {
            repo,
            args,
            head: &at.head,
            layout: Layout::of(pretty, args.format.as_deref())?,
            around: Around::of(repo, at, source),
            listing,
            notes: None,
            first: true,
            converted: Vec::new(),
            style: None,
        })
    }

    /// Writes the commit `oid`, the object `data`: its header as the
    /// layout has it, then its files or its patch where they are asked for.
    pub(super) fn commit(&mut self, out: &mut impl Write, oid: &ObjectId, data: &[u8]) -> Res<()> {
        let (repo, args) = (self.repo, self.args);
        let payload = reencode(data, &mut self.converted);
        let names = match &self.listing {
            Some(listing) => crate::log_names::of(repo, oid, listing)?,
            None => Default::default(),
        };
        // a blank line sets the files apart from all but a one-line header
        let mut apart = true;
        match &self.layout {
            // raw shows the stored object as is
            Layout::Raw => {
                let named = self.named(oid)?;
                write_raw(out, (oid, &named), &payload, &mut self.first)?
            }
            Layout::Oneline => {
                let notes = match &self.notes {
                    Some(notes) => notes,
                    None => self.notes.insert(crate::meta::Notes::of(repo)?),
                };
                let note = crate::meta::Notes::message(notes, repo, *oid)?;
                let named = self.named(oid)?;
                args.write_line(out, (repo, oid), (note, &named), &payload)?;
                apart = false;
            }
            Layout::User(format) => {
                if format.separates && !std::mem::take(&mut self.first) {
                    out.write_all(b"\n")?;
                }
                self.first = false;
                let shown = Shown {
                    oid,
                    payload: &payload,
                    encoding: crate::pretty::encoding_of(data),
                    around: &self.around,
                };
                apart = write_format(out, format, &shown, names.part)?;
            }
        }
        if names.part {
            if apart {
                out.write_all(b"\n")?;
            }
            out.write_all(&names.lines)?;
        }
        if args.patch {
            let header = match &self.layout {
                Layout::Oneline => Header::OneLine,
                Layout::User(format) if format.separates => Header::Separated,
                Layout::User(format) if format.is_empty() => Header::Bare,
                _ => Header::Ended,
            };
            write_patch(out, repo, args, oid, (self.head, header), &mut self.style)?;
        }
        Ok(())
    }
}

impl Written<'_> {
    /// The refs that name `commit`, as `--decorate` has them shown after
    /// its id; nothing without it.
    fn named(&self, commit: &ObjectId) -> Res<String> {
        let Some(full) = self.args.decorated() else {
            return Ok(String::new());
        };
        let mut named = Vec::new();
        self.around.decorate(&mut named, commit, full)?;
        Ok(String::from_utf8_lossy(&named).into_owned())
    }
}

/// Writes `shown` as `format` lays it out, with the newline that ends
/// it or sets apart from it what follows, of which there is `more`;
/// whether a blank line is to set the files of the commit apart.
fn write_format(
    out: &mut impl Write,
    format: &crate::pretty::Format,
    shown: &Shown,
    more: bool,
) -> Res<bool> {
    let mut line = Vec::new();
    format.expand(&mut line, shown)?;
    let apart = !format.is_empty() && !format.separates;
    if apart || (format.separates && more) {
        line.push(b'\n');
    }
    out.write_all(&line)?;
    Ok(apart)
}

/// What a patch comes after.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Header {
    OneLine,
    /// one of a layout that ends no commit with a newline
    Separated,
    /// none at all
    Bare,
    Ended,
}

/// One commit's patch, after its header; makes `style` if no patch has yet.
fn write_patch<'r>(
    out: &mut impl Write,
    repo: &'r Repository,
    args: &LogArgs,
    oid: &ObjectId,
    (head, header): (&str, Header),
    style: &mut Option<crate::file_header::Style<'r>>,
) -> Result<(), Box<dyn std::error::Error>> {
    // as in git, a blank line sets a patch apart from every header
    // but the one-line one, and a combined diff from that one too; none
    // where the layout only sets commits apart
    use crate::patch::Section;
    let mut patch = Vec::new();
    let style = match &*style {
        Some(style) => style,
        None => style.insert(crate::patch::style(repo, head)?),
    };
    let shown = crate::patch::write_commit(&mut patch, repo, oid, args.combined, style)?;
    let apart = match header {
        Header::OneLine => shown == Section::Combined,
        // the newline the header was not ended with
        Header::Separated => shown != Section::None,
        Header::Bare => false,
        Header::Ended => shown != Section::None,
    };
    if apart {
        out.write_all(b"\n")?;
    }
    out.write_all(&patch)?;
    Ok(())
}
