use alt_json_testkit::fixtures::{assert_stored, written_line};
use alt_json_testkit::rng::Rng;
use alt_json_testkit::support::Arbitrary;

use super::*;

fn any<T: Arbitrary>(rng: &mut Rng) -> T {
    T::arbitrary(rng)
}

fn signer(rng: &mut Rng) -> signed::Signer {
    let account = |rng: &mut Rng| signed::SignerAccount {
        id: any(rng),
        login_name: any(rng),
        disabled: any(rng),
    };
    let written = |rng: &mut Rng| signed::Written {
        name: any(rng),
        email: any(rng),
    };
    signed::Signer {
        name: any(rng),
        email: any(rng),
        at: any(rng),
        email_withheld: any(rng),
        account: (rng.below(2) == 1).then(|| account(rng)),
        written: (rng.below(2) == 1).then(|| written(rng)),
    }
}

#[test]
fn responses_are_written_as_recorded() {
    let mut rng = Rng::new(0xd700);
    let rng = &mut rng;
    let mut lines = String::new();
    for _ in 0..40 {
        lines += &written_line(&TreePage {
            commit: any(rng),
            path: any(rng),
            parent: any(rng),
            display_path: any(rng),
            entries: (0..rng.below(3))
                .map(|_| TreeEntry {
                    name: any(rng),
                    path: any(rng),
                    display_path: any(rng),
                    oid: any(rng),
                    kind: rng.pick(&["tree", "blob", "commit"]),
                    bytes: any(rng),
                })
                .collect(),
            entries_truncated: false,
            next: any(rng),
        });
        lines += &written_line(&BlobPreview {
            oid: any(rng),
            bytes: any(rng),
            text: any(rng),
            truncated: any(rng),
            download_url: any(rng),
        });
        lines += &written_line(&CommitSummary {
            oid: any(rng),
            parents: any(rng),
            author: signer(rng),
            committer: signer(rng),
            timestamp: any(rng),
            message: any(rng),
        });
    }
    assert_stored(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/json/browse-responses.txt"
        ),
        &lines,
    );
}

#[test]
fn the_pages_of_changes_of_an_entry_and_of_last_changes_are_written_as_recorded() {
    use crate::compared::{Compared, Hunk};
    let mut rng = Rng::new(0xd701);
    let rng = &mut rng;
    let entry = |rng: &mut Rng| TreeEntry {
        name: any(rng),
        path: any(rng),
        display_path: any(rng),
        oid: any(rng),
        kind: rng.pick(&["tree", "blob", "symlink", "gitlink"]),
        bytes: any(rng),
    };
    let hunk = |rng: &mut Rng| Hunk {
        old_start: any(rng),
        old_lines: any(rng),
        new_start: any(rng),
        new_lines: any(rng),
        section: any(rng),
        lines: any(rng),
        byte_marks: (0..rng.below(3))
            .map(|_| [any(rng), any(rng), any(rng)])
            .collect(),
    };
    let compared = |rng: &mut Rng| Compared {
        additions: any(rng),
        deletions: any(rng),
        before_unterminated: any(rng),
        after_unterminated: any(rng),
        hunks: (0..rng.below(3)).map(|_| hunk(rng)).collect(),
        hunks_next: any(rng),
    };
    let change = |rng: &mut Rng| changes::FileChange {
        path: any(rng),
        display_path: any(rng),
        previous_path: any(rng),
        previous_display_path: any(rng),
        kind: rng.pick(&["added", "deleted", "modified", "renamed"]),
        similarity: any(rng),
        before: any(rng),
        after: any(rng),
        before_mode: any(rng),
        after_mode: any(rng),
        before_bytes: any(rng),
        after_bytes: any(rng),
        uncompared: (rng.below(2) == 1)
            .then(|| *rng.pick(&["identical", "link", "binary", "size", "lines"])),
        compared: (rng.below(2) == 1).then(|| compared(rng)),
    };
    let mut lines = String::new();
    for _ in 0..40 {
        lines += &written_line(&changes::ChangesPage {
            commit: any(rng),
            parent: any(rng),
            files: any(rng),
            files_truncated: any(rng),
            similar_renames: any(rng),
            changes: (0..rng.below(3)).map(|_| change(rng)).collect(),
            next: any(rng),
        });
        lines += &written_line(&listing::EntryPage {
            commit: any(rng),
            reference: any(rng),
            path: any(rng),
            parent: any(rng),
            display_path: any(rng),
            kind: rng.pick(&["tree", "blob", "symlink", "gitlink"]),
            oid: any(rng),
            mode: any(rng),
            bytes: any(rng),
            entries: (rng.below(2) == 1).then(|| (0..rng.below(3)).map(|_| entry(rng)).collect()),
            entries_truncated: any(rng),
            next: any(rng),
            object_url: any(rng),
        });
        lines += &written_line(&last::LastPage {
            commit: any(rng),
            path: any(rng),
            display_path: any(rng),
            entries: (0..rng.below(3))
                .map(|_| last::Last {
                    name: any(rng),
                    path: any(rng),
                    commit: any(rng),
                })
                .collect(),
            entries_truncated: any(rng),
            commits: (0..rng.below(3))
                .map(|_| last::Told {
                    commit: any(rng),
                    summary: any(rng),
                    at: any(rng),
                })
                .collect(),
            pending: any(rng),
            more: any(rng),
            next: any(rng),
        });
    }
    assert_stored(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/json/browse-pages.txt"
        ),
        &lines,
    );
}
