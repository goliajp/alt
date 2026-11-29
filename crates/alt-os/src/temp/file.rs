use super::{DEFAULT_PREFIX, create_unique, os};
use crate::fs::{rename_exclusive, replace};
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Deref,
    path::{Path, PathBuf},
};

/// Creates a file inside [`std::env::temp_dir`] that has no name: its
/// directory entry is removed before this returns, and the storage is freed
/// when the file is closed.
pub fn tempfile() -> io::Result<File> {
    tempfile_in(std::env::temp_dir())
}

/// Creates a file without a name inside `directory`.
pub fn tempfile_in(directory: impl AsRef<Path>) -> io::Result<File> {
    create_unique(directory.as_ref(), OsStr::new(DEFAULT_PREFIX), |path| {
        os::create_unnamed(&path)
    })
}

/// The path of a temporary file; the file is removed when the value is
/// dropped.
#[derive(Debug)]
pub struct TempPath {
    path: PathBuf,
    keep: bool,
}

impl TempPath {
    fn settle(mut self) -> PathBuf {
        self.keep = true;
        std::mem::take(&mut self.path)
    }

    /// Renames the file to `new_path`, replacing a file already there.
    pub fn persist(self, new_path: impl AsRef<Path>) -> Result<(), PathPersistError> {
        match replace(&self.path, new_path.as_ref()) {
            Ok(()) => {
                self.settle();
                Ok(())
            }
            Err(error) => Err(PathPersistError { error, path: self }),
        }
    }

    /// Renames the file to `new_path`; if something is already there the
    /// error kind is `AlreadyExists` and nothing changes.
    pub fn persist_noclobber(self, new_path: impl AsRef<Path>) -> Result<(), PathPersistError> {
        match rename_exclusive(&self.path, new_path.as_ref()) {
            Ok(()) => {
                self.settle();
                Ok(())
            }
            Err(error) => Err(PathPersistError { error, path: self }),
        }
    }

    /// Gives up ownership: the file stays on disk and its path is returned.
    pub fn keep(self) -> Result<PathBuf, PathPersistError> {
        Ok(self.settle())
    }

    /// Removes the file now, reporting the error that a drop would ignore.
    pub fn close(self) -> io::Result<()> {
        std::fs::remove_file(self.settle())
    }
}

impl Deref for TempPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// An open file with a name; the file is removed when the value is dropped
/// unless it was persisted or kept.
///
/// Created readable and writable by the owner only (mode 0600; on Windows
/// with a list of who may use it that names the owner and is not handed
/// down from the directory), unless it is made by
/// [`NamedTempFile::new_plain_in`]. It keeps that under the name it is
/// persisted to.
#[derive(Debug)]
pub struct NamedTempFile {
    path: TempPath,
    file: File,
}

impl NamedTempFile {
    /// Creates the file inside [`std::env::temp_dir`].
    pub fn new() -> io::Result<Self> {
        Self::new_in(std::env::temp_dir())
    }

    /// Creates the file inside `directory`.
    pub fn new_in(directory: impl AsRef<Path>) -> io::Result<Self> {
        Self::created_in(directory.as_ref(), true)
    }

    /// Creates the file inside `directory` with the permissions
    /// [`File::create`] gives a file: 0666 less the umask, and on Windows
    /// what the directory hands down. For a file that is to stay where
    /// others read it, as a file made at once would be.
    pub fn new_plain_in(directory: impl AsRef<Path>) -> io::Result<Self> {
        Self::created_in(directory.as_ref(), false)
    }

    fn created_in(directory: &Path, owner_only: bool) -> io::Result<Self> {
        create_unique(directory, OsStr::new(DEFAULT_PREFIX), |path| {
            let file = os::create_file(&path, owner_only)?;
            Ok(Self {
                path: TempPath { path, keep: false },
                file,
            })
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn as_file(&self) -> &File {
        &self.file
    }

    pub fn as_file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    /// Opens the file a second time, with its own position. Fails with
    /// `NotFound` if the name no longer refers to this file, and on
    /// Windows where the file system cannot tell: one that numbers no
    /// files (FAT, exFAT).
    pub fn reopen(&self) -> io::Result<File> {
        let reopened = OpenOptions::new().read(true).write(true).open(&self.path)?;
        if crate::fs::identity(&self.file)? != crate::fs::identity(&reopened)? {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "original tempfile has been replaced",
            ));
        }
        Ok(reopened)
    }

    /// Renames the file to `new_path`, replacing a file already there, and
    /// returns the open file. On failure the error carries the temporary
    /// file back.
    pub fn persist(self, new_path: impl AsRef<Path>) -> Result<File, PersistError> {
        let Self { path, file } = self;
        match path.persist(new_path) {
            Ok(()) => Ok(file),
            Err(PathPersistError { error, path }) => Err(PersistError {
                error,
                file: Self { path, file },
            }),
        }
    }

    /// Renames the file to `new_path`; if something is already there the
    /// error kind is `AlreadyExists` and nothing changes.
    pub fn persist_noclobber(self, new_path: impl AsRef<Path>) -> Result<File, PersistError> {
        let Self { path, file } = self;
        match path.persist_noclobber(new_path) {
            Ok(()) => Ok(file),
            Err(PathPersistError { error, path }) => Err(PersistError {
                error,
                file: Self { path, file },
            }),
        }
    }

    /// Gives up ownership: the file stays on disk under its temporary name.
    pub fn keep(self) -> Result<(File, PathBuf), PersistError> {
        Ok((self.file, self.path.settle()))
    }

    /// Removes the name and returns the open file.
    pub fn into_file(self) -> File {
        self.file
    }

    /// Closes the file and returns its path, which still removes the file
    /// when dropped.
    pub fn into_temp_path(self) -> TempPath {
        self.path
    }

    pub fn into_parts(self) -> (File, TempPath) {
        (self.file, self.path)
    }

    /// Closes and removes the file now, reporting the error that a drop
    /// would ignore.
    pub fn close(self) -> io::Result<()> {
        self.path.close()
    }
}

impl Read for NamedTempFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.file.read(buffer)
    }
}

impl Write for NamedTempFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.file.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for NamedTempFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

/// A failed [`NamedTempFile::persist`]: the cause and the file, still
/// temporary.
#[derive(Debug)]
pub struct PersistError {
    pub error: io::Error,
    pub file: NamedTempFile,
}

/// A failed [`TempPath::persist`]: the cause and the path, still temporary.
#[derive(Debug)]
pub struct PathPersistError {
    pub error: io::Error,
    pub path: TempPath,
}

impl std::fmt::Display for PersistError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "failed to persist temporary file: {}",
            self.error
        )
    }
}

impl std::fmt::Display for PathPersistError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "failed to persist temporary file path: {}",
            self.error
        )
    }
}

impl std::error::Error for PersistError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

impl std::error::Error for PathPersistError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

impl From<PersistError> for io::Error {
    fn from(error: PersistError) -> Self {
        error.error
    }
}

impl From<PathPersistError> for io::Error {
    fn from(error: PathPersistError) -> Self {
        error.error
    }
}
