//! The arguments of the commands that look at the working tree. Each
//! type has the name of its command and each field the name it had in the
//! command itself: both are part of what a durable request records.

#[derive(alt_args::Args)]
pub struct Add {
    /// Paths to stage; `.` stages the directory the command runs in
    #[arg(hint = "path-add")]
    pub paths: Vec<String>,
    /// Store every tracked file among the paths again, as the
    /// attributes and line-ending settings now in force clean it
    #[arg(long)]
    pub renormalize: bool,
    /// Stage files that an ignore rule hides as well
    #[arg(short = 'f', long = "force")]
    pub forced: bool,
    /// Stage what changed in the files the index has, and no new file:
    /// in the whole tree when no path is given
    #[arg(short = 'u', long)]
    pub update: bool,
    /// Stage every change, new files as well: in the whole tree when no
    /// path is given
    #[arg(short = 'A', long)]
    pub all: bool,
    /// Emit a structured JSON result instead of the human line
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Status {
    /// Which untracked files to show: `no`, `normal` (a directory with
    /// nothing tracked in it as one path) or `all`, or a boolean for
    /// `normal` or `no`; `all` when the option is given without a mode,
    /// and without the option what `status.showUntrackedFiles` sets
    #[arg(
        short = 'u',
        long = "untracked-files",
        value_name = "MODE",
        default_missing_value = "all",
        hint = none,
    )]
    pub untracked_files: Option<String>,
    /// Emit a stable JSON object instead of the human-readable view
    #[arg(long)]
    pub json: bool,
    /// One line for each path, as git's porcelain format `v1` has it: two
    /// letters for the index and the files, then its name from the root
    #[arg(long, value_name = "VERSION", default_missing_value = "v1", value_parser = ["v1", "1"], conflicts_with = "json", hint = none)]
    pub porcelain: Option<String>,
    /// Read every tracked file and compare what it holds, instead of taking
    /// a file for unchanged while its size and times are those last recorded
    /// for it; what is recorded is made anew from what is read
    #[arg(long = "no-stat")]
    pub no_stat: bool,
}

impl Status {
    pub fn untracked(&self) -> Option<&str> {
        self.untracked_files.as_deref()
    }
}

#[derive(alt_args::Args)]
pub struct Restore {
    /// Paths to restore; `.` is the directory the command runs in
    #[arg(hint = "path-tracked")]
    pub paths: Vec<String>,
    /// Restore the index, from HEAD unless a source is given
    #[arg(short = 'S', long)]
    pub staged: bool,
    /// Restore the files; what is restored where --staged is not given
    #[arg(short = 'W', long)]
    pub worktree: bool,
    /// The commit to restore from: the index for the files alone, else
    /// HEAD, where none is given
    #[arg(short = 's', long, value_name = "REV", hint = "rev")]
    pub source: Option<String>,
    /// For a path in conflict, restore the file of the current branch
    #[arg(long, conflicts_with = "theirs")]
    pub ours: bool,
    /// For a path in conflict, restore the file of the branch merged in
    #[arg(long)]
    pub theirs: bool,
    /// Emit a structured JSON result instead of printing nothing
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Checkout {
    /// A branch to switch to, or paths to restore from the index; a
    /// revision before the paths restores them from it, index and files
    #[arg(hint = "path-tracked")]
    pub names: Vec<String>,
    /// Paths to restore, where a name before them could be taken for
    /// a branch or a revision
    #[arg(last = true, hint = "path-tracked")]
    pub paths: Vec<String>,
    #[arg(dashed = true)]
    pub dashed: bool,
    /// Create the branch named before switching to it
    #[arg(short = 'b')]
    pub create: bool,
    /// Create the branch named before switching to it, or put the one
    /// of that name at the start named
    #[arg(short = 'B', conflicts_with = "create")]
    pub create_over: bool,
    /// For a path in conflict, check out the file of the current branch
    #[arg(long, conflicts_with = "theirs")]
    pub ours: bool,
    /// For a path in conflict, check out the file of the branch merged in
    #[arg(long)]
    pub theirs: bool,
    /// Emit a structured JSON result instead of the human line
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Reset {
    /// The commit to reset to, HEAD where none is given, and paths: with
    /// paths, their index entries are reset and nothing else
    #[arg(hint = "rev")]
    pub names: Vec<String>,
    /// Paths, where a name before them could be taken for a revision
    #[arg(last = true, hint = "path-tracked")]
    pub paths: Vec<String>,
    #[arg(dashed = true)]
    pub dashed: bool,
    /// Move the branch and leave the index and the files as they are
    #[arg(long, conflicts_with_all = ["mixed", "hard"])]
    pub soft: bool,
    /// Move the branch and reset the index; the files stay (the default)
    #[arg(long, conflicts_with = "hard")]
    pub mixed: bool,
    /// Move the branch and reset the index and the files
    #[arg(long)]
    pub hard: bool,
    /// Say nothing of what is left unstaged or where HEAD is
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human lines
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Rm {
    /// Files to remove; a directory only with -r
    #[arg(hint = "path-tracked")]
    pub paths: Vec<String>,
    /// Remove the index entries and leave the files
    #[arg(long)]
    pub cached: bool,
    /// Remove what lies beneath a directory given
    #[arg(short = 'r')]
    pub recursive: bool,
    /// Remove a file whose changes are nowhere else as well
    #[arg(short = 'f', long = "force")]
    pub forced: bool,
    /// Pass over a path that names no file of the index
    #[arg(long = "ignore-unmatch")]
    pub ignore_unmatch: bool,
    /// Say what would be removed and remove nothing
    #[arg(short = 'n', long = "dry-run")]
    pub dry_run: bool,
    /// Do not say what is removed
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human lines
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Mv {
    /// The file or directory to rename and its new name, or what to move
    /// and the directory to move it into
    #[arg(hint = "path-tracked")]
    pub paths: Vec<String>,
    /// Write over a file at the new name
    #[arg(short = 'f', long = "force")]
    pub forced: bool,
    /// Pass over a source that cannot be moved
    #[arg(short = 'k')]
    pub skip_errors: bool,
    /// Say what would be renamed and rename nothing
    #[arg(short = 'n', long = "dry-run")]
    pub dry_run: bool,
    /// Say each rename
    #[arg(short = 'v', long)]
    pub verbose: bool,
    /// Emit a structured JSON result instead of the human lines
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Stash {
    /// What to do: push (the default), list, show, apply, pop, drop or clear;
    /// then the entry it is done to, as `stash@{1}` or `1`, the latest
    /// where none is named, or after push the paths to put away
    #[arg(hint = none)]
    pub words: Vec<String>,
    /// With push: the paths to put away and no other
    #[arg(last = true, hint = "path-tracked")]
    pub paths: Vec<String>,
    /// With push: the message of the entry
    #[arg(short = 'm', long, hint = none)]
    pub message: Option<String>,
    /// With push: put the untracked files away as well
    #[arg(short = 'u', long = "include-untracked")]
    pub include_untracked: bool,
    /// With apply and pop: bring back as staged what was staged
    #[arg(long)]
    pub index: bool,
    /// With show: the patch of the entry instead of the summary
    #[arg(short = 'p', long)]
    pub patch: bool,
    /// Do not say what was saved, applied or dropped
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human lines
    #[arg(long)]
    pub json: bool,
}

impl Stash {
    /// Whether the command only reads the stack.
    pub fn reads(&self) -> bool {
        self.words
            .first()
            .is_some_and(|verb| verb == "list" || verb == "show")
    }
}

#[derive(alt_args::Args)]
pub struct Diff {
    /// What to compare: nothing for the index and the files; one commit
    /// for that commit and the files; two commits, or `A..B`, for one and
    /// the other; `A...B` for what B changed since the two parted
    #[arg(hint = "rev")]
    pub revs: Vec<String>,
    /// Only what changed at these paths
    #[arg(last = true, hint = "path-tracked")]
    pub paths: Vec<String>,
    #[arg(dashed = true)]
    pub dashed: bool,
    /// Compare with the index in place of the files: HEAD, or the commit
    /// given, against what is staged
    #[arg(long, visible_alias = "staged")]
    pub cached: bool,
    /// Emit a structured JSON diff instead of unified text
    #[arg(long)]
    pub json: bool,
    /// Show an AST-level diff per supported language: item-level
    /// logical vs format-only changes for `.rs` files; line/binary diff
    /// for files without a parser.
    #[arg(long)]
    pub semantic: bool,
    /// Print the path of each file that changed and nothing else
    #[arg(long = "name-only", conflicts_with_all = ["name_status", "stat", "json"])]
    pub name_only: bool,
    /// Print a letter for how each file changed, and its path
    #[arg(long = "name-status", conflicts_with_all = ["stat", "json"])]
    pub name_status: bool,
    /// Print how many lines changed in each file, and in all
    #[arg(long, conflicts_with = "json")]
    pub stat: bool,
    /// Only the files whose letter is among LETTERS (`A`dded, `D`eleted,
    /// `M`odified, `R`enamed, `T`ype changed, `U`nmerged), or none of
    /// those in small letters, in whatever form the diff is printed
    #[arg(long = "diff-filter", value_name = "LETTERS", hint = none)]
    pub diff_filter: Option<String>,
}

impl Diff {
    pub fn request(&self) -> crate::native::DiffRequest<'_> {
        use crate::native::Summary;
        let summary = match (self.name_only, self.name_status, self.stat) {
            (true, ..) => Some(Summary::NameOnly),
            (_, true, _) => Some(Summary::NameStatus),
            (_, _, true) => Some(Summary::Stat),
            _ => None,
        };
        crate::native::DiffRequest {
            words: crate::rev_or_path::Words {
                before: &self.revs,
                dashed: self.dashed,
                after: &self.paths,
            },
            cached: self.cached,
            json: self.json,
            semantic: self.semantic,
            summary,
            filter: self.diff_filter.as_deref(),
        }
    }
}
