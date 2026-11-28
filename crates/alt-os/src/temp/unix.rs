use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// Makes the directory `path`, its owner's alone (mode 0700) or with the
/// permissions a plain `mkdir` gives it.
pub fn create_dir(path: &Path, owner_only: bool) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    if owner_only {
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Has the directory `path`, which is there, its owner's alone.
pub fn restrict_dir(path: &Path) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// Makes the file `path`, which must not be there, and opens it to be
/// read and written: its owner's alone (mode 0600), or with the
/// permissions `File::create` gives a file.
pub fn create_file(path: &Path, owner_only: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(if owner_only { 0o600 } else { 0o666 })
        .open(path)
}

/// Makes a file at `path` and takes its name away again.
pub fn create_unnamed(path: &Path) -> io::Result<File> {
    let file = create_file(path, true)?;
    let _ = std::fs::remove_file(path);
    Ok(file)
}
