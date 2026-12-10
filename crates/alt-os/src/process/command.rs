//! Programs started from this process. Every program alt starts is
//! started here, so that none gets a descriptor it was not handed: on
//! macOS a socket, an accepted connection or a pipe is open without
//! being closed on `exec` for a moment after it is made, and a program
//! another thread starts in that moment would hold it, keeping a closed
//! socket listening and a closed connection open for its peer. There a
//! program is started with every descriptor closed but those named and
//! those this process was handed by its parent, as Linux hands them.
//! Linux and Windows make descriptors closed on `exec` at once, and the
//! standard library starts the program.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus, Output};

/// What one of the three standard streams of a program is.
#[derive(Debug)]
pub struct Stdio(pub(super) Stream);

#[derive(Debug)]
pub(super) enum Stream {
    Inherit,
    Null,
    Piped,
    File(File),
    /// the standard error of this process
    Stderr,
}

impl Stdio {
    /// the stream of this process
    pub fn inherit() -> Self {
        Self(Stream::Inherit)
    }

    /// nothing: no input, and output that goes nowhere
    pub fn null() -> Self {
        Self(Stream::Null)
    }

    /// a pipe whose other end is in the [`Child`]
    pub fn piped() -> Self {
        Self(Stream::Piped)
    }
}

impl From<File> for Stdio {
    fn from(file: File) -> Self {
        Self(Stream::File(file))
    }
}

#[cfg(unix)]
impl From<std::os::fd::OwnedFd> for Stdio {
    fn from(fd: std::os::fd::OwnedFd) -> Self {
        Self(Stream::File(File::from(fd)))
    }
}

/// the standard error of this process
impl From<io::Stderr> for Stdio {
    fn from(_: io::Stderr) -> Self {
        Self(Stream::Stderr)
    }
}

/// A program to start, with its arguments and what it runs in.
#[derive(Debug)]
pub struct Command {
    pub(super) program: OsString,
    pub(super) args: Vec<OsString>,
    /// whether the program starts with no variables of this process
    pub(super) cleared: bool,
    /// variables set, or taken away where `None`
    pub(super) vars: BTreeMap<OsString, Option<OsString>>,
    pub(super) dir: Option<PathBuf>,
    pub(super) streams: [Option<Stdio>; 3],
    #[cfg(unix)]
    pub(super) group: Option<i32>,
    /// descriptors of this process the program is to have
    #[cfg(unix)]
    pub(super) handed: Vec<std::os::fd::RawFd>,
    /// whether the program gets none of those this process was handed
    #[cfg(unix)]
    pub(super) handed_only: bool,
}

impl Command {
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        Self {
            program: program.as_ref().to_owned(),
            args: Vec::new(),
            cleared: false,
            vars: BTreeMap::new(),
            dir: None,
            streams: [None, None, None],
            #[cfg(unix)]
            group: None,
            #[cfg(unix)]
            handed: Vec::new(),
            #[cfg(unix)]
            handed_only: false,
        }
    }

    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: AsRef<OsStr>>(&mut self, args: I) -> &mut Self {
        self.args
            .extend(args.into_iter().map(|a| a.as_ref().to_owned()));
        self
    }

    pub fn env(&mut self, name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        let value = Some(value.as_ref().to_owned());
        self.vars.insert(name.as_ref().to_owned(), value);
        self
    }

    pub fn envs<I, K, V>(&mut self, vars: I) -> &mut Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        for (name, value) in vars {
            self.env(name, value);
        }
        self
    }

    pub fn env_remove(&mut self, name: impl AsRef<OsStr>) -> &mut Self {
        self.vars.insert(name.as_ref().to_owned(), None);
        self
    }

    pub fn env_clear(&mut self) -> &mut Self {
        self.cleared = true;
        self.vars.clear();
        self
    }

    pub fn current_dir(&mut self, dir: impl AsRef<Path>) -> &mut Self {
        self.dir = Some(dir.as_ref().to_owned());
        self
    }

    pub fn stdin(&mut self, stream: impl Into<Stdio>) -> &mut Self {
        self.streams[0] = Some(stream.into());
        self
    }

    pub fn stdout(&mut self, stream: impl Into<Stdio>) -> &mut Self {
        self.streams[1] = Some(stream.into());
        self
    }

    pub fn stderr(&mut self, stream: impl Into<Stdio>) -> &mut Self {
        self.streams[2] = Some(stream.into());
        self
    }

    /// Puts the program in the process group `group`, or in a new one
    /// of its own where `group` is 0.
    #[cfg(unix)]
    pub fn process_group(&mut self, group: i32) -> &mut Self {
        self.group = Some(group);
        self
    }

    /// Has the program keep `fd` open, at the same number. The
    /// descriptor stays closed on `exec` in this process, so that no
    /// other program started from here holds it.
    #[cfg(unix)]
    pub fn hand_down(&mut self, fd: std::os::fd::RawFd) -> &mut Self {
        self.handed.push(fd);
        self
    }

    /// Has the program keep no descriptor but its three streams and those
    /// handed down to it: none of those this process was handed by its
    /// own parent, which a program that outlives this one would keep open
    /// for its caller for as long as it runs.
    #[cfg(unix)]
    pub fn hand_down_only(&mut self) -> &mut Self {
        self.handed_only = true;
        self
    }

    pub fn get_program(&self) -> &OsStr {
        &self.program
    }

    pub fn get_args(&self) -> impl Iterator<Item = &OsStr> {
        self.args.iter().map(OsString::as_os_str)
    }

    /// The variables set or taken away, as the standard library's
    /// `Command::get_envs` tells them.
    pub fn get_envs(&self) -> impl Iterator<Item = (&OsStr, Option<&OsStr>)> {
        self.vars
            .iter()
            .map(|(name, value)| (name.as_os_str(), value.as_deref()))
    }

    pub fn get_current_dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Starts the program; a stream not set is that of this process.
    pub fn spawn(&mut self) -> io::Result<Child> {
        super::start::start(self, [Stream::Inherit, Stream::Inherit, Stream::Inherit])
    }

    /// Runs the program to its end with no input, and what it wrote.
    pub fn output(&mut self) -> io::Result<Output> {
        let child = super::start::start(self, [Stream::Null, Stream::Piped, Stream::Piped])?;
        child.wait_with_output()
    }

    /// Runs the program to its end.
    pub fn status(&mut self) -> io::Result<ExitStatus> {
        self.spawn()?.wait()
    }
}

/// A program started, and the ends of its streams that are piped.
#[derive(Debug)]
pub struct Child {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
    pub(super) process: super::start::Process,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.process.id()
    }

    /// Waits for the program to end, closing its input first.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        self.process.wait()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.process.try_wait()
    }

    /// Ends the program at once; nothing where it has ended.
    pub fn kill(&mut self) -> io::Result<()> {
        self.process.kill()
    }

    /// Waits for the program to end, reading all it writes meanwhile.
    pub fn wait_with_output(mut self) -> io::Result<Output> {
        use std::io::Read;
        drop(self.stdin.take());
        let (stdout, stderr) = (self.stdout.take(), self.stderr.take());
        let read_stderr = std::thread::spawn(move || {
            let mut read = Vec::new();
            stderr
                .map(|mut s| s.read_to_end(&mut read))
                .transpose()
                .map(|_| read)
        });
        let mut out = Vec::new();
        let read_stdout = stdout.map(|mut s| s.read_to_end(&mut out)).transpose();
        let err = read_stderr
            .join()
            .expect("the thread that reads standard error");
        read_stdout?;
        let status = self.process.wait()?;
        Ok(Output {
            status,
            stdout: out,
            stderr: err?,
        })
    }
}
