//! The publication of a push: its refs and the segment of its objects.

use super::opened::{opened_or, unread};
use super::*;

impl Store {
    /// The live segments of `repository` as they are now, with their ids: what a
    /// push is verified behind anew whose publication found them moved. Where a
    /// merge retired some of them between the list being read and the files
    /// being opened, and their time on disk ran out, the list read once more
    /// has none of them; one that is not opened then is live and not given
    /// back ([`SEGMENTS_UNREAD`](super::SEGMENTS_UNREAD)).
    pub fn segments_now(&mut self, repository: &str) -> Result<(Vec<String>, SegmentSet)> {
        let mut read_again = false;
        loop {
            let mut tx = self.client.transaction()?;
            let live = Self::live_segment_ids(&mut tx, repository)?;
            tx.commit()?;
            self.pack_directory(repository)?;
            let client = &mut self.client;
            let behind = opened_or(self.bytes.root(), repository, &live, &mut |id| {
                Ok(client.query_one(INLINE, &[&repository, &id])?.get(0))
            })?;
            match behind {
                Ok(segments) => {
                    return Ok((live.into_iter().map(|(id, _)| id).collect(), segments));
                }
                Err(_) if !read_again => read_again = true,
                Err(unopened) => return Err(unread(repository, unopened)),
            }
        }
    }

    /// Publishes ref updates, and the segment that carries their new objects, in one
    /// transaction. The segment file must already be durable under its final name.
    ///
    /// The segment was verified behind the live segments `behind`: the depth of
    /// its deltas and whether it brings an object again are told of those. With
    /// the row of the repository locked the live segments are held against them,
    /// and where a push or a merge was published meanwhile nothing is published
    /// ([`crate::SEGMENTS_MOVED`]): the caller verifies the pack behind the
    /// segments as they are now. The file of the segment is looked for under
    /// that lock too, which a sweep holds while it removes files no row knows.
    /// The refs the push was `read` with are held against them as they are
    /// then ([`REFS_MOVED`](super::REFS_MOVED)).
    pub fn pack_publish(
        &mut self,
        credential: &Credential,
        publication: &Publication,
        graph: &SegmentGraph<'_>,
        segment: Option<NewSegment<'_>>,
        (behind, read, leans): (&[String], &crate::Refs, &super::Leans),
    ) -> Result<Receipt> {
        let repository = &publication.key.scope.repository_instance_id;
        super::still_led::push_verified(self.bytes.root());
        let updated = super::still_led::updated(publication);
        let led = self.led_now(repository, &updated, (read, leans), Some(graph.set))?;
        super::still_led::push_found(self.bytes.root());
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let current = snapshot(&mut tx, &self.spec, repository)?;
        let live = Self::live_segment_ids(&mut tx, repository)?;
        if !live.iter().map(|(id, _)| id).eq(behind) {
            return Err(Error::Precondition(crate::SEGMENTS_MOVED));
        }
        led.holds(&current, graph.set, self.limits.walk_steps)?;
        let held = (tx, &current, self.bytes.root());
        published(
            held,
            &self.spec,
            &self.signing_key,
            self.limits,
            credential,
            publication,
            graph,
            segment,
        )
    }

    /// [`Self::pack_publish`] behind whatever segments are live once the row of
    /// the repository is locked: `made` is given them with their ids, and gives
    /// what is published behind them, the segments with the new one among them
    /// and that one. No push and no merge is published while it does: what it
    /// does is to be short. This is how a push is published that found the
    /// segments moved time after time. `updated` are the refs the publication
    /// `made` gives updates and what each names after, as
    /// [`super::still_led::updated`] has them: what the push may have lost is
    /// found with them before the row is held.
    pub fn pack_publish_held(
        &mut self,
        credential: &Credential,
        (repository, read, leans): (&str, &crate::Refs, &super::Leans),
        updated: &[(&str, Option<ObjectId>)],
        made: &mut dyn FnMut(&[String], &SegmentSet) -> Result<HeldPublication>,
    ) -> Result<Receipt> {
        let led = self.led_now(repository, updated, (read, leans), None)?;
        super::still_led::push_found(self.bytes.root());
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let current = snapshot(&mut tx, &self.spec, repository)?;
        let live = Self::live_segment_ids(&mut tx, repository)?;
        let root = self.bytes.root();
        // the list is as it is with the row held: no merge retires a segment of it
        let behind = opened_or(root, repository, &live, &mut |id| {
            Ok(tx.query_one(INLINE, &[&repository, &id])?.get(0))
        })?
        .map_err(|unopened| unread(repository, unopened))?;
        let ids: Vec<String> = live.into_iter().map(|(id, _)| id).collect();
        let (publication, set, segment) = made(&ids, &behind)?;
        if publication.key.scope.repository_instance_id != repository {
            return Err(Error::Unauthorized);
        }
        led.holds(&current, &set, self.limits.walk_steps)?;
        let graph = SegmentGraph {
            set: &set,
            limits: self.limits.into(),
        };
        let segment = segment.as_ref().map(|segment| NewSegment {
            id: &segment.id,
            objects: segment.objects,
            bytes: segment.bytes,
            flags: segment.flags,
            inline: segment.inline.as_deref(),
        });
        let held = (tx, &current, root);
        published(
            held,
            &self.spec,
            &self.signing_key,
            self.limits,
            credential,
            &publication,
            &graph,
            segment,
        )
    }
}

impl Store {
    /// What the refs `read` lead to now as far as a push of `updated` is
    /// concerned (see [`super::still_led::found`]), found before the row of
    /// `repository` is held: in `set` where no ref moved, and in the live
    /// segments as they are now where one did, or where no set is given. The
    /// refs are read before the segments: the segments hold what they name.
    fn led_now(
        &mut self,
        repository: &str,
        updated: &[(&str, Option<ObjectId>)],
        (read, leans): (&crate::Refs, &super::Leans),
        set: Option<&SegmentSet>,
    ) -> Result<super::still_led::Led> {
        let refs = self
            .client
            .query_one(crate::refs::REFS_TEXT, &[&repository])?;
        let refs = crate::refs::map(refs.get::<_, Option<&str>>(0))?;
        let moved = read.iter().any(|(name, old)| refs.get(name) != Some(&old));
        let fresh;
        let set = match (set, moved) {
            (Some(set), false) => set,
            _ => {
                fresh = self.segments_now(repository)?.1;
                &fresh
            }
        };
        super::still_led::found(&refs, updated, (read, leans), set)
    }
}

/// What a push is refused with where the file of the segment it wrote is not
/// there when its publication comes to it: nothing is published, whoever runs
/// the server was told, and the same push writes the file anew.
pub const SEGMENT_GONE: &str = "pack segment file is gone";

/// What [`Store::pack_publish_held`] is given to publish: the publication, the
/// segments with the new one among them, and that one.
pub type HeldPublication = (Publication, SegmentSet, Option<HeldSegment>);

/// A segment as [`Store::pack_publish_held`] is given it.
pub struct HeldSegment {
    pub id: String,
    pub objects: u64,
    pub bytes: u64,
    pub flags: u32,
    pub inline: Option<Vec<u8>>,
}

/// The rest of the publication of a push, in the transaction that holds the row
/// of its repository, which is `current`.
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of a store, apart for the transaction that borrows one of them"
)]
fn published(
    (mut tx, current, root): (
        crate::database::Transaction<'_>,
        &alt_repository_service::RepositorySnapshot,
        &std::path::Path,
    ),
    spec: &crate::InstanceSpec,
    signing_key: &alt_crypto::ed25519::SigningKey,
    limits: alt_remote_protocol::Limits,
    credential: &Credential,
    publication: &Publication,
    graph: &SegmentGraph<'_>,
    segment: Option<NewSegment<'_>>,
) -> Result<Receipt> {
    let repository = &publication.key.scope.repository_instance_id;
    let auth = authorize_change(&mut tx, spec, credential, current)?;
    let time = now(&mut tx)?;
    let validated = validate_publication(publication, current, &auth, graph, limits, time)?;
    let rules = crate::commit_rules::Rules::of(&current.policies, &publication.refs);
    // the segment of the push is the last of those it is published with
    if let (true, Some(_), Some(new)) = (rules.any(), &segment, graph.set.segments().last()) {
        let brought = crate::commit_rules::brought(graph.set, new)?;
        crate::commit_rules::held(&mut tx, rules, &auth.actor_id, &brought)?;
    }
    crate::publication::replace_refs(&mut tx, repository, &validated.updates)?;
    let unreachable = publication
        .refs
        .iter()
        .any(|update| update.force || update.new.is_none());
    let sequence = unsigned(
            tx.query_one(
                "UPDATE alt_repositories SET transaction_sequence=transaction_sequence+1,pack_unreachable=pack_unreachable OR $2 WHERE id=$1 RETURNING transaction_sequence",
                &[repository, &unreachable],
            )?
            .get(0),
        )?;
    if let Some(segment) = &segment {
        if !segment_file(root, repository, segment.id)?.is_file() {
            alt_server_telemetry::segment_gone(repository, segment.id);
            return Err(Error::Integrity(SEGMENT_GONE));
        }
        if tx.execute(
                "UPDATE alt_repositories SET stored_bytes=stored_bytes+$2 WHERE id=$1 AND $2<=quota_bytes-stored_bytes-reserved_bytes-link_bytes",
                &[repository, &integer(segment.bytes)?],
            )? != 1
            {
                return Err(Error::Limit("repository quota"));
            }
        insert_segment(&mut tx, repository, sequence, segment)?;
    }
    let body = ReceiptBody {
        publication: publication.clone(),
        request_digest: validated.digest.clone(),
        transaction_sequence: sequence,
        policy_version: validated.policy_version,
        committed_at_unix_ms: now(&mut tx)?,
    };
    let signature = signing_key.sign(&body.signing_bytes_of_validated()?);
    let receipt = Receipt {
        body,
        signing_key_id: alt_hash::blake3::hash(signing_key.verifying_key().as_bytes())
            .to_hex()
            .to_string(),
        signature: signature
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    };
    let documents = crate::committed::committed_documents(&receipt)?;
    crate::committed::record_committed(&mut tx, repository, sequence, &auth.actor_id, &documents)?;
    tx.execute(
            "INSERT INTO alt_requests(repository,epoch,actor_id,request_id,digest,publication,manifest,state,result,expires_at,reserved_bytes,settled_at) VALUES($1,$2,$3,$4,$5,$6,$7,'committed',$8,0,0,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
            &[
                repository,
                &integer(publication.key.scope.recovery_epoch)?,
                &publication.key.actor_id,
                &publication.key.request_id,
                &validated.digest,
                &JsonText(&alt_json::to_vec(publication)?),
                &JsonText(&alt_json::to_vec(&alt_json::json!({"pack_segment": segment.as_ref().map(|segment| segment.id)}))?),
                &JsonText(&documents.result),
            ],
        )?;
    // lock waits can outlive a lease checked on entry
    credential_row(&mut tx, spec, credential)?;
    crate::cloud_quota::check_publication(&mut tx, spec)?;
    tx.commit().map_err(|_| Error::OutcomeUnknown)?;
    Ok(receipt)
}
