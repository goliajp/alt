//! The command surface, shared by the `alt` binary (direct) and the `altd`
//! daemon. The argument types and the per-command dispatch live here so both reuse
//! the exact same command logic — the daemon is a perf cache, not a fork of
//! behaviour. Native commands run against a [`NativeRepo`] bound to a [`Store`];
//! git-layer commands (`cat-file`/`rev-parse`/`log`/`import`/`export`) open
//! their own [`Repository`].

use alt_args::Parser;

mod branch;
mod checkout;
mod classify;
mod command;
mod git;
mod message;
mod native;
mod platform;
mod prepare;
mod sequence;
mod stash;
mod switch;
mod task;
mod task_remote;
mod vcs;
mod worktree;

pub use classify::{is_native, may_conflict, mutates_command};
pub use command::Command;
pub use git::{CatFileArgs, run_git, run_on_store};
pub use native::run_native;
pub use platform::{AuthOp, OperationOp, PortableOp, PortableOptions, RequestOp, RunnerOp};
pub use task::{CandidateOp, EvidenceOp, TaskOp};
pub use task_remote::{ChangeOp, TaskRemoteOp};
pub use vcs::{
    BisectOp, CiOp, FlowOp, FlowTopicOp, IdentityOp, LfsOp, MetaOp, RemoteOp, WorkspaceOp,
};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(name = "alt", version = crate::VERSION, disable_help_subcommand = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
    /// Run as if started in DIR; given more than once, each is taken from the one before it
    #[arg(short = 'C', value_name = "DIR", hint = dir)]
    pub directory: Vec<std::path::PathBuf>,
    /// Operate in the named parallel workspace instead of the default one
    #[arg(long, global = true, hint = "workspace")]
    pub workspace: Option<String>,
    /// Stable request identity for a write in an existing native repository
    #[arg(long, global = true, value_name = "HEX", hint = none)]
    pub request_id: Option<String>,
}
