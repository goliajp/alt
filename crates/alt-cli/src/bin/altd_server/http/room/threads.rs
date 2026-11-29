//! The threads of the connections: one for each that is served, and one
//! for each that is told there is no room. A thread that cannot be
//! started was given nothing yet, so what it was to have is still the
//! caller's to end: no connection is let go of inside the call that was
//! to start its thread. None of this is called with the line held, which
//! the end of a connection asks for.

use std::sync::Arc;
use std::sync::mpsc;

use super::super::counted::Taken;
use super::super::{Open, Response, Shared, connection, paced};

/// Starts a thread `name` that does `run` with `what`, which is given
/// back where none can be started.
fn started<T: Send + 'static>(
    shared: &Shared,
    (name, stack): (&str, usize),
    what: T,
    run: fn(T),
) -> Result<(), T> {
    #[cfg(test)]
    if shared.unstarted.load(std::sync::atomic::Ordering::Acquire) {
        return Err(what);
    }
    let _ = shared;
    let (hand, handed) = mpsc::sync_channel(1);
    let thread = std::thread::Builder::new().stack_size(stack);
    let begun = thread.name(name.into()).spawn(move || {
        if let Ok(what) = handed.recv() {
            run(what);
        }
    });
    match begun {
        Ok(_) => hand.send(what).map_err(|back| back.0),
        Err(_) => Err(what),
    }
}

/// Tells the connection that the server has no room and ends it. Where
/// it `lingers`, what the peer still sends is waited for, so that it
/// reads the answer whole.
fn told(shared: &Shared, taken: Taken, lingers: bool) {
    let refusal = Response::from_string("the server has no room for another connection\n");
    let (stream, counted) = taken.apart();
    let mut source = paced::Source::new(stream, shared.limits, None);
    source.counted = Some(Box::new(counted));
    let sent = refusal.with_status_code(503).outgoing(true, false);
    let _ = sent.send(&mut source);
    if lingers {
        source.close();
    }
}

/// Serves the connection on a thread of its own. Where none can be
/// started it is counted out again and told there is no room, here.
pub(super) fn serve(open: Open, taken: Taken) {
    let shared = Arc::clone(&open.0);
    let run = |(open, taken): (Open, Taken)| connection(open, taken);
    let thread = ("connection", 256 * 1024);
    if let Err((open, taken)) = started(&shared, thread, (open, taken), run) {
        drop(open);
        told(&shared, taken, false);
    }
}

/// Tells a connection counted among the refused that there is no room,
/// on a thread of its own where one can be started.
pub(super) fn refuse(shared: &Arc<Shared>, taken: Taken) {
    let run = |(shared, taken): (Arc<Shared>, Taken)| {
        told(&shared, taken, true);
        shared.told();
    };
    let thread = ("refused", 64 * 1024);
    if let Err((shared, taken)) = started(shared, thread, (Arc::clone(shared), taken), run) {
        told(&shared, taken, false);
        shared.told();
    }
}
