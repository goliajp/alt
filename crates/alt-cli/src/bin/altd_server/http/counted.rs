//! The files the connections have open, counted as they come and go: the
//! server takes what else is open for files of no connection, and that is
//! never to be too little. So a file is counted once it is open, and no
//! longer counted before it is closed.

use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::Shared;

/// Called once the file a body is received into is made: what it gives
/// is let go of before the file is closed.
pub(super) type Made<'a> = &'a mut dyn FnMut() -> Box<dyn Send>;

/// Files of the connections, counted for as long as this is there:
/// made once they are open, and let go of before they are closed.
pub(super) struct Held(Arc<Shared>, usize);

impl Held {
    pub(super) fn of(shared: &Arc<Shared>, files: usize) -> Self {
        shared.files.fetch_add(files, Ordering::AcqRel);
        Held(Arc::clone(shared), files)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.files.fetch_sub(self.1, Ordering::AcqRel);
    }
}

/// A connection that was taken, with the count of its socket, which is
/// let go of first.
pub(super) struct Taken {
    counted: Held,
    stream: TcpStream,
}

impl Taken {
    pub(super) fn of(counted: Held, stream: TcpStream) -> Self {
        Taken { counted, stream }
    }

    pub(super) fn apart(self) -> (TcpStream, Held) {
        (self.stream, self.counted)
    }
}
