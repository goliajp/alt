//! Two links to a file, on a file system that takes names differing in
//! case for one: they are two names there as anywhere.

use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use crate::casefold::{pair, same_state};

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_second_link_to_a_file_is_no_other_spelling_of_its_name() {
    super::a_link_is_another_name(&pair());
    // and a spelling of the name is still the file itself
    let pair = pair();
    pair.both(&["mv", "a", "A"]);
    same_state(&pair);
}

/// A new spelling in a directory the mover may not write to: the system
/// refuses the rename, and alt says of it what git says, naming both
/// spellings, and leaves all as it was. Root may write there, and then
/// both rename.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_respelling_the_system_refuses_is_told_as_git_tells_it() {
    let pair = pair();
    let shut = |mode| {
        for root in [&pair.alt, &pair.git] {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(root.join("d"), mode).unwrap();
        }
    };
    shut(0o555);
    let (a, g) = pair.run(&["mv", "d/x", "d/X"]);
    shut(0o755);
    let told = |o: &Output| {
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let ((alt_code, alt_said), (git_code, git_said)) = (told(&a), told(&g));
    assert_eq!(alt_code, git_code, "alt: {alt_said}\ngit: {git_said}");
    assert!(
        alt_said.starts_with(&git_said),
        "alt: {alt_said}\ngit: {git_said}"
    );
    same_state(&pair);
}
