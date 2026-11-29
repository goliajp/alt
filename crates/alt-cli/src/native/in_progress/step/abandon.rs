//! A step that was cut short and cannot be brought to an end, given up.
//!
//! The step is taken back as a whole, by one more record of the step
//! itself: the refs it moved are moved back and each file it wrote is put
//! as the step found it, together with the state files. A checkout the
//! step left unfinished is closed by that record and not gone on with.
//! From there the step is brought to an end as any other is, so that one
//! killed while it is given up ends the same way; the record that closes
//! it tells of no change, and an undo passes it over.

use std::collections::{BTreeMap, HashSet};

use super::super::super::checkout_files::names_control_directory;
use super::super::super::checkout_recovery::{CheckoutIntent, FileChange, FileState};
use super::super::super::notes::notes_moved;
use super::super::super::recovery::{canonical_index, encode, hash};
use super::super::super::*;
use super::mark::{StateText, StepMark};
use super::recover::Told;
use super::{STEP_MARK, net_refs, read};

mod lone;

/// A path as the step found it, and every state the step recorded there.
type Recorded<'a> = (&'a Option<FileState>, Vec<&'a Option<FileState>>);

fn refusal(why: impl Into<String>) -> Box<dyn std::error::Error> {
    crate::machine::Failure::refusal("precondition_failed", why).into()
}

/// What was changed since the step `begun` began was cut short is in the
/// way of giving it up, and how it is given up all the same.
fn changed(what: &str, begun: OpId) -> Box<dyn std::error::Error> {
    refusal(format!(
        "{what} was changed after the operation was interrupted; `alt operation abandon {begun} \
         --keep-changes` gives the operation up and leaves it as it is"
    ))
}

/// Refuses where a file among `kept`, left as it is, is where the step
/// found a directory, and one of `files` puts a file of that directory
/// back: nothing is written yet.
fn kept_out_of_the_way(files: &[FileChange], kept: &[String]) -> Res<()> {
    for change in files.iter().filter(|change| change.after.is_some()) {
        let within = |kept: &&String| {
            let at = kept.len();
            change.path.starts_with(kept.as_bytes()) && change.path.get(at) == Some(&b'/')
        };
        if let Some(kept) = kept.iter().find(within) {
            let path = BString::from(change.path.clone());
            return Err(refusal(format!(
                "'{kept}' was changed after the operation was interrupted, and left as it is \
                 it is in the way of '{path}', which the operation found there: move '{kept}' \
                 aside and give the operation up again"
            )));
        }
    }
    Ok(())
}

/// Each path the checkouts `told` of wrote, as the first of them found it
/// and with every state they recorded there.
fn recorded(told: &Told) -> BTreeMap<&[u8], Recorded<'_>> {
    let mut known: BTreeMap<&[u8], Recorded> = BTreeMap::new();
    for change in told.checkouts.iter().flat_map(|c| &c.files) {
        let path = known
            .entry(&change.path)
            .or_insert((&change.before, Vec::new()));
        path.1.extend([&change.before, &change.after]);
    }
    known
}

impl NativeRepo<'_> {
    /// Each file the step wrote, from what is there now to what the step
    /// found. A file that is none of the states the step recorded was
    /// changed since: the step is not given up over it unless asked to
    /// `keep` it, and then it is left as it is. The files kept so, by name.
    fn files_back(
        &self,
        told: &Told,
        begun: OpId,
        keep: bool,
    ) -> Res<(Vec<FileChange>, Vec<String>)> {
        let known = recorded(told);
        let paths: HashSet<&[u8]> = known.keys().copied().collect();
        let (mut files, mut kept) = (Vec::new(), Vec::new());
        for (path, (found, states)) in &known {
            let named = BString::from(path.to_vec());
            // no checkout writes in the control directory of a repository
            if path.split(|b| *b == b'/').any(names_control_directory) {
                continue;
            }
            // a file that came where a directory above the path was stands
            // for all that was beneath it
            if let Err(above) = self.steps_above(path)?
                && !paths.contains(above.as_slice())
            {
                if !keep {
                    return Err(changed(&format!("'{above}'"), begun));
                }
                kept.push(above.to_string());
                continue;
            }
            let gitlink = states
                .iter()
                .any(|s| s.as_ref().is_some_and(|s| s.mode == 0o160000));
            let now = self.observed(&named, false, gitlink, &|p| paths.contains(p))?;
            // nothing is lost where a file is gone
            if now.is_some() && !states.contains(&&now) {
                if !keep {
                    return Err(changed(&format!("'{named}'"), begun));
                }
                kept.push(named.to_string());
                continue;
            }
            if now != **found {
                files.push(FileChange {
                    path: path.to_vec(),
                    before: now,
                    after: (*found).clone(),
                });
            }
        }
        kept_out_of_the_way(&files, &kept)?;
        Ok((files, kept))
    }

    /// Removes the directories that were made for the paths the checkouts
    /// `told` of brought and that hold nothing now that those are taken
    /// back, as a checkout does that removes a file: one that was there
    /// before and held nothing goes with them.
    fn leave_no_directory(&self, told: &Told) -> Res<()> {
        let brought = told.checkouts.iter().flat_map(|c| &c.files);
        for change in brought.filter(|change| change.before.is_none()) {
            if change
                .path
                .split(|b| *b == b'/')
                .any(names_control_directory)
            {
                continue;
            }
            // only directories of the working tree itself: what a symlink
            // above the path leads to is none of the checkout's
            if self.steps_above(&change.path)? != Ok(true) {
                continue;
            }
            let at = self.abs(&BString::from(change.path.clone()))?;
            self.prune_empty_dirs(at.parent());
        }
        Ok(())
    }

    /// The checkout that puts each file the step wrote, and the index, as
    /// the step found them, from what is there now, none where they are
    /// so already; and what is left as it
    /// is because asked to `keep` it: a file that was changed since, and an
    /// index that is neither as the step found it nor as it left it.
    fn checkout_back(
        &self,
        told: &Told,
        begun: OpId,
        keep: bool,
    ) -> Res<(Option<CheckoutIntent>, Vec<String>)> {
        let Some(first) = told.checkouts.first() else {
            return Ok((None, Vec::new()));
        };
        let (files, mut kept) = self.files_back(told, begun, keep)?;
        let index = canonical_index(self.index()?, self.store.algo()?);
        let now = hash(&index);
        let recorded = |c: &CheckoutIntent| c.index_before == now || c.index_after == now;
        // a giving up cut short before is from an index of any kind
        let own = &told.checkouts[..told.own.unwrap_or(told.checkouts.len())];
        let index_after = match own.iter().any(recorded) {
            true => first.index_before.clone(),
            false if keep => {
                kept.push("the index".to_owned());
                self.snapshot(&index)?
            }
            false => return Err(changed("the index", begun)),
        };
        let back = CheckoutIntent {
            version: 1,
            workspace: first.workspace.clone(),
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
            index_before: now,
            index_after,
            files,
        };
        // where all is as the step found it there is no checkout to make:
        // the mark that gives the step up says all there is to say
        if back.files.is_empty() && back.index_before == back.index_after {
            return Ok((None, kept));
        }
        self.ensure_directories_replaceable(&back)?;
        Ok((Some(back), kept))
    }

    /// The ref changes that take back what the step moved; of the notes
    /// ref, only the notes of the commits it made.
    fn refs_back(&mut self, told: &Told) -> Res<Vec<RefChange>> {
        let mut back = Vec::new();
        for moved in net_refs(&told.refs) {
            let change = RefChange {
                old: read(&moved.new)?,
                new: read(&moved.old)?,
                name: moved.name,
            };
            if self.store.refs.get(&change.name) != change.old.as_ref() {
                let why = format!("{} was moved since the operation moved it", change.name);
                return Err(refusal(why));
            }
            back.push(change);
        }
        self.ensure_no_force(&back)?;
        back.extend(self.notes_back(&told.refs)?);
        self.ensure_no_force(&back)?;
        Ok(back)
    }

    /// Writes that the step `begun` began is given up, and with that the
    /// `refs` moved back and the `checkout` that puts its files back. The
    /// state files are as the step found them with the record that takes
    /// the rest back, or at once where there is nothing else.
    fn give_up(
        &mut self,
        begun: &alt_oplog::Op,
        mark: &StepMark,
        told: &Told,
        checkout: Option<CheckoutIntent>,
    ) -> Res<()> {
        let mut refs = self.refs_back(told)?;
        let said = StepMark {
            version: 1,
            workspace: mark.workspace.clone(),
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
            begin: Some(begun.id.to_string()),
            inverse_of: None,
            before: Vec::new(),
            state: mark.before.clone(),
            with_effect: checkout.is_some() || !refs.is_empty(),
            gives_up: true,
        };
        let actor = self.id.actor("recover");
        let payload = encode(STEP_MARK, &said)?;
        self.store.refs.record_op(&actor, now_ms(), &payload)?;
        if refs.is_empty() {
            if let Some(checkout) = &checkout {
                self.record_checkout("recover", checkout)?;
            }
            return Ok(());
        }
        self.checkout_intent = checkout;
        let effects = recovery::RefEffects::RefsOnly;
        // on top of the note another workspace put on the tip meanwhile
        let moved = loop {
            match self.commit_refs_gated("recover", &refs, None, effects) {
                Err(e) if notes_moved(&*e) => refs = self.refs_back(told)?,
                moved => break moved,
            }
        };
        self.checkout_intent = None;
        moved?;
        Ok(())
    }

    /// Gives up the step of this workspace that was cut short: the
    /// workspace is as before the command of that step. Refused, with
    /// nothing changed, where it is no longer as the step left it. The
    /// state files the step had made, none where there was no such step,
    /// and what was left as it is because asked to `keep` it.
    pub(in crate::native) fn abandon_open_step(
        &mut self,
        keep: bool,
    ) -> Res<(Vec<String>, Vec<String>)> {
        let Some((begun, mark, false)) = self.last_step_mark()? else {
            return Ok(Default::default());
        };
        let told = self.told_after(&begun, &mark)?;
        if told.foreign {
            let id = begun.id;
            let why = format!(
                "operation {id} was interrupted and another program has written since: it \
                 cannot be given up; see `alt status`, and close it with `alt operation \
                 recover {id}`"
            );
            return Err(refusal(why));
        }
        let (checkout, kept) = self.checkout_back(&told, begun.id, keep)?;
        let made = |file: &&StateText| {
            file.text.is_none() && told.state.get(&file.name).is_some_and(Option::is_some)
        };
        let made: Vec<String> = mark
            .before
            .iter()
            .filter(made)
            .map(|f| f.name.clone())
            .collect();
        self.give_up(&begun, &mark, &told, checkout)?;
        self.recover_open_step(false)?;
        self.leave_no_directory(&told)?;
        Ok((made, kept))
    }
}
