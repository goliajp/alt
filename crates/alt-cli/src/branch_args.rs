//! The arguments of `alt init`, `alt branch`, `alt switch` and of the
//! commands that talk to a remote.

#[derive(alt_args::Args)]
pub struct Branch {
    /// The branch to create; with -d or -D the first branch to delete;
    /// with --list the first pattern of the branches listed; with -m or
    /// -M the old name, or the new one where it is alone
    #[arg(hint = "branch-word")]
    pub name: Option<String>,
    /// Where the new branch starts: a branch, a tag or a commit (HEAD
    /// where none is given); with -m or -M the new name; with -d, -D or
    /// --list a second name or pattern
    #[arg(hint = "branch-word")]
    pub start: Option<String>,
    /// With -d, -D or --list, the names or patterns past the second
    #[arg(value_name = "NAME", hint = "branch-word")]
    pub more: Vec<String>,
    /// Delete the branches named, each only where it is merged into its
    /// upstream, or into HEAD where it has none
    #[arg(short = 'd', long = "delete", conflicts_with_all = ["rename", "rename_over", "list_branches"])]
    pub delete: bool,
    /// Delete the branches named, merged or not
    #[arg(short = 'D', conflicts_with_all = ["rename", "rename_over", "list_branches"])]
    pub delete_force: bool,
    /// With -d, the branches are remote-tracking ones (`<remote>/<branch>`);
    /// without, list the remote-tracking branches
    #[arg(short = 'r', long = "remotes")]
    pub remotes: bool,
    /// Put the branch at the start named, or at HEAD, though there is
    /// one of the name already; with -d, delete it though it is not merged
    #[arg(short = 'f', long = "force", conflicts_with_all = ["rename", "rename_over"])]
    pub force_move: bool,
    /// Rename a branch: `-m [<old>] <new>`, the current one where one
    /// name is given
    #[arg(short = 'm', long = "move", conflicts_with_all = ["rename_over", "list_branches"])]
    pub rename: bool,
    /// Rename as -m does, though there is a branch of the new name
    #[arg(short = 'M', conflicts_with = "list_branches")]
    pub rename_over: bool,
    /// List the branches, those a pattern matches where patterns are given
    #[arg(short = 'l', long = "list", id = "list_branches")]
    pub list: bool,
    /// Emit the branch list as a stable JSON object
    #[arg(long)]
    pub json: bool,
    /// Print the name of the branch HEAD is on, nothing where HEAD is
    /// detached at a commit
    #[arg(long = "show-current", conflicts_with_all = ["delete", "delete_force", "rename", "rename_over", "list_branches"])]
    pub show_current: bool,
    /// List the remote-tracking branches after the local ones
    #[arg(short = 'a', long = "all", id = "all_branches")]
    pub all: bool,
    /// List each branch with its commit and the subject of it, and how
    /// far it is from its upstream; given twice, with the upstream's name
    /// and where another workspace has the branch
    #[arg(short = 'v', long = "verbose", id = "branch_verbose", action = count)]
    pub verbose: u8,
    /// Have the new branch follow the branch it starts at, a local one as
    /// well (`direct`, where no mode is given), or follow what that one
    /// follows (`inherit`)
    #[arg(short = 't', long = "track", value_name = "MODE", default_missing_value = "direct", conflicts_with = "no_track", hint = none)]
    pub track: Option<String>,
    /// Have the new branch follow nothing, though it starts at a branch
    /// of a remote
    #[arg(long = "no-track")]
    pub no_track: bool,
    /// Have the branch named, the current one where none is, follow the
    /// branch given
    #[arg(short = 'u', long = "set-upstream-to", value_name = "UPSTREAM", conflicts_with_all = ["delete", "delete_force", "rename", "rename_over", "list_branches", "show_current", "unset_upstream"], hint = "branch")]
    pub set_upstream_to: Option<String>,
    /// Have the branch named, the current one where none is, follow
    /// nothing
    #[arg(long = "unset-upstream", conflicts_with_all = ["delete", "delete_force", "rename", "rename_over", "list_branches", "show_current"])]
    pub unset_upstream: bool,
    /// Print nothing of what was done, only errors and warnings
    #[arg(short = 'q', long)]
    pub quiet: bool,
}

impl Branch {
    /// The names given, in their order.
    pub fn names(&self) -> Vec<String> {
        let given = self.name.iter().chain(&self.start).chain(&self.more);
        given.cloned().collect()
    }

    /// Whether the branches are listed, and nothing is changed.
    pub fn lists(&self) -> bool {
        let deletes = self.delete || self.delete_force;
        let renames = self.rename || self.rename_over;
        let upstream = self.set_upstream_to.is_some() || self.unset_upstream;
        !deletes && !renames && !upstream && (self.list || self.verbose > 0 || self.name.is_none())
    }
}

#[derive(alt_args::Args)]
pub struct Switch {
    /// Branch to switch to; `-` for the one left last; with --detach, a
    /// commit (the current one where none is given)
    #[arg(hint = "branch")]
    pub name: Option<String>,
    /// With -c, where the new branch starts: a branch, a tag or a
    /// commit (the current commit where none is given)
    #[arg(hint = "rev")]
    pub start: Option<String>,
    /// Create the branch before switching
    #[arg(short = 'c')]
    pub create: bool,
    /// Create the branch before switching, or put the one of that name
    /// at the start named
    #[arg(short = 'C', conflicts_with = "create")]
    pub create_over: bool,
    /// Leave HEAD at the commit named, on no branch
    #[arg(short = 'd', long)]
    pub detach: bool,
    /// Throw away what is not committed, and files nothing tracks that
    /// stand where the commit switched to has some
    #[arg(short = 'f', long = "force", id = "checkout_force")]
    pub force: bool,
    /// Throw away what is not committed
    #[arg(long)]
    pub discard_changes: bool,
    /// Report progress; taken, and nothing is reported
    #[arg(long)]
    pub progress: bool,
    /// Report no progress
    #[arg(long)]
    pub no_progress: bool,
    /// Print nothing but errors and warnings
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human line
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Init {
    /// Directory to create the repo in (default: current directory)
    #[arg(hint = dir)]
    pub dir: Option<std::path::PathBuf>,
    /// Print nothing but errors and warnings
    #[arg(short = 'q', long)]
    pub quiet: bool,
}

#[derive(alt_args::Args)]
pub struct LsRemote {
    /// The remote, by its name or its URL
    #[arg(default_value = "origin", hint = "remote")]
    pub remote: String,
    /// Only the refs whose last parts a pattern matches: `main` for
    /// `refs/heads/main`, `v*` for every tag that begins with `v`
    #[arg(hint = none)]
    pub patterns: Vec<String>,
    /// Only the branches (with `--tags`, the branches and the tags)
    #[arg(long, visible_alias = "branches")]
    pub heads: bool,
    /// Only the tags
    #[arg(short = 't', long)]
    pub tags: bool,
    /// Neither `HEAD` nor the objects annotated tags point at
    #[arg(long)]
    pub refs: bool,
}

#[derive(alt_args::Args)]
pub struct Fetch {
    /// Remote name (defaults to `origin`)
    #[arg(default_value = "origin", hint = "remote")]
    pub remote: String,
    /// Refspecs to fetch (defaults to the remote's configured refspec)
    #[arg(hint = none)]
    pub refspecs: Vec<String>,
    /// Delete the remote-tracking refs of branches the remote no longer
    /// has (default: `remote.<name>.prune`, then `fetch.prune`)
    #[arg(short = 'p', long, conflicts_with = "no_prune")]
    pub prune: bool,
    /// Keep the remote-tracking refs of branches the remote no longer has
    #[arg(long = "no-prune")]
    pub no_prune: bool,
    /// Say nothing of what was fetched
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human view
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Push {
    /// Remote name (defaults to `origin`)
    #[arg(default_value = "origin", hint = "remote")]
    pub remote: String,
    /// Refspecs to push (`<src>:<dst>` or just `<src>` — defaults to
    /// the current branch onto its same-named remote branch)
    #[arg(hint = "refspec")]
    pub refspecs: Vec<String>,
    /// Force the update (allow non-fast-forward); the server still
    /// enforces its own policy
    #[arg(short = 'f', long)]
    pub force: bool,
    /// Say what would be pushed, as git says it, and push nothing
    #[arg(short = 'n', long, id = "push_dry_run")]
    pub dry_run: bool,
    /// Emit a structured JSON result instead of the human view
    #[arg(long)]
    pub json: bool,
    /// Delete the refs of the remote named, instead of pushing to them
    #[arg(short = 'd', long = "delete", id = "push_delete")]
    pub delete: bool,
    /// Push every tag as well as what the refspecs name
    #[arg(long = "tags", id = "push_tags")]
    pub tags: bool,
    /// Have each branch pushed follow the branch it was pushed to
    #[arg(short = 'u', long = "set-upstream", id = "set_upstream")]
    pub set_upstream: bool,
}

#[derive(alt_args::Args)]
pub struct Clone {
    /// The repository: a remote URL (e.g.
    /// `https://github.com/user/repo.git`), a path or a `file://` URL
    #[arg(hint = none)]
    pub url: String,
    /// Destination directory (defaults to the URL's last path
    /// segment with any `.git` suffix stripped)
    #[arg(hint = dir)]
    pub dir: Option<std::path::PathBuf>,
    /// Print nothing but errors and warnings
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Emit a structured JSON result instead of the human view
    #[arg(long)]
    pub json: bool,
}
