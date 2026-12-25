//! The arguments of `alt status`. The type has the name of its command and
//! each field the name it had in the command itself: both are part of what
//! a durable request records.

#[derive(alt_args::Args)]
pub struct Status {
    /// Paths to show the status of; `.` is the directory the command runs in
    #[arg(hint = path)]
    pub paths: Vec<String>,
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
    /// letters for the index and the files, then its name from the root;
    /// with `v2`, as git's second format has it, with the modes and object
    /// ids in HEAD, the index and the files
    #[arg(long, value_name = "VERSION", default_missing_value = "v1", value_parser = ["v1", "1", "v2", "2"], conflicts_with = "json", hint = none)]
    pub porcelain: Option<String>,
    /// One line for each path, as git's short format has it: two letters
    /// for the index and the files, then its name from where the command runs
    #[arg(short = 's', long, conflicts_with_all = ["json", "porcelain"])]
    pub short: bool,
    /// Read every tracked file and compare what it holds, instead of taking
    /// a file for unchanged while its size and times are those last recorded
    /// for it; what is recorded is made anew from what is read
    #[arg(long = "no-stat")]
    pub no_stat: bool,
    /// With -s or --porcelain, a first line for the branch and how far it
    /// is from its upstream, as git gives it
    #[arg(short = 'b', long = "branch", id = "status_branch")]
    pub branch: bool,
}

impl Status {
    pub fn untracked(&self) -> Option<&str> {
        self.untracked_files.as_deref()
    }

    /// How what is found is shown.
    pub fn view(&self) -> crate::native::status::View {
        use crate::native::status::View;
        match (self.json, self.porcelain.is_some(), self.short) {
            (true, ..) => View::Json,
            (_, true, _) if matches!(self.porcelain.as_deref(), Some("v2" | "2")) => {
                View::PorcelainV2
            }
            (_, true, _) => View::Porcelain,
            (_, _, true) => View::Short,
            _ => View::Long,
        }
    }
}
