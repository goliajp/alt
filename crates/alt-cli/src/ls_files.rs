//! The arguments of `alt ls-files`.

#[derive(alt_args::Args)]
pub struct LsFiles {
    /// Only the paths these name; the directory the command runs in
    /// where none is given
    #[arg(hint = "path-tracked")]
    pub paths: Vec<String>,
    /// The paths of the index (where nothing else is asked for)
    #[arg(short = 'c', long)]
    pub cached: bool,
    /// The paths of the index whose file is gone
    #[arg(short = 'd', long)]
    pub deleted: bool,
    /// The paths of the index whose file differs from what it holds,
    /// those whose file is gone too
    #[arg(short = 'm', long)]
    pub modified: bool,
    /// The files the index does not have
    #[arg(short = 'o', long)]
    pub others: bool,
    /// Each path of the index with its mode, its object and its stage
    #[arg(short = 's', long)]
    pub stage: bool,
    /// The paths in conflict, each stage as --stage shows it
    #[arg(short = 'u', long)]
    pub unmerged: bool,
    /// With --others, leave out the files the ignore files of git hide
    #[arg(long)]
    pub exclude_standard: bool,
    /// End each path with NUL instead of a newline, and quote none
    #[arg(short = 'z')]
    pub nul: bool,
}
