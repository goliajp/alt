//! The alt CLI's reusable core: the native `.alt` commands, structured-output
//! helpers, and the local daemon protocol. Both the `alt` binary (client) and
//! the `altd` binary (daemon) build on this, so command logic and the wire
//! protocol live here, not in either binary.

/// A point a debug build can be made to die at; nothing in a release build.
macro_rules! crash_point {
    ($name:expr) => {
        #[cfg(debug_assertions)]
        $crate::crash::point($name);
    };
}

pub mod added_commits;
pub mod auth;
pub mod blame;
pub mod branch_args;
pub mod charset;
pub mod ci;
pub mod ci_cmd;
pub mod cli;
pub mod client;
mod combined;
pub mod commit_args;
pub mod commit_sign;
pub mod complete;
pub mod config_cmd;
#[cfg(debug_assertions)]
mod crash;
pub mod daemon;
pub mod daemon_log;
pub mod daemon_meta;
#[cfg(unix)]
pub mod daemon_wait;
pub mod diagnostics;
mod diffstat;
pub mod directory;
pub mod flow_args;
pub mod for_each_ref;
pub mod fsck;
pub mod group_commit;
pub mod hardening;
pub mod held;
pub mod index_tx;
pub mod json;
pub mod locked;
mod log2;
pub mod log_cmd;
pub mod log_count;
mod log_format;
mod log_json;
mod log_names;
mod log_range;
pub mod ls_files;
pub mod machine;
pub mod merge_base;
pub mod meta;
pub mod native;
pub mod past_damage;
mod patch;
pub mod patterns;
pub mod policy;
pub mod portable;
pub mod precommit;
pub mod precompose;
mod pretty;
pub mod prompt;
pub mod quote;
pub mod receive;
pub mod reflog;
pub mod request;
pub mod rev_list;
mod rev_or_path;
pub mod rev_parse;
pub mod runner;
pub mod sequence_args;
pub mod shell;
pub mod status_args;
pub mod symbolic_ref;
mod tree_changes;
pub mod workers;
pub mod worktree_args;

pub mod exec_step;
pub mod execution;
mod file_header;
pub mod funcname;
mod git_settings;
/// For a thread that runs one command after another, before each: what
/// the one before read of the configuration is not what this one goes by.
pub use git_settings::forget as begin_command;

pub mod durable;

/// The version `--version` prints: the package's, with the commit the
/// source was at and the day it was built where those were known.
pub const VERSION: &str = env!("ALT_VERSION");
