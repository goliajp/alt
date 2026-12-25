//! Which commands run against the native store and which of them write.

use super::*;

/// Whether a command runs against the native `.alt` store (vs the git layer or
/// repo creation). `init` and `create` make fresh repositories.
pub fn is_native(cmd: &Command) -> bool {
    if let Command::SymbolicRef(args) = cmd {
        return args.writes();
    }
    matches!(
        cmd,
        Command::Task { .. }
            | Command::Candidate { .. }
            | Command::Evidence { .. }
            | Command::Request { .. }
            | Command::Add { .. }
            | Command::Commit(_)
            | Command::Status { .. }
            | Command::LsFiles(_)
            | Command::Branch { .. }
            | Command::Tag { .. }
            | Command::CherryPick { .. }
            | Command::Revert { .. }
            | Command::Rebase(_)
            | Command::Bisect { .. }
            | Command::Lfs { .. }
            | Command::Meta { .. }
            | Command::Switch { .. }
            | Command::Restore(_)
            | Command::Checkout(_)
            | Command::Reset(_)
            | Command::Rm(_)
            | Command::Mv(_)
            | Command::Stash(_)
            | Command::Diff { .. }
            | Command::Merge { .. }
            | Command::Flow { .. }
            | Command::Undo { .. }
            | Command::Operation { .. }
            | Command::Workspace { .. }
            | Command::Remote { .. }
            | Command::Fetch(_)
            | Command::LsRemote(_)
            | Command::Push(_)
            | Command::Identity { .. }
            | Command::OpLog { .. }
            | Command::Verify { .. }
            | Command::Fsck(_)
            | Command::Complete(_)
            | Command::Prompt(_)
    )
}

/// Whether `cmd` may stop on a conflict: status 1 from it is a conflict
/// left for the user, with part of the command done.
pub fn may_conflict(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Merge { .. }
            | Command::CherryPick { .. }
            | Command::Rebase(_)
            | Command::Revert { .. }
            | Command::Stash(_)
    )
}

pub fn mutates_command(cmd: &Command) -> bool {
    match cmd {
        Command::Task { op, .. } => {
            if let TaskOp::Remote { op } = op {
                if let TaskRemoteOp::Changes { op } = op {
                    return matches!(
                        op,
                        ChangeOp::Preview { .. }
                            | ChangeOp::Send { .. }
                            | ChangeOp::Reauthorize { .. }
                            | ChangeOp::RepairCreate { .. }
                    );
                }
                return !matches!(
                    op,
                    TaskRemoteOp::List { .. }
                        | TaskRemoteOp::Status { .. }
                        | TaskRemoteOp::Attest { .. }
                );
            }
            return matches!(
                op,
                TaskOp::Create { .. }
                    | TaskOp::Abandon { .. }
                    | TaskOp::Review { .. }
                    | TaskOp::Integrate { .. }
                    | TaskOp::IntegrationCollect { .. }
                    | TaskOp::Export { .. }
                    | TaskOp::DeliveryCollect { .. }
            );
        }
        Command::Candidate { op, .. } => return matches!(op, CandidateOp::Create { .. }),
        Command::Evidence { op, .. } => {
            return matches!(
                op,
                EvidenceOp::Import { .. } | EvidenceOp::Run { .. } | EvidenceOp::Collect { .. }
            );
        }
        _ => {}
    }
    if matches!(
        cmd,
        Command::Operation {
            op: OperationOp::Recover { .. } | OperationOp::Abandon { .. },
            ..
        }
    ) {
        return true;
    }
    if let Command::Config { args } = cmd {
        return args.value.is_some() || args.unset.is_some() || args.unset_all.is_some();
    }
    if !is_native(cmd) {
        return matches!(
            cmd,
            Command::Init(_)
                | Command::Create { .. }
                | Command::Clone(_)
                | Command::Import { .. }
                | Command::Intake { .. }
                | Command::Export { .. }
        );
    }
    native_mutates(cmd)
}

/// Whether a native command writes: all of them do but the pure reads.
fn native_mutates(cmd: &Command) -> bool {
    match cmd {
        Command::Stash(args) => return !args.reads(),
        Command::Branch(args) => return !args.lists(),
        _ => {}
    }
    !matches!(
        cmd,
        Command::Request { .. }
            | Command::Operation { .. }
            | Command::Status { .. }
            | Command::LsFiles(_)
            | Command::Diff { .. }
            | Command::OpLog { .. }
            | Command::Verify { .. }
            | Command::Fsck(crate::fsck::FsckArgs { yes: false, .. })
            | Command::Complete(_)
            | Command::Prompt(_)
            | Command::Commit(crate::commit_args::Commit { validate: true, .. })
            | Command::Tag(crate::sequence_args::Tag {
                name: None,
                delete: None,
                ..
            })
            | Command::Tag(crate::sequence_args::Tag { list: true, .. })
            | Command::LsRemote(_)
            | Command::Push(crate::branch_args::Push { dry_run: true, .. })
            | Command::Workspace {
                op: WorkspaceOp::List { .. },
                ..
            }
            | Command::Remote {
                op: None | Some(RemoteOp::List | RemoteOp::GetUrl { .. }),
                ..
            }
            | Command::Identity {
                op: IdentityOp::List,
                ..
            }
            | Command::Meta {
                op: MetaOp::Show { .. }
            }
            | Command::Lfs { op: LfsOp::Ls }
    )
}
