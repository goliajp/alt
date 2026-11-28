//! The order the live segments of a repository are read in: each has a sequence
//! of its own, taken under the lock of the row of its repository.
use super::*;

mod published;
mod schema_19;

/// the sequences of the live segments of the repository, in the order they
/// are read in, and the transactions the repository has counted
fn sequences(f: &Fixture) -> (Vec<i64>, i64) {
    let mut client = f.client();
    let live = "SELECT sequence FROM alt_pack_segments WHERE repository='repository' AND state='live' ORDER BY sequence,segment_id";
    let live = client.query(live, &[]).unwrap();
    let counted = "SELECT transaction_sequence FROM alt_repositories WHERE id='repository'";
    (
        live.iter().map(|row| row.get(0)).collect(),
        client.query_one(counted, &[]).unwrap().get(0),
    )
}
