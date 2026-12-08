//! The tables of the columns.

/// A table of columns, one to a line: its name, the history it is run
/// on and the branch the store is at, the command, and what else holds
/// of it. `free`: the command may go through, and what it leaves is
/// held to what holds of every store. `alone`: nothing comes by it, and
/// it is run for one kind alone. `also`: what it may end with beside 1.
/// `store`: it is given of the store, and in no parallel workspace.
/// `elsewhere`: what it writes is another tree than the one the tracked
/// path is in, made beside the store: it is run where the store is in
/// the place where the two names are one. `own-words`: where the tracked path has its file the
/// command says no in words of its own, as git does, before any name
/// is asked about.
/// `after`: what is done before the row is put. `then`: what a hand
/// does once it is. `by`: how the command is given. `kinds`, `grounds`:
/// the cells it has.
pub(in super::super) const CHECKOUTS: &str = "
switch | plain main | switch both
switch -c | plain main | switch -c new both
checkout <branch> | plain main | checkout both
checkout -b | plain main | checkout -b new both
merge, fast-forward | plain main | merge both
merge --ff-only | plain main | merge --ff-only both
switch -C | plain main | switch -C new both
checkout -B | plain main | checkout -B new both
merge --no-ff | plain main | merge --no-ff both | also=2
merge, a commit | apart main | merge both | also=2
merge that stops | stopping main | merge both | also=2
cherry-pick | plain main | cherry-pick both | also=128
cherry-pick that stops | stopping main | cherry-pick both | also=128
revert | reverted had | revert --no-edit HEAD | also=128
revert that stops | reverted_stopping had | revert --no-edit HEAD~1 | also=128
revert of two | reverted_twice had | revert --no-edit HEAD HEAD~1 | free also=128
revert --continue, a commit refused | reverted_twice had | revert --continue | after=revert_refused also=128
revert --skip, a commit refused | reverted_twice had | revert --skip | after=revert_refused free also=128
";

pub(in super::super) const REBASES: &str = "
rebase, where it begins | plain work | rebase both
rebase, a step | line line | rebase main | free
rebase --continue, a step refused | line line | rebase --continue | after=step_refused
rebase --skip, a step refused | line line | rebase --skip | after=step_refused free
rebase --abort, a step refused | line line | rebase --abort | after=step_refused free
rebase --quit, a step refused | line line | rebase --quit | after=step_refused free
rebase, a step that stops | line_stopping line | rebase main | free
rebase --continue, a step that stops refused | line_stopping line | rebase --continue | after=step_refused stops
rebase --skip, to a step that brings | later line | rebase --skip | after=step_refused free
rebase --continue, to a step that brings | later line | rebase --continue | after=step_settled free
rebase --abort, stopped | later line | rebase --abort | after=step_refused alone
rebase -i, onto a commit | plain work | rebase -i main | by=picking free
rebase --continue, onto a commit refused | plain work | rebase --continue | after=onto_refused
rebase --rebase-merges | remerged_whole joined | rebase --rebase-merges main | free
rebase --rebase-merges, a merge that stops | remerged_stopping joined | rebase --rebase-merges main | free
rebase --continue, a merge refused | remerged_whole joined | rebase --continue | after=merge_again_refused
";

pub(in super::super) const TOPICS: &str = "
bisect start | bisected old | bisect start main main~5
bisect good | bisected old | bisect good | after=bisecting
bisect skip | bisected old | bisect skip | after=bisecting
bisect bad | bisected old | bisect bad | after=bisecting
bisect reset | bisected old | bisect reset | after=bisecting alone
bisect run | bisected old | bisect run true | after=bisecting free
flow init | plain main | flow init | alone
flow feature start | developed main | flow feature start new
flow release start | developed main | flow release start new
flow hotfix start | developed main | flow hotfix start new | free
flow feature finish | feature main | flow feature finish both | after=flow also=2
flow feature finish, onto develop | leaving feature/plain | flow feature finish plain | after=flow also=2
flow release finish | release main | flow release finish 1.0 | after=flow also=2
flow hotfix finish | hotfix main | flow hotfix finish 1.0 | after=flow also=2
";

pub(in super::super) const EDITS: &str = "
restore --source | plain main | restore --source both -- @
restore --source --staged --worktree | plain main | restore --source both --staged --worktree -- @
restore --staged --source | plain main | restore --staged --source both -- @
checkout <commit> -- <path> | plain main | checkout both -- @
reset --hard <commit> | plain main | reset --hard both
reset <commit> | plain main | reset both
reset <commit> -- <path> | plain main | reset both -- @
restore, the tracked path | plain main | restore -- @a | alone
checkout --, the tracked path | plain main | checkout -- @a | alone
reset --hard | plain main | reset --hard | alone
stash pop | plain bare | stash pop | after=stashed kinds=hand also=128
stash apply | plain bare | stash apply | after=stashed kinds=hand also=128
stash pop --index | plain bare | stash pop --index | after=stashed kinds=hand also=128
stash | plain main | stash | alone
stash push -- <path> | plain main | stash push -- c | then=changed alone
stash -u | plain main | stash -u | alone puts-away
mv | plain main | mv c @ | kinds=files also=128 own-words
mv, a link | plain main | mv l @ | kinds=link also=128 own-words
mv, a directory | plain main | mv e @A | kinds=file also=128 own-words
rm | plain main | rm c | alone
rm -r | plain main | rm -r e | alone
rm --cached | plain main | rm --cached c | alone
add <path> | plain main | add @ | then=made free also=128
add -A | plain main | add -A | then=made free
";

pub(in super::super) const RESUMED: &str = "
merge --abort | parted main | merge --abort | after=merge_stopped alone
merge --quit | parted main | merge --quit | after=merge_stopped alone
merge --continue | parted main | merge --continue | after=merge_settled alone
checkout --ours | parted main | checkout --ours -- c | after=merge_stopped alone
checkout --theirs | parted main | checkout --theirs -- c | after=merge_stopped alone
restore --ours | parted main | restore --ours -- c | after=merge_stopped alone
restore --theirs | parted main | restore --theirs -- c | after=merge_stopped alone
cherry-pick --abort | parted main | cherry-pick --abort | after=pick_stopped alone
cherry-pick --skip | parted main | cherry-pick --skip | after=pick_stopped alone
cherry-pick --quit | parted main | cherry-pick --quit | after=pick_stopped alone
cherry-pick --continue | parted main | cherry-pick --continue | after=pick_settled alone
revert --abort | parted main | revert --abort | after=revert_stopped alone
revert --skip | parted main | revert --skip | after=revert_stopped alone
revert --quit | parted main | revert --quit | after=revert_stopped alone
revert --continue | parted main | revert --continue | after=revert_settled alone
undo, a commit | plain main | undo | after=committed alone
undo, a switch | plain main | undo | after=switched alone
operation recover | plain main | operation recover | after=cut_short by=of_what_waits alone
operation abandon | plain main | operation abandon | after=cut_short by=of_what_waits alone
lfs import | kept_apart main | lfs import @held | after=content_kept alone grounds=files
lfs fetch | kept_apart main | lfs fetch | after=content_served alone grounds=files
";

pub(in super::super) const OTHERS: &str = "
workspace add | plain main | workspace add ws @held both | elsewhere
import, where a store is | plain main | import | by=imported_again alone store
clone, where a store is | plain main | clone | by=cloned_again alone also=128 store
switch, by the daemon | plain main | switch both | by=served store
merge, by the daemon | plain main | merge both | by=served store
restore --source, by the daemon | plain main | restore --source both -- @ | by=served store
reset <commit>, by the daemon | plain main | reset both | by=served store
merge that stops, by the daemon | stopping main | merge both | by=served grounds=file also=2 store
";
