//! The data step of schema 24. The live segments of a repository are read in the
//! order of their sequences, and a delta is made of what the segments before its
//! own hold. Older versions could leave two live segments of a repository at one
//! sequence: the step of schema 19 gave its segment the sequence the last
//! transaction had, whose segment may be live. Here every live segment is given a
//! sequence of its own, and the index that goes with this version then holds
//! that no two share one.
//!
//! The order the segments are read in stays as it was, by sequence and then by
//! id, but for segments of one sequence where one is made of another that came
//! after it by its id: that one goes behind what it is made of. A segment that
//! has to move takes the next sequence, and those after it move as far as makes
//! room for it, so that none is read before a segment it was read behind.
//!
//! A publication takes the sequence after the last its repository counted, so
//! a repository that has counted to less than the sequence of a live segment
//! is made to have counted to it.

use crate::{
    ByteStore, Error, Result,
    database::Transaction,
    schema_v19::{Live, live_segments},
    store::integer,
};
use alt_pack_segment::{SegmentSet, outside_bases};
use std::sync::Arc;

/// Runs inside the migration transaction, ahead of the index. A repository whose
/// live segments each have a sequence of their own is left as it is.
pub(crate) fn separate(tx: &mut Transaction<'_>, bytes: &ByteStore) -> Result<()> {
    let shared = tx.query(
        "SELECT DISTINCT repository FROM (SELECT repository FROM alt_pack_segments WHERE state='live' GROUP BY repository,sequence HAVING count(*)>1) shared ORDER BY repository",
        &[],
    )?;
    for row in shared {
        let repository: String = row.get(0);
        if let Err(error) = separate_repository(tx, bytes, &repository) {
            alt_server_telemetry::BackgroundLog::current().failed(
                "schema 24 migration",
                &repository,
                &error,
            );
            return Err(error);
        }
    }
    tx.execute(
        "UPDATE alt_repositories r SET transaction_sequence=live.last FROM (SELECT repository,max(sequence) AS last FROM alt_pack_segments WHERE state='live' GROUP BY repository) live WHERE live.repository=r.id AND live.last>r.transaction_sequence",
        &[],
    )?;
    Ok(())
}

fn separate_repository(
    tx: &mut Transaction<'_>,
    bytes: &ByteStore,
    repository: &str,
) -> Result<()> {
    let live = live_segments(tx, bytes, repository)?;
    let mut ordered: Vec<&Live> = Vec::with_capacity(live.len());
    let mut at = 0;
    while at < live.len() {
        let of_one = |other: &&Live| other.sequence == live[at].sequence;
        let end = at + live[at..].iter().take_while(of_one).count();
        if end - at == 1 {
            ordered.push(&live[at]);
        } else {
            let older = ordered.iter().map(|live| Arc::clone(&live.segment));
            ordered.extend(read_order(
                &live[at..end],
                &SegmentSet::new(older.collect()),
            )?);
        }
        at = end;
    }
    let mut last = 0;
    for live in ordered {
        let sequence = live.sequence.max(last + 1);
        if sequence != live.sequence {
            tx.execute(
                "UPDATE alt_pack_segments SET sequence=$3 WHERE repository=$1 AND segment_id=$2",
                &[&repository, &live.id, &integer(sequence)?],
            )?;
        }
        last = sequence;
    }
    Ok(())
}

/// The live segments of one sequence, which come in the order of their ids, in an
/// order each is read in: for every object a delta of it is made of that no
/// segment of `older`, which are read before them all, has, behind one of them
/// that holds it.
fn read_order<'a>(of_one: &'a [Live], older: &SegmentSet) -> Result<Vec<&'a Live>> {
    // for each of them, the others that hold each such object
    let mut behind = Vec::with_capacity(of_one.len());
    for (at, live) in of_one.iter().enumerate() {
        let bases =
            outside_bases(&live.segment).map_err(|_| Error::Integrity("pack segment index"))?;
        let mut held_by = Vec::new();
        for base in bases.iter().filter(|base| !older.locate_any(base)) {
            let holds =
                |(other, held): &(usize, &Live)| *other != at && held.segment.find(base).is_some();
            let others = of_one.iter().enumerate().filter(holds);
            let others: Vec<usize> = others.map(|(other, _)| other).collect();
            if !others.is_empty() {
                held_by.push(others);
            }
        }
        behind.push(held_by);
    }
    let mut left: Vec<usize> = (0..of_one.len()).collect();
    let mut order = Vec::with_capacity(of_one.len());
    while !left.is_empty() {
        let read = |at: &usize| {
            let placed = |others: &Vec<usize>| others.iter().any(|other| !left.contains(other));
            behind[*at].iter().all(placed)
        };
        let next = left.iter().position(read).ok_or(Error::Integrity(
            "live pack segments of one sequence are made of each other",
        ))?;
        order.push(&of_one[left.remove(next)]);
    }
    Ok(order)
}
