//! Where a clone leaves HEAD when the remote's HEAD names no branch, as
//! git leaves it: on the branch that is where HEAD is, else on no branch.

use super::*;

/// The branch of the remote git takes its HEAD to be on where HEAD names
/// none, being at `head`: the one of the default name, `master`, or the
/// first by name, that is at `head` too.
pub(super) fn guessed_branch(
    repo: &NativeRepo,
    head: ObjectId,
    server_refs: &[alt_wire::RefRecord],
) -> Res<Option<String>> {
    let settings = repo.settings()?;
    let default = settings.get_str("init", None, "defaultbranch");
    let default = default.map_or("master".to_owned(), |name| name.to_string());
    let at_head = |r: &&alt_wire::RefRecord| r.oid == head && r.name.starts_with("refs/heads/");
    let mut there = server_refs
        .iter()
        .filter(at_head)
        .map(|r| &r.name["refs/heads/".len()..]);
    let named = [default.as_str(), "master"]
        .into_iter()
        .find(|name| there.clone().any(|b| b == *name));
    Ok(named.or_else(|| there.next()).map(str::to_owned))
}

/// git's advice where HEAD is left at the commit `name` names, on no
/// branch: by a clone, a checkout or a switch.
pub(super) fn detach_advice(name: impl std::fmt::Display) -> String {
    format!(
        "Note: switching to '{name}'.\n\n\
         You are in 'detached HEAD' state. You can look around, make experimental\n\
         changes and commit them, and you can discard any commits you make in this\n\
         state without impacting any branches by switching back to a branch.\n\n\
         If you want to create a new branch to retain commits you create, you may\n\
         do so (now or later) by using -c with the switch command. Example:\n\n  \
         git switch -c <new-branch-name>\n\n\
         Or undo this operation with:\n\n  \
         git switch -\n\n\
         Turn off this advice by setting config variable advice.detachedHead to false\n\n"
    )
}
