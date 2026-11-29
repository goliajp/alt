//! What a checkout that changes an attribute file leaves alone: a file
//! that is not, byte for byte, what a checkout wrote; and the bytes of
//! a file it does not write, of which it keeps no copy either.

use std::path::Path;

use crate::scan_daemon::{run, write};
use crate::written_again::{assert_clean, both_ways};

/// A file may hold more than its blob gives back: here a filter takes
/// the lines of results out of what is stored. Such a file is not one a
/// checkout wrote, and no checkout writes it again.
#[test]
fn a_file_that_is_not_as_a_checkout_writes_its_blob_is_left_as_it_is() {
    both_ways(|root, daemon| {
        run(
            root,
            &["config", "filter.strip.clean", "sed /^out:/d"],
            false,
        );
        run(root, &["config", "filter.strip.smudge", "cat"], false);
        write(root, ".gitattributes", "*.nb filter=strip\n");
        write(root, "note.nb", "code\n");
        run(root, &["add", "-A"], daemon);
        run(root, &["commit", "-m", "filtered"], daemon);
        run(root, &["switch", "-c", "auto"], daemon);
        write(root, ".gitattributes", "*.nb filter=strip\n* text=auto\n");
        run(root, &["add", "-A"], daemon);
        run(root, &["commit", "-m", "auto"], daemon);
        run(root, &["switch", "main"], daemon);
        write(root, "note.nb", "code\nout: 42\n");
        assert_clean(root, daemon, "with results the filter takes out");
        for to in ["auto", "main"] {
            run(root, &["switch", to], daemon);
            let held = std::fs::read_to_string(root.join("note.nb")).unwrap();
            assert_eq!(held, "code\nout: 42\n", "on {to}");
            assert_clean(root, daemon, to);
        }
        run(root, &["reset", "--hard", "auto"], daemon);
        let held = std::fs::read_to_string(root.join("note.nb")).unwrap();
        assert_eq!(held, "code\nout: 42\n", "reset to auto");
    });
}

fn copies(root: &Path) -> usize {
    let kept = std::fs::read_dir(root.join(".alt/recovery/objects"));
    kept.map_or(0, |kept| kept.count())
}

/// `* text=auto` changes how every file is stored, and the bytes of no
/// file that ends its lines with LF: a switch across it keeps a copy of
/// no such file, however many there are.
#[test]
fn a_file_that_is_not_written_again_is_not_copied() {
    let kept_by_a_switch = |files: usize| {
        let dir = alt_os::temp::tempdir().unwrap();
        let root = dir.path();
        run(root, &["init"], false);
        for n in 0..files {
            write(root, &format!("f{n}.txt"), &format!("file {n}\n"));
        }
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", "files"], false);
        run(root, &["switch", "-c", "auto"], false);
        write(root, ".gitattributes", "* text=auto\n");
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", "auto"], false);
        let before = copies(root);
        run(root, &["switch", "main"], false);
        run(root, &["switch", "auto"], false);
        copies(root) - before
    };
    assert_eq!(kept_by_a_switch(12), kept_by_a_switch(1));
}
