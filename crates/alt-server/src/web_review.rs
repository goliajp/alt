//! Browser projection of the same verified review used by native approval.
use crate::NativeOptions;
use alt_json::{Value, json};
use alt_remote_protocol::{RecordKind, RequestKey};
use alt_server_store::{Credential, Error, Result, Store};
use alt_task_service::{ArtifactSource, RecordKey, TaskRecord, VerifiedPublication};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(alt_json::FromJson)]
struct Changes {
    changes: Vec<Change>,
}
#[derive(alt_json::FromJson)]
struct Change {
    path: String,
    before: Option<Version>,
    after: Option<Version>,
}
#[derive(alt_json::FromJson)]
struct Version {
    oid: String,
    mode: u32,
    utf8: Option<String>,
    /// the bytes of the version, which one that is no UTF-8 is read by
    bytes_hex: Option<String>,
}
/// The reviews that are verified for their pages at once. A page has the whole
/// of what it shows verified anew, on a worker and in the memory that takes, and
/// a reader may ask for as many as there are workers: half of the workers do
/// this at once, and a page beyond that is told to come again.
pub struct Reviews {
    under_way: AtomicUsize,
    most: usize,
}

/// One review being verified, until it is dropped.
pub struct Place<'a>(&'a Reviews);

impl Reviews {
    pub fn of(workers: usize) -> Self {
        Reviews {
            under_way: AtomicUsize::new(0),
            most: workers.div_ceil(2),
        }
    }

    pub fn begin(&self) -> Result<Place<'_>> {
        if self.under_way.fetch_add(1, Ordering::AcqRel) >= self.most {
            self.under_way.fetch_sub(1, Ordering::AcqRel);
            return Err(Error::Busy("reviews being verified for their pages"));
        }
        Ok(Place(self))
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.under_way.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The bytes of a version: those of its text, or what it has in their place
/// where it is no UTF-8.
fn bytes(version: &Option<Version>) -> Result<Option<std::borrow::Cow<'_, [u8]>>> {
    let Some(version) = version else {
        return Ok(None);
    };
    if let Some(text) = &version.utf8 {
        return Ok(Some(text.as_bytes().into()));
    }
    let hex = version.bytes_hex.as_deref();
    let hex = hex
        .ok_or(Error::Integrity("review version bytes"))?
        .as_bytes();
    let digit = |b: u8| char::from(b).to_digit(16).map(|digit| digit as u8);
    let (pairs, rest) = hex.as_chunks::<2>();
    let read = pairs.iter().map(|p| Some(digit(p[0])? * 16 + digit(p[1])?));
    let read: Option<Vec<u8>> = read.collect();
    match (read, rest.is_empty()) {
        (Some(read), true) => Ok(Some(read.into())),
        _ => Err(Error::Integrity("review version bytes")),
    }
}

/// What is left of what the changes of a review are written in, the whole
/// versions and the hunks each, and whether something was left out.
struct Room {
    versions: usize,
    hunks: usize,
    /// a change of text was left without its versions, or changes were left out
    truncated: bool,
    /// the hunks of a change were not all told
    hunks_cut: bool,
    /// what comparing the versions of the changes may come to still
    work: u64,
}

/// The two whole versions of a change of text, every line of the one after a
/// `-` and of the other after a `+`, bytes that are no UTF-8 written as the
/// mark of that; or why they are not given: one is no text (`binary`), as
/// the page of a commit holds a file to be, or there is no room for them
/// (`size`).
fn patch(
    (before, after): (Option<&[u8]>, Option<&[u8]>),
    room: &mut Room,
) -> std::result::Result<String, &'static str> {
    if [before, after]
        .into_iter()
        .flatten()
        .any(crate::compared::binary)
    {
        return Err("binary");
    }
    let text_size = before.map_or(0, <[u8]>::len) + after.map_or(0, <[u8]>::len);
    if text_size.saturating_mul(2).saturating_add(128) > room.versions {
        room.truncated = true;
        return Err("size");
    }
    let mut patch = String::from("--- before (complete file)\n+++ after (complete file)\n");
    for (version, sign) in [(before, '-'), (after, '+')] {
        let text = version.map(String::from_utf8_lossy);
        for line in text.iter().flat_map(|text| text.split('\n')) {
            patch.push(sign);
            patch.push_str(line);
            patch.push('\n');
        }
    }
    room.versions = room.versions.saturating_sub(patch.len());
    Ok(patch)
}

/// one change as the page of a review shows it, within the room there is
fn shown(change: &Change, room: &mut Room) -> Result<Value> {
    let (before, after) = (bytes(&change.before)?, bytes(&change.after)?);
    let (before, after) = (before.as_deref(), after.as_deref());
    let (patch, mut uncompared) = match patch((before, after), room) {
        Ok(patch) => (Some(patch), None),
        Err(why) => (None, Some(why)),
    };
    // What changed is told beside the two whole versions, as the page of a
    // commit tells it and with the same word for why it is not: within as
    // much again as the versions are given in, and within the lines a review
    // compares. Hunks that were cut or left out are told by a word of their
    // own: what says that the versions were left out says that and nothing else.
    let takes = crate::compared::lines(before, after);
    let mut compared = None;
    if patch.is_some() && takes > room.work.min(crate::compared::LINES) {
        (room.hunks_cut, uncompared) = (true, Some("lines"));
    } else if patch.is_some() {
        room.work -= takes;
        // versions given whole are text, which is compared
        compared = crate::compared::compare(before, after, 0, (usize::MAX, room.hunks))?;
        let written = alt_json::to_vec(&compared.as_ref().map(|compared| &compared.hunks))?.len();
        room.hunks = room.hunks.saturating_sub(written);
        room.hunks_cut |= (compared.as_ref()).is_some_and(|compared| compared.hunks_next.is_some());
    }
    let kind = crate::compared::kind(change.before.is_some(), change.after.is_some());
    Ok(
        json!({"path":change.path,"kind":kind,"before":change.before.as_ref().map(|v|&v.oid),"after":change.after.as_ref().map(|v|&v.oid),"before_mode":change.before.as_ref().map(|v|v.mode),"after_mode":change.after.as_ref().map(|v|v.mode),"patch":patch,"compared":compared,"uncompared":uncompared}),
    )
}

pub fn inspect(
    store: &mut Store,
    credential: &Credential,
    options: &NativeOptions,
    key: &RequestKey,
) -> Result<Value> {
    let limits = store.limits();
    let work = store.read_review(credential, key, limits.graph_objects)?;
    {
        let verified = VerifiedPublication::verify(
            work.publication(),
            work.manifest(),
            work.source(),
            work.artifacts(),
            limits,
            options.task_limits,
        )?;
        let tasks = verified
            .tasks
            .as_ref()
            .ok_or(Error::Precondition("task review required"))?;
        let graph = tasks.prepared();
        let mut integrations = std::collections::BTreeSet::new();
        for root in &work.publication().record_roots {
            match root.kind {
                RecordKind::Integration => {
                    integrations.insert(root.id.clone());
                }
                RecordKind::Delivery => {
                    let TaskRecord::Delivery(delivery) = graph.record(&RecordKey {
                        kind: alt_task_service::RecordKind::Delivery,
                        id: root.id.clone(),
                    })?
                    else {
                        return Err(Error::Integrity("delivery record"));
                    };
                    integrations.insert(delivery.integration.clone());
                }
                _ => {}
            }
        }
        if integrations.len() != 1 {
            return Err(Error::Precondition(
                "select one integration for browser review",
            ));
        }
        let integration_id = integrations.into_iter().next().unwrap();
        let TaskRecord::Integration(integration) = graph.record(&RecordKey {
            kind: alt_task_service::RecordKind::Integration,
            id: integration_id.clone(),
        })?
        else {
            return Err(Error::Integrity("integration record"));
        };
        let TaskRecord::Review(review) = graph.record(&RecordKey {
            kind: alt_task_service::RecordKind::Review,
            id: integration.review.clone(),
        })?
        else {
            return Err(Error::Integrity("review record"));
        };
        let TaskRecord::Evidence(evidence) = graph.record(&RecordKey {
            kind: alt_task_service::RecordKind::Evidence,
            id: review.evidence.clone(),
        })?
        else {
            return Err(Error::Integrity("evidence record"));
        };
        let current = store.inspect_current_integration(
            credential,
            &work,
            &verified.graph,
            tasks,
            &integration_id,
        )?;
        let inspected = current.selection.approval_context(limits)?;
        let mut bytes = Vec::new();
        if review.changes.bytes > options.task_limits.structured_bytes as u64 {
            return Err(Error::Limit("review bytes"));
        }
        work.artifacts()
            .open(&review.changes)?
            .take(review.changes.bytes + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 != review.changes.bytes
            || alt_hash::blake3::hash(&bytes).to_hex().as_str() != review.changes.blake3
        {
            return Err(Error::Integrity("review original bytes"));
        }
        let original: Changes = alt_json::from_slice(&bytes)?;
        let mut room = Room {
            versions: 2 * 1024 * 1024,
            hunks: 2 * 1024 * 1024,
            truncated: false,
            hunks_cut: false,
            work: crate::compared::ANSWER_LINES,
        };
        let mut projected = Vec::new();
        for change in &original.changes {
            if projected.len() >= 2000 {
                room.truncated = true;
                break;
            }
            projected.push(shown(change, &mut room)?);
        }
        let truncated = room.truncated;
        work.check_read_integrity()?;
        let original_url = format!(
            "/web/repositories/{}/epochs/{}/requests/{}/{}/content/{}/download",
            key.scope.repository_instance_id,
            key.scope.recovery_epoch,
            key.actor_id,
            key.request_id,
            review.changes.blake3
        );
        Ok(
            json!({"key":key,"inspected":inspected,"integration_id":integration_id,"candidate_id":review.candidate,"historical_reviewer":review.reviewer,"changes":projected,"changes_truncated":truncated,"compared_truncated":room.hunks_cut,"original_changes_url":original_url,"evidence":[{"id":review.evidence,"command":evidence.actual_context.commands.iter().map(|v|v.join(" ")).collect::<Vec<_>>().join("\n"),"outcome":alt_json::to_string(&evidence.termination)?,"source":current.evidence.source_proof,"accepted":current.evidence.eligible,"reason":current.evidence.reasons.join(", ")}],"approved":current.approved,"eligible":current.eligible,"reason":current.reason}),
        )
    }
}

#[cfg(test)]
mod json_tests {
    use super::*;

    #[test]
    fn recorded_verdicts() {
        alt_json_testkit::fixtures::verify_reader::<Changes>(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/json"),
            "web_review-Changes",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        Room {
            versions: 2 * 1024 * 1024,
            hunks: 2 * 1024 * 1024,
            truncated: false,
            hunks_cut: false,
            work: crate::compared::ANSWER_LINES,
        }
    }

    #[test]
    fn hunks_that_are_cut_or_left_out_are_told_by_a_word_of_their_own() {
        // twenty-two thousand lines of two letters, all changed: a line is
        // written in more among the hunks than among the two whole versions
        let version = |letters: &str| {
            Some(Version {
                oid: "0".repeat(40),
                mode: 0o100644,
                utf8: Some(format!("{letters}\n").repeat(22_000)),
                bytes_hex: None,
            })
        };
        let change = Change {
            path: "many".into(),
            before: version("ab"),
            after: version("cd"),
        };
        let mut room = room();
        for _ in 0..7 {
            let told = shown(&change, &mut room).unwrap();
            assert!(told["patch"].is_string());
            assert_eq!(told["compared"]["hunks_next"], Value::Null);
            assert_eq!(told["uncompared"], Value::Null);
            assert_eq!(told["compared"]["additions"], 22_000);
        }
        assert_eq!((room.truncated, room.hunks_cut), (false, false));
        // The eighth is given whole, and its hunks are not all told: what says
        // that versions were left out does not say so for the hunks.
        let told = shown(&change, &mut room).unwrap();
        assert!(told["patch"].is_string() && told["compared"]["hunks_next"].is_string());
        assert_eq!((room.truncated, room.hunks_cut), (false, true));
        // one past the lines a review compares still is given whole, and not compared
        (room.hunks_cut, room.work) = (false, 44_001);
        let told = shown(&change, &mut room).unwrap();
        assert!(told["patch"].is_string() && told["compared"].is_null());
        assert_eq!(told["uncompared"], "lines");
        assert_eq!((room.truncated, room.hunks_cut), (false, true));
        // a change the versions of which have no room is told so, as before
        room.versions = 1000;
        let again = shown(&change, &mut room).unwrap();
        assert!(again["patch"].is_null() && again["compared"].is_null());
        assert_eq!(again["uncompared"], "size");
        assert!(room.truncated);
    }

    #[test]
    fn a_version_is_no_text_on_the_page_of_a_review_as_on_that_of_a_commit() {
        let version = |utf8: Option<&str>, bytes: &[u8]| {
            Some(Version {
                oid: "0".repeat(40),
                mode: 0o100644,
                utf8: utf8.map(str::to_owned),
                bytes_hex: Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
            })
        };
        let told = |before: Option<Version>, after: Option<Version>| {
            let (path, mut room) = ("file".to_owned(), room());
            let change = Change {
                path,
                before,
                after,
            };
            shown(&change, &mut room).unwrap()
        };
        // no UTF-8 and no NUL in it: text, given whole and compared
        let latin = told(None, version(None, b"caf\xe9\n"));
        assert_eq!(latin["uncompared"], Value::Null);
        assert_eq!(latin["compared"]["hunks"][0]["lines"][0], "+caf\u{fffd}");
        assert!(
            latin["patch"]
                .as_str()
                .unwrap()
                .ends_with("+caf\u{fffd}\n+\n")
        );
        // UTF-8 with a NUL in it: no text, and neither given nor compared
        let nul = told(version(Some("a\n"), b"a\n"), version(Some("a\0b"), b"a\0b"));
        assert_eq!(nul["uncompared"], "binary");
        assert!(nul["patch"].is_null() && nul["compared"].is_null());
        let image = told(None, version(None, b"\x89PNG\0\0"));
        assert_eq!(image["uncompared"], "binary");
        assert!(image["patch"].is_null() && image["compared"].is_null());
        // whatever is told, a change with its versions given is not said to be no text
        for change in [&latin, &nul, &image] {
            assert!(change["patch"].is_null() || change["uncompared"] != "binary");
        }
        // a version that is no UTF-8 and has no bytes is not what a review holds
        let none = Some(Version {
            bytes_hex: None,
            ..version(None, b"").unwrap()
        });
        let change = Change {
            path: "file".into(),
            before: None,
            after: none,
        };
        assert!(matches!(
            shown(&change, &mut room()),
            Err(Error::Integrity(_))
        ));
    }

    #[test]
    fn half_of_the_workers_verify_reviews_at_once_and_one_more_is_told_to_come_again() {
        let reviews = Reviews::of(3);
        let (first, second) = (reviews.begin().unwrap(), reviews.begin().unwrap());
        assert!(matches!(reviews.begin(), Err(Error::Busy(_))));
        assert!(matches!(reviews.begin(), Err(Error::Busy(_))));
        drop(first);
        let third = reviews.begin().unwrap();
        assert!(reviews.begin().is_err());
        drop((second, third));
        assert_eq!(reviews.under_way.load(Ordering::Acquire), 0);
        // one worker has its one review
        let alone = Reviews::of(1);
        let _place = alone.begin().unwrap();
        assert!(alone.begin().is_err());
    }
}
