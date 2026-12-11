//! `alt show`: one commit as a log of it.

use super::LogArgs;

#[derive(alt_args::Args)]
pub struct Show {
    /// Revision to show (default `HEAD`). Accepts any spec `rev-parse` resolves.
    #[arg(hint = "rev")]
    pub rev: Option<String>,
    /// Emit a structured JSON diff instead of unified text
    #[arg(long)]
    pub json: bool,
    /// The commit laid out as `alt log --pretty` lays one out
    #[arg(long, hint = none, conflicts_with = "json")]
    pub pretty: Option<String>,
    /// The commit as FORMAT with its placeholders filled in, as for `alt log`
    #[arg(long, value_name = "FORMAT", hint = none, conflicts_with = "json")]
    pub format: Option<String>,
    /// The paths of the files the commit changes, in place of the patch
    #[arg(long = "name-only", conflicts_with_all = ["name_status", "json"])]
    pub name_only: bool,
    /// A letter for how each file changed and its path, in place of the patch
    #[arg(long = "name-status", conflicts_with = "json")]
    pub name_status: bool,
    /// The commit without its patch
    #[arg(short = 's', long = "no-patch")]
    pub no_patch: bool,
}

impl LogArgs {
    /// `alt show`: the one commit, with its raw header and its patch
    /// where nothing else is asked for. The json shape is that of
    /// `alt log --json -n 1`.
    pub fn for_show(rev: String, show: &Show) -> Self {
        let names = show.name_only || show.name_status;
        Self {
            pretty: show.pretty.clone().unwrap_or_else(|| "raw".to_owned()),
            max_count: Some(1),
            json: show.json,
            patch: !(show.json || show.no_patch || names),
            combined: true,
            oneline: false,
            decorate: None,
            no_decorate: false,
            format: show.format.clone(),
            first_parent: false,
            name_only: show.name_only,
            name_status: show.name_status,
            words: vec![rev],
            paths: Vec::new(),
            dashed: true,
        }
    }
}
