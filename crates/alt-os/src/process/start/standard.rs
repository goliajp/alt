//! Starting a program with the standard library, where every descriptor
//! is made closed on `exec` at once.
#![allow(
    clippy::disallowed_types,
    reason = "this is where every program is started"
)]

use super::super::command::{Child, Command, Stream};
use std::io;
use std::process::{ExitStatus, Stdio};

#[derive(Debug)]
pub(in crate::process) struct Process(std::process::Child);

pub(in crate::process) fn start(command: &Command, defaults: [Stream; 3]) -> io::Result<Child> {
    #[expect(
        clippy::disallowed_types,
        reason = "this is where every program is started"
    )]
    let mut started = std::process::Command::new(&command.program);
    started.args(&command.args);
    if command.cleared {
        started.env_clear();
    }
    for (name, value) in &command.vars {
        match value {
            Some(value) => started.env(name, value),
            None => started.env_remove(name),
        };
    }
    if let Some(dir) = &command.dir {
        started.current_dir(dir);
    }
    let [stdin, stdout, stderr] = super::streams(command, defaults)?.map(|stream| match stream {
        Stream::Inherit => Stdio::inherit(),
        Stream::Null => Stdio::null(),
        Stream::Piped => Stdio::piped(),
        Stream::File(file) => Stdio::from(file),
        Stream::Stderr => Stdio::from(io::stderr()),
    });
    started.stdin(stdin).stdout(stdout).stderr(stderr);
    #[cfg(unix)]
    unix(&mut started, command);
    let mut child = started.spawn()?;
    Ok(Child {
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        process: Process(child),
    })
}

#[cfg(unix)]
fn unix(started: &mut std::process::Command, command: &Command) {
    use std::os::unix::process::CommandExt;
    if let Some(group) = command.group {
        started.process_group(group);
    }
    let handed = command.handed.clone();
    // those this process was handed: every other one is closed on `exec`
    let others: Vec<_> = match command.handed_only {
        true => super::open::open_ones(),
        false => Vec::new(),
    };
    if handed.is_empty() && others.is_empty() {
        return;
    }
    let closed = |fd: crate::sys::c_int, flag: crate::sys::c_int| {
        // SAFETY: fcntl takes no pointers and may be called between fork
        // and exec
        match unsafe { crate::sys::fcntl(fd, crate::sys::F_SETFD, flag) } {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    };
    let kept = move || {
        for &fd in &others {
            closed(fd, crate::sys::FD_CLOEXEC)?;
        }
        for &fd in &handed {
            closed(fd, 0)?;
        }
        Ok(())
    };
    // SAFETY: the closure only calls fcntl, which is safe after fork, and
    // allocates nothing
    unsafe { started.pre_exec(kept) };
}

impl Process {
    pub(in crate::process) fn id(&self) -> u32 {
        self.0.id()
    }

    pub(in crate::process) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.wait()
    }

    pub(in crate::process) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.try_wait()
    }

    pub(in crate::process) fn kill(&mut self) -> io::Result<()> {
        self.0.kill()
    }
}
