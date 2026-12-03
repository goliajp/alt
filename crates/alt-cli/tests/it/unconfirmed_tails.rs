//! A record that does not read past the boundary a file was last recorded
//! as synced to, with whole records after it, and whole records and
//! operations there that name content which is not stored: nothing there
//! was ever confirmed. `alt fsck` says what goes with the next command
//! that writes, or with the next that writes objects, and exits 3; that
//! command says what it discarded, and the two agree with what left the
//! files. The same record before the boundary, or without a boundary that
//! holds, is damage: reported, and nothing is cut.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Output;

use super::unconfirmed::{Lost, alt, alt_command, files, ok, power_cut, stderr};

mod boundary;
mod content;

pub(super) const LOGS: [&str; 5] = [
    "store/pack-00000001.altpack",
    "store/manifests/blobmap",
    "tier1",
    "map.alt",
    "oplog/log",
];
pub(super) const MARKERS: [&str; 2] = ["odb.durable", "oplog/durable"];

/// Bytes that neither compress nor repeat, `seed` telling one run from
/// another.
pub(super) fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut word = 0x9e37_79b9_7f4a_7c15u64 ^ seed;
    (0..len)
        .map(|_| {
            word ^= word << 13;
            word ^= word >> 7;
            word ^= word << 17;
            word as u8
        })
        .collect()
}

/// An archive of one stored entry, which the store keeps as parts.
pub(super) fn archive(body: &[u8]) -> Vec<u8> {
    let (name, size) = (b"part.bin", body.len() as u32);
    let mut out = b"PK\x03\x04".to_vec();
    out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(body);
    let directory = out.len() as u32;
    out.extend_from_slice(b"PK\x01\x02");
    out.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(name);
    let directory_len = out.len() as u32 - directory;
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    out.extend_from_slice(&directory_len.to_le_bytes());
    out.extend_from_slice(&directory.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub(super) fn lens(dir: &Path) -> [u64; 5] {
    LOGS.map(|log| fs::metadata(dir.join(".alt").join(log)).unwrap().len())
}

/// One commit, then two more that add records to all five logs. Returns
/// how long the logs were after the first, with the two markers as they
/// were then.
fn repo(dir: &Path) -> ([u64; 5], [Vec<u8>; 2]) {
    ok(alt(dir, &["init"]));
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    ok(alt(dir, &["add", "a.txt"]));
    ok(alt(dir, &["commit", "-m", "first"]));
    let first = lens(dir);
    let markers = MARKERS.map(|marker| fs::read(dir.join(".alt").join(marker)).unwrap());
    for round in 1..=2u64 {
        let names = [
            format!("t{round}.txt"),
            format!("l{round}.bin"),
            format!("z{round}.zip"),
        ];
        fs::write(dir.join(&names[0]), format!("text {round}\n")).unwrap();
        fs::write(dir.join(&names[1]), noise(round, 1 << 20)).unwrap();
        fs::write(dir.join(&names[2]), archive(&noise(round + 8, 4000))).unwrap();
        for name in &names {
            ok(alt(dir, &["add", name]));
        }
        ok(alt(dir, &["commit", "-m", &format!("round {round}")]));
    }
    let last = lens(dir);
    for (log, (first, last)) in LOGS.iter().zip(first.iter().zip(last)) {
        assert!(last > *first, "{log} holds nothing of the later commits");
    }
    (first, markers)
}

/// Puts the markers back to what they recorded after the first commit.
pub(super) fn lag(dir: &Path, markers: &[Vec<u8>; 2]) {
    for (marker, saved) in MARKERS.iter().zip(markers) {
        fs::write(dir.join(".alt").join(marker), saved).unwrap();
    }
    // the lock file's note of how far the files were synced
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(dir.join(".alt/odb.lock"))
        .unwrap();
    lock.write_all_at(&[0u8; 48], 1176).unwrap();
    // and the snapshot's of how far the operation log was
    if let Ok(snapshot) = fs::OpenOptions::new()
        .write(true)
        .open(dir.join(".alt/refs/snapshot"))
    {
        snapshot.write_all_at(&[0u8; 16], 5).unwrap();
    }
}

/// Changes a byte of the record that begins at `at` of log `n`.
pub(super) fn damage(dir: &Path, n: usize, at: u64) {
    // past a pack record's header, into what it holds
    let within = [41, 10, 10, 10, 14][n];
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".alt").join(LOGS[n]))
        .unwrap();
    let mut byte = [0u8];
    file.read_exact_at(&mut byte, at + within).unwrap();
    file.write_all_at(&[!byte[0]], at + within).unwrap();
}

/// What is said to go: bytes off each file, operations, and what they did
/// to the refs.
type Told = (BTreeMap<String, u64>, usize, Vec<String>);

/// What goes with any command that writes, and with one that writes
/// objects, as the check heads them.
const ANY: &str = "the next command that writes discards:\n";
const OBJECTS: &str = "the next command that writes objects discards:\n";

/// What the check `said` goes with the command of `header`.
fn told_by(said: &str, header: &str) -> Told {
    let mut told: Told = Default::default();
    let block = said.split(header).nth(1);
    for line in block.unwrap_or("").lines() {
        let line = line.trim_start();
        if let Some((bytes, file)) = line.split_once(" byte(s) at the end of ") {
            told.0.insert(file.to_owned(), bytes.parse().unwrap());
        } else if let Some(ops) = line.strip_suffix(" operation(s) at the end of the operation log")
        {
            told.1 = ops.parse().unwrap();
        } else if line.starts_with("to keep them") || line.starts_with("the next command") {
            break;
        } else {
            told.2.push(line.to_owned());
        }
    }
    told
}

/// Runs `alt fsck`, which is to change no file; gives its exit code, what
/// it printed, and what it said the next command that writes discards.
fn fsck(dir: &Path) -> (Option<i32>, String, Told) {
    let before = files(&dir.join(".alt"));
    let out = alt(dir, &["fsck"]);
    assert!(files(&dir.join(".alt")) == before, "fsck changed a file");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let told = told_by(&said, ANY);
    (out.status.code(), said + &stderr(&out), told)
}

/// The check after a writer cut what was never confirmed. The index may
/// still name blobs that went with the cut: the check then says so and
/// nothing else, and the files are added again before it is run anew.
fn fsck_once_staged_again(dir: &Path) -> (Option<i32>, String, Told) {
    let (code, said, told) = fsck(dir);
    if code == Some(0) {
        return (code, said, told);
    }
    assert_eq!((code, &told), (Some(128), &Told::default()), "{said}");
    for line in said.lines() {
        let entry =
            line.starts_with("fatal: fsck: index entry ") || line.starts_with("fsck: index entry ");
        assert!(
            entry && line.ends_with(", which is not stored: add the file again"),
            "{said}"
        );
    }
    ok(alt(dir, &["add", "."]));
    fsck(dir)
}

/// What a command that wrote said on stderr it discarded.
fn warned(out: &Output) -> Told {
    let mut told: Told = Default::default();
    for line in stderr(out).lines() {
        let Some(line) = line.strip_prefix("warning: ") else {
            continue;
        };
        if let Some(line) = line.strip_prefix("  ") {
            told.2.push(line.to_owned());
        } else if let Some((bytes, rest)) = line
            .strip_prefix("discarded ")
            .and_then(|line| line.split_once(" byte(s) at the end of "))
        {
            let file = rest.split(": ").next().unwrap();
            told.0.insert(file.to_owned(), bytes.parse().unwrap());
        } else if let Some((ops, _)) = line
            .strip_prefix("discarded ")
            .and_then(|line| line.split_once(" operation(s) at the end of the operation log"))
        {
            told.1 = ops.parse().unwrap();
        }
    }
    told
}

/// Where the last record of the operation log `bytes` begins.
fn last_op(bytes: &[u8]) -> u64 {
    let mut at = 5;
    loop {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if at + 4 + len + 8 == bytes.len() {
            break at as u64;
        }
        at += 4 + len + 8;
    }
}

/// The bytes that left the end of each log since they were `before` long,
/// a command having appended one operation since and nothing else.
fn went(dir: &Path, before: [u64; 5]) -> BTreeMap<String, u64> {
    let after = lens(dir);
    let ops = fs::read(dir.join(".alt/oplog/log")).unwrap();
    let ends = [after[0], after[1], after[2], after[3], last_op(&ops)];
    let cut = |m: usize| (LOGS[m].to_owned(), before[m] - ends[m]);
    (0..5).map(cut).filter(|(_, cut)| *cut > 0).collect()
}
