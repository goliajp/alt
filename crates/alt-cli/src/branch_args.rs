//! The arguments of `alt init`, `alt branch` and `alt switch`.

#[derive(alt_args::Args)]
pub struct Branch {
    /// Branch name to create (omit to list branches)
    #[arg(hint = none)]
    pub name: Option<String>,
    /// Where the new branch starts: a branch, a tag or a commit (HEAD
    /// where none is given)
    #[arg(hint = "rev")]
    pub start: Option<String>,
    /// Delete the named branch
    #[arg(short = 'd', hint = "branch-delete")]
    pub delete: Option<String>,
    /// With -d, the branch is a remote-tracking one (`<remote>/<branch>`)
    #[arg(short = 'r', long = "remotes", requires = "delete")]
    pub remotes: bool,
    /// Put the branch at the start named, or at HEAD, though there is
    /// one of the name already
    #[arg(short = 'f', long = "force", conflicts_with_all = ["delete", "rename", "rename_over"])]
    pub force_move: bool,
    /// Rename a branch: `-m [<old>] <new>`, the current one where one
    /// name is given
    #[arg(short = 'm', long = "move", conflicts_with_all = ["delete", "rename_over"])]
    pub rename: bool,
    /// Rename as -m does, though there is a branch of the new name
    #[arg(short = 'M', conflicts_with = "delete")]
    pub rename_over: bool,
    /// Emit the branch list as a stable JSON object
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Switch {
    /// Branch to switch to; `-` for the one left last
    #[arg(hint = "branch")]
    pub name: String,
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
    /// Emit a structured JSON result instead of the human line
    #[arg(long)]
    pub json: bool,
}

#[derive(alt_args::Args)]
pub struct Init {
    /// Directory to create the repo in (default: current directory)
    #[arg(hint = dir)]
    pub dir: Option<std::path::PathBuf>,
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
    /// Emit a structured JSON result instead of the human view
    #[arg(long)]
    pub json: bool,
}
