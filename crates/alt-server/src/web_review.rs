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

/// the text of a version, where it is one
fn text(version: &Option<Version>) -> Option<&[u8]> {
    let text = version.as_ref()?.utf8.as_deref()?;
    Some(text.as_bytes())
}

/// What is left of what the changes of a review are written in, the whole
/// versions and the hunks each, and whether something was left out.
struct Room {
    versions: usize,
    hunks: usize,
    truncated: bool,
}

/// one change as the page of a review shows it, within the room there is
fn shown(change: &Change, room: &mut Room) -> Result<Value> {
    let text_size = change
        .before
        .as_ref()
        .and_then(|v| v.utf8.as_ref())
        .map_or(0, String::len)
        + change
            .after
            .as_ref()
            .and_then(|v| v.utf8.as_ref())
            .map_or(0, String::len);
    let binary = change.before.as_ref().is_some_and(|v| v.utf8.is_none())
        || change.after.as_ref().is_some_and(|v| v.utf8.is_none());
    let patch = if !binary && text_size.saturating_mul(2).saturating_add(128) <= room.versions {
        let mut text = String::from("--- before (complete file)\n+++ after (complete file)\n");
        if let Some(before) = change.before.as_ref().and_then(|v| v.utf8.as_deref()) {
            for line in before.split('\n') {
                text.push('-');
                text.push_str(line);
                text.push('\n');
            }
        }
        if let Some(after) = change.after.as_ref().and_then(|v| v.utf8.as_deref()) {
            for line in after.split('\n') {
                text.push('+');
                text.push_str(line);
                text.push('\n');
            }
        }
        room.versions = room.versions.saturating_sub(text.len());
        Some(text)
    } else {
        if !binary {
            room.truncated = true;
        }
        None
    };
    // What changed is told beside the two whole versions, as the page of
    // a commit tells it, within as much again as the versions are given in.
    let compared = match &patch {
        Some(_) => {
            let (before, after) = (text(&change.before), text(&change.after));
            let told = (usize::MAX, room.hunks);
            let compared = crate::compared::compare(before, after, 0, told)?;
            let written = alt_json::to_vec(&compared.hunks)?.len();
            room.hunks = room.hunks.saturating_sub(written);
            room.truncated |= compared.hunks_next.is_some();
            Some(compared)
        }
        None => None,
    };
    let kind = crate::compared::kind(change.before.is_some(), change.after.is_some());
    Ok(
        json!({"path":change.path,"kind":kind,"before":change.before.as_ref().map(|v|&v.oid),"after":change.after.as_ref().map(|v|&v.oid),"before_mode":change.before.as_ref().map(|v|v.mode),"after_mode":change.after.as_ref().map(|v|v.mode),"patch":patch,"compared":compared}),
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
            json!({"key":key,"inspected":inspected,"integration_id":integration_id,"candidate_id":review.candidate,"historical_reviewer":review.reviewer,"changes":projected,"changes_truncated":truncated,"original_changes_url":original_url,"evidence":[{"id":review.evidence,"command":evidence.actual_context.commands.iter().map(|v|v.join(" ")).collect::<Vec<_>>().join("\n"),"outcome":alt_json::to_string(&evidence.termination)?,"source":current.evidence.source_proof,"accepted":current.evidence.eligible,"reason":current.evidence.reasons.join(", ")}],"approved":current.approved,"eligible":current.eligible,"reason":current.reason}),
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
