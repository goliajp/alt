//! Starting a program with `posix_spawn` and every descriptor closed in
//! it but those named: its three streams, those handed down, and those
//! this process was handed by its own parent.

use super::super::command::{Child, Command, Stream};
use crate::sys;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

#[derive(Debug)]
pub(in crate::process) struct Process {
    pid: sys::pid_t,
    /// how it ended, once it was waited for
    ended: Option<ExitStatus>,
}

/// An answer of the `posix_spawn` calls: the error number, or 0.
fn answered(code: sys::c_int) -> io::Result<()> {
    match code {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

pub(super) fn c_string(text: &OsStr) -> io::Result<CString> {
    CString::new(text.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// The variables the program starts with, as `NAME=value`.
fn variables(command: &Command) -> io::Result<Vec<CString>> {
    let mut vars: std::collections::BTreeMap<OsString, OsString> = match command.cleared {
        true => Default::default(),
        false => std::env::vars_os().collect(),
    };
    for (name, value) in &command.vars {
        match value {
            Some(value) => vars.insert(name.clone(), value.clone()),
            None => vars.remove(name),
        };
    }
    let pairs = vars.into_iter().map(|(name, value)| {
        let mut pair = name.into_vec();
        pair.push(b'=');
        pair.extend(value.into_vec());
        CString::new(pair).map_err(|_| io::ErrorKind::InvalidInput.into())
    });
    pairs.collect()
}

/// What `posix_spawn` is given, freed when it is dropped.
struct Spawning {
    actions: sys::posix_spawn_file_actions_t,
    attributes: sys::posix_spawnattr_t,
}

impl Spawning {
    fn made() -> io::Result<Self> {
        let mut spawning = Spawning {
            actions: std::ptr::null_mut(),
            attributes: std::ptr::null_mut(),
        };
        // SAFETY: each `_init` makes what it is pointed at, freed by the drop
        answered(unsafe { sys::posix_spawn_file_actions_init(&raw mut spawning.actions) })?;
        answered(unsafe { sys::posix_spawnattr_init(&raw mut spawning.attributes) })?;
        Ok(spawning)
    }
}

impl Drop for Spawning {
    fn drop(&mut self) {
        // SAFETY: both were made by their `_init` call, and are freed once
        unsafe {
            sys::posix_spawn_file_actions_destroy(&raw mut self.actions);
            sys::posix_spawnattr_destroy(&raw mut self.attributes);
        }
    }
}

pub(in crate::process) fn start(command: &Command, defaults: [Stream; 3]) -> io::Result<Child> {
    let path = super::lookup::program(command)?;
    let words = std::iter::once(command.program.as_os_str())
        .chain(command.args.iter().map(|a| a.as_os_str()));
    let argv = words.map(c_string).collect::<io::Result<Vec<_>>>()?;
    let envp = variables(command)?;
    let dir = command
        .dir
        .as_ref()
        .map(|d| c_string(d.as_os_str()))
        .transpose()?;
    let mut spawning = Spawning::made()?;
    let actions = &raw mut spawning.actions;
    let (ours, theirs) = stream_actions(actions, super::streams(command, defaults)?)?;
    kept_open(actions, &command.handed, command.handed_only)?;
    runs_in(actions, dir.as_deref())?;
    attributes(&raw mut spawning.attributes, command.group)?;
    let pointers = |strings: &[CString]| -> Vec<*mut sys::c_char> {
        let mut list: Vec<_> = strings.iter().map(|s| s.as_ptr().cast_mut()).collect();
        list.push(std::ptr::null_mut());
        list
    };
    let (argv, envp) = (pointers(&argv), pointers(&envp));
    let mut pid = 0;
    // SAFETY: the path, the lists and what they point at, and the actions
    // and attributes, all outlive the call; both lists end in null
    answered(unsafe {
        sys::posix_spawn(
            &raw mut pid,
            path.as_ptr(),
            &raw const spawning.actions,
            &raw const spawning.attributes,
            argv.as_ptr(),
            envp.as_ptr(),
        )
    })?;
    drop(theirs);
    let [stdin, stdout, stderr] = ours;
    Ok(Child {
        stdin: stdin.map(Into::into),
        stdout: stdout.map(Into::into),
        stderr: stderr.map(Into::into),
        process: Process { pid, ended: None },
    })
}

/// Adds to `actions` what keeps open in the program the descriptors
/// `handed` down to it and, but where `only` those, the ones this
/// process was handed.
fn kept_open(
    actions: *mut sys::posix_spawn_file_actions_t,
    handed: &[sys::c_int],
    only: bool,
) -> io::Result<()> {
    let inherited = super::inherited::inherited().filter(|fd| !only && !handed.contains(fd));
    for fd in handed.iter().copied().chain(inherited) {
        // SAFETY: `actions` was made by `posix_spawn_file_actions_init`
        answered(unsafe { sys::posix_spawn_file_actions_addinherit_np(actions, fd) })?;
    }
    Ok(())
}

/// Adds to `actions` what has the program run in `dir`, where given.
fn runs_in(actions: *mut sys::posix_spawn_file_actions_t, dir: Option<&CStr>) -> io::Result<()> {
    let Some(dir) = dir else { return Ok(()) };
    // SAFETY: `actions` was made by `posix_spawn_file_actions_init`; the
    // caller keeps `dir` until the spawn
    answered(unsafe { sys::posix_spawn_file_actions_addchdir_np(actions, dir.as_ptr()) })
}

/// The ends of the pipes that stay here, and those the program gets,
/// which are closed here once it started.
type Ends = ([Option<OwnedFd>; 3], Vec<OwnedFd>);

/// Adds to `actions` what gives the program `streams` as its three; the
/// ends of the pipes and files they take.
fn stream_actions(
    actions: *mut sys::posix_spawn_file_actions_t,
    streams: [Stream; 3],
) -> io::Result<Ends> {
    let mut ours: [Option<OwnedFd>; 3] = [None, None, None];
    let mut theirs: Vec<OwnedFd> = Vec::new();
    let null = c"/dev/null";
    for (fd, stream) in (0..).zip(streams) {
        // SAFETY: `actions` was made by `posix_spawn_file_actions_init`;
        // the paths outlive the spawn
        let code = unsafe {
            match stream {
                Stream::Inherit => sys::posix_spawn_file_actions_addinherit_np(actions, fd),
                Stream::Null => {
                    let flags = [sys::O_RDONLY, sys::O_WRONLY][usize::from(fd != 0)];
                    sys::posix_spawn_file_actions_addopen(actions, fd, null.as_ptr(), flags, 0)
                }
                Stream::Piped => {
                    let (read, write) = std::io::pipe()?;
                    let (here, there) = match fd {
                        0 => (OwnedFd::from(write), OwnedFd::from(read)),
                        _ => (OwnedFd::from(read), OwnedFd::from(write)),
                    };
                    let code =
                        sys::posix_spawn_file_actions_adddup2(actions, there.as_raw_fd(), fd);
                    ours[fd as usize] = Some(here);
                    theirs.push(there);
                    code
                }
                Stream::Stderr if fd == 2 => {
                    sys::posix_spawn_file_actions_addinherit_np(actions, fd)
                }
                Stream::Stderr => sys::posix_spawn_file_actions_adddup2(actions, 2, fd),
                Stream::File(file) => {
                    let there = OwnedFd::from(file);
                    let code = match there.as_raw_fd() == fd {
                        true => sys::posix_spawn_file_actions_addinherit_np(actions, fd),
                        false => {
                            sys::posix_spawn_file_actions_adddup2(actions, there.as_raw_fd(), fd)
                        }
                    };
                    theirs.push(there);
                    code
                }
            }
        };
        answered(code)?;
    }
    Ok((ours, theirs))
}

/// Every descriptor closed but those named, the signal that ends a
/// program writing to a closed pipe as it is by default (this process
/// discards it), no signal held off, and the process group asked for.
fn attributes(attributes: *mut sys::posix_spawnattr_t, group: Option<i32>) -> io::Result<()> {
    let mut flags =
        sys::POSIX_SPAWN_CLOEXEC_DEFAULT | sys::POSIX_SPAWN_SETSIGDEF | sys::POSIX_SPAWN_SETSIGMASK;
    let pipe: sys::sigset_t = 1 << (sys::SIGPIPE - 1);
    let none: sys::sigset_t = 0;
    // SAFETY: the attributes were made by `posix_spawnattr_init`; the
    // sets are read during the calls
    unsafe {
        answered(sys::posix_spawnattr_setsigdefault(
            attributes,
            &raw const pipe,
        ))?;
        answered(sys::posix_spawnattr_setsigmask(attributes, &raw const none))?;
        if let Some(group) = group {
            flags |= sys::POSIX_SPAWN_SETPGROUP;
            answered(sys::posix_spawnattr_setpgroup(attributes, group))?;
        }
        answered(sys::posix_spawnattr_setflags(attributes, flags))
    }
}

impl Process {
    pub(in crate::process) fn id(&self) -> u32 {
        self.pid as u32
    }

    fn waited(&mut self, options: sys::c_int) -> io::Result<Option<ExitStatus>> {
        if let Some(ended) = self.ended {
            return Ok(Some(ended));
        }
        let mut status = 0;
        loop {
            // SAFETY: waitpid writes one int where it is pointed to
            match unsafe { sys::waitpid(self.pid, &raw mut status, options) } {
                0 => return Ok(None),
                -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
                -1 => return Err(io::Error::last_os_error()),
                _ => {
                    self.ended = Some(ExitStatus::from_raw(status));
                    return Ok(self.ended);
                }
            }
        }
    }

    pub(in crate::process) fn wait(&mut self) -> io::Result<ExitStatus> {
        Ok(self.waited(0)?.expect("waitpid that waits tells an end"))
    }

    pub(in crate::process) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.waited(sys::WNOHANG)
    }

    pub(in crate::process) fn kill(&mut self) -> io::Result<()> {
        // waited for, its number may be another's now
        if self.ended.is_some() {
            return Ok(());
        }
        sys::kill(self.pid, sys::SIGKILL)
    }
}
