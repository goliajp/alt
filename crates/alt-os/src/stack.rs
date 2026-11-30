//! Telling a stack overflow apart from any other fault.
//!
//! A program entered through the C `main` gets no report from the standard
//! library when a thread runs out of stack: it just dies of SIGSEGV.
//! [`report_overflow`] installs a handler that prints the usual message and
//! aborts when the faulting address lies at the faulting thread's stack
//! pointer, and steps aside for every other fault. A handler cannot run on
//! the stack that ran out, so each thread needs a signal stack of its own:
//! the main thread gets it from `report_overflow` (three system calls, no
//! files read), every other thread from [`cover_thread`].
//!
//! Windows runs a handler for an exception on the stack of the thread
//! that raised it, in the room the thread set aside for that, and has one
//! list of handlers for the whole process: once [`report_overflow`] was
//! called every thread that overflows is reported, under its name if it
//! called [`cover_thread`] and as `<unnamed>` if not. The process then
//! ends as Windows ends one for a stack overflow, with the status
//! `0xC00000FD`, where the other systems end it with an abort.

#[cfg(unix)]
#[path = "stack/unix.rs"]
mod system;
#[cfg(windows)]
#[path = "stack/windows.rs"]
mod system;

pub use system::{cover_thread, report_overflow};

/// `run`, for a new thread to start with: covered by [`cover_thread`]
/// before anything else happens on it.
pub fn covered<T>(run: impl FnOnce() -> T) -> impl FnOnce() -> T {
    move || {
        cover_thread();
        run()
    }
}
