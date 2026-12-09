//! A file system that takes no flag on a rename answers `renameat2` with
//! `EINVAL`: renames there refuse a taken name and take a free one as on
//! a kernel without the call.

use alt_os::fs;

use super::{RENAMEAT2, Refused, held, refusing, source};

const EINVAL: i32 = 22;
const NO_FLAG: &[Refused] = &[Refused::Call(RENAMEAT2, EINVAL)];

fn a_file_system_that_takes_no_flag_has_renames_take_the_way_of_an_old_kernel() {
    let root = alt_os::temp::tempdir().unwrap();
    let root = root.path().to_owned();
    let inner = root.clone();
    let (refused, renamed) = refusing(NO_FLAG, move || {
        let root = inner;
        let mut refused = Vec::new();
        let mut renamed = Vec::new();
        for directory in [true, false] {
            let from = root.join(format!("from{directory}"));
            let taken = root.join(format!("taken{directory}"));
            source(&from, directory, 1);
            source(&taken, directory, 2);
            refused.push(fs::rename_exclusive(&from, &taken).map_err(|e| e.kind()));
            let free = root.join(format!("free{directory}"));
            renamed.push(fs::rename_exclusive(&from, &free).map_err(|e| e.kind()));
        }
        (refused, renamed)
    });
    assert_eq!(refused, [Err(std::io::ErrorKind::AlreadyExists); 2]);
    assert_eq!(renamed, [Ok(()), Ok(())]);
    for directory in [true, false] {
        let taken = root.join(format!("taken{directory}"));
        assert_eq!(held(&taken, directory), "2");
        assert_eq!(held(&root.join(format!("free{directory}")), directory), "1");
    }
}

tests![a_file_system_that_takes_no_flag_has_renames_take_the_way_of_an_old_kernel];
