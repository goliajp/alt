//! Sequences of what handles do to a version 2 log, on blocks of three
//! sizes and of three batches of seeds (`v2_sequences`), each with the
//! note beside the log kept, meddled with before any read of it, or
//! never written: as many as a gate has the time for, the rest of the
//! sixty thousand where the environment asks for them, and as many more
//! as it names, of seeds of its choosing.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Condvar, Mutex, PoisonError};

use super::v2_counts::{COUNTS, Counts, NAMED};
use super::v2_driver::Run;
use super::v2_power::Power;

/// Runs the sequence of `steps` steps that `seed` gives on a log with
/// blocks of two to the power of `block_exp` bytes, and tells what was
/// done when a step of it fails.
fn run(seed: u64, block_exp: u8, steps: usize, counts: &'static Counts) {
    let fsyncs = alt_oplog::v2::fsyncs_asked();
    let mut run = Run::new(seed, block_exp, counts);
    let ran = catch_unwind(AssertUnwindSafe(|| {
        for _ in 0..steps {
            run.step();
            run.held_to_the_model();
        }
        // every caller asks at last, however long ago it wrote
        for index in 0..run.handles.len() {
            run.all_ask(index);
        }
        run.held_to_the_model();
    }));
    alt_oplog::v2::cut_dies_after(None);
    alt_oplog::v2::before_note_read(None);
    Power::off();
    if let Err(panic) = ran {
        eprintln!(
            "the sequence of seed {seed}, blocks of 2^{block_exp}, the note beside the log {:?}:\n{}",
            run.beside,
            run.trace.join("\n")
        );
        resume_unwind(panic);
    }
    let fsyncs = alt_oplog::v2::fsyncs_asked() - fsyncs;
    counts.fsyncs.fetch_add(fsyncs, Ordering::Relaxed);
    counts
        .real
        .fetch_add(run.power.real as u64, Ordering::Relaxed);
    counts.sequences.fetch_add(1, Ordering::Relaxed);
}

/// The sequences running at once, across all the tests of this file,
/// which run side by side: one per processor, more would only wait for
/// one. Each holds up to four handles on its log, and descriptors with
/// them, of which a process may have as few as 256.
static RUNNING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Runs `sequence` once fewer sequences run than there are processors.
fn in_turn(sequence: impl FnOnce()) {
    let most = std::thread::available_parallelism().map_or(1, |n| n.get());
    let (running, freed) = &RUNNING;
    let mut now = running.lock().unwrap_or_else(PoisonError::into_inner);
    while *now >= most {
        now = freed.wait(now).unwrap_or_else(PoisonError::into_inner);
    }
    *now += 1;
    drop(now);
    // given back however the sequence ends
    struct Turn;
    impl Drop for Turn {
        fn drop(&mut self) {
            *RUNNING.0.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
            RUNNING.1.notify_one();
        }
    }
    let _turn = Turn;
    sequence();
}

/// Runs the `sequences` sequences of the seeds from `first` on, on logs
/// with blocks of two to the power of `block_exp` bytes.
fn run_all(first: u64, block_exp: u8, sequences: u64, counts: &'static Counts) {
    const THREADS: u64 = 8;
    std::thread::scope(|scope| {
        for thread in 0..THREADS {
            scope.spawn(move || {
                for seed in (first + thread..first + sequences).step_by(THREADS as usize) {
                    in_turn(|| run(seed, block_exp, 40, counts));
                }
            });
        }
    });
}

/// Runs the `sequences` sequences of the seeds from `first` on, on
/// blocks of two to the power of `block_exp` bytes, and holds the run to
/// having done each kind of thing a sequence is drawn to do, where it is
/// of sequences enough for that.
fn held(first: u64, block_exp: u8, sequences: u64, counts: &'static Counts) {
    let began = std::time::Instant::now();
    run_all(first, block_exp, sequences, counts);
    let of = counts.named();
    let counted: Vec<String> = of
        .iter()
        .map(|(what, count)| format!("{} {what}", count.load(Ordering::Relaxed)))
        .collect();
    eprintln!(
        "seeds from {first}, blocks of 2^{block_exp} bytes, {:.1} seconds: {}",
        began.elapsed().as_secs_f64(),
        counted.join(", ")
    );
    assert_eq!(counts.sequences.load(Ordering::Relaxed), sequences);
    if sequences < 4_000 {
        return;
    }
    for (what, count) in of {
        // a cut is refused within where the log is synced a few times
        // in ten thousand sequences
        let seldom = what.starts_with("cuts refused within") && sequences < 10_000;
        assert!(seldom || count.load(Ordering::Relaxed) > 0, "no {what}");
    }
    // a cut refused for a frame to keep is one the log had to refuse,
    // a sync having covered a frame, or one it cannot tell from that;
    // those are fewer
    let count = |of: &std::sync::atomic::AtomicU64| of.load(Ordering::Relaxed);
    let needed = count(&counts.kept_needed);
    let unneeded = count(&counts.kept_uncovered);
    assert_eq!(needed + unneeded, count(&counts.kept_refused));
    assert!(
        unneeded < needed,
        "{unneeded} cuts refused that nobody needed"
    );
    // a handle is refused a boundary over an op that needs no look
    // where nothing tells it so: less than every other time, and where
    // the note beside the log is kept, less than one time in ten
    let (refused, more) = (count(&counts.unjudged), count(&counts.unjudged_more));
    let noted = count(&counts.unjudged_more_noted);
    assert!(
        (more + noted) * 2 < refused && noted * 10 < refused,
        "{more} and {noted} of {refused} boundaries refused over ops that need no look"
    );
}

/// The first seed of each batch a gate runs, and how many sequences a
/// batch has on blocks of 1, 4 and 16 KiB.
const BATCHES: [u64; 3] = [0, 7_310_000, 1_124_000_000];
const OF_A_BATCH: [u64; 3] = [10_000, 6_000, 4_000];

/// Of a thousand sequences of a batch, how many a gate runs: what it has
/// the time for, five minutes on eight cores that it shares with others.
/// The rest are run where the environment asks for them.
const IN_A_GATE: u64 = 500;

/// How many of the sequences of a batch on blocks of two to the power
/// of `block_exp` bytes a gate runs.
fn in_a_gate(block_exp: u8) -> u64 {
    OF_A_BATCH[(block_exp as usize - 10) / 2] * IN_A_GATE / 1_000
}

/// [`held`] for the sequences of batch `batch` of the seeds a gate runs.
fn all_of(batch: usize, block_exp: u8) {
    let counts = &COUNTS[batch][(block_exp as usize - 10) / 2];
    held(BATCHES[batch], block_exp, in_a_gate(block_exp), counts);
}

#[test]
#[ignore = "runs the sequences ALT_OPLOG_SEQUENCES names, as `first seed:how many:block exponent`: \
            more of them, of other seeds, than a gate has the time for"]
fn the_sequences_the_environment_names_hold() {
    let Ok(named) = std::env::var("ALT_OPLOG_SEQUENCES") else {
        return;
    };
    let mut parts = named.split(':').map(|part| part.parse::<u64>().unwrap());
    let mut next = || parts.next().expect("first seed:how many:block exponent");
    let (first, sequences, block_exp) = (next(), next(), next());
    held(first, block_exp as u8, sequences, &NAMED);
}

#[test]
fn the_sequences_a_gate_leaves_out_hold_where_the_environment_asks_for_them() {
    if std::env::var_os("ALT_OPLOG_LEFT_OUT").is_none() {
        return;
    }
    for first in BATCHES {
        for block_exp in [10, 12, 14] {
            let (all, run) = (
                OF_A_BATCH[(block_exp as usize - 10) / 2],
                in_a_gate(block_exp),
            );
            let counts = Box::leak(Box::new(Counts::new()));
            held(first + run, block_exp, all - run, counts);
        }
    }
}

#[test]
fn whatever_handles_do_none_takes_for_looked_at_or_synced_what_the_file_and_its_writers_do_not() {
    all_of(0, 10);
}

#[test]
fn whatever_handles_do_to_a_log_of_four_kibibyte_blocks_it_holds_what_its_writers_left_in_it() {
    all_of(0, 12);
}

#[test]
fn whatever_handles_do_to_a_log_of_sixteen_kibibyte_blocks_it_holds_what_its_writers_left_in_it() {
    all_of(0, 14);
}

#[test]
fn the_sequences_of_a_second_batch_of_seeds_hold_on_blocks_of_one_kibibyte() {
    all_of(1, 10);
}

#[test]
fn the_sequences_of_a_second_batch_of_seeds_hold_on_blocks_of_four_kibibytes() {
    all_of(1, 12);
}

#[test]
fn the_sequences_of_a_second_batch_of_seeds_hold_on_blocks_of_sixteen_kibibytes() {
    all_of(1, 14);
}

#[test]
fn the_sequences_of_a_third_batch_of_seeds_hold_on_blocks_of_one_kibibyte() {
    all_of(2, 10);
}

#[test]
fn the_sequences_of_a_third_batch_of_seeds_hold_on_blocks_of_four_kibibytes() {
    all_of(2, 12);
}

#[test]
fn the_sequences_of_a_third_batch_of_seeds_hold_on_blocks_of_sixteen_kibibytes() {
    all_of(2, 14);
}
