//! What a bisection keeps between its commands: the verdicts given, in
//! a file beside the index, and the scratch ref HEAD is on.

use super::super::*;

/// What a bisect session knows so far.
#[derive(Default)]
pub(in crate::native) struct BisectState {
    /// The branch HEAD was on when the session started.
    pub(in crate::native) branch: String,
    pub(super) bad: Option<ObjectId>,
    pub(super) good: Vec<ObjectId>,
    pub(super) skip: Vec<ObjectId>,
}

impl NativeRepo<'_> {
    pub(super) fn bisect_ref(&self) -> String {
        format!("bisect/{}", self.workspace)
    }

    pub(super) fn bisect_head(&self) -> Res<ObjectId> {
        Ok(self
            .store
            .refs
            .resolve(&self.bisect_ref())?
            .ok_or("bisect: the scratch ref is missing")?)
    }

    pub(super) fn bisect_state_path(&self) -> PathBuf {
        self.index_path.with_file_name("BISECT_STATE")
    }

    pub(in crate::native) fn bisect_in_progress(&self) -> bool {
        self.bisect_state_path().exists()
    }

    pub(in crate::native) fn bisect_state(&self) -> Res<Option<BisectState>> {
        let text = match std::fs::read_to_string(self.bisect_state_path()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let corrupt = || "corrupt BISECT_STATE";
        let mut state = BisectState::default();
        for line in text.lines() {
            let (key, value) = line.split_once(' ').ok_or_else(corrupt)?;
            let oid = || value.parse::<ObjectId>().map_err(|_| corrupt());
            match key {
                "branch" => state.branch = value.to_owned(),
                "bad" => state.bad = Some(oid()?),
                "good" => state.good.push(oid()?),
                "skip" => state.skip.push(oid()?),
                _ => return Err(corrupt().into()),
            }
        }
        if state.branch.is_empty() {
            return Err(corrupt().into());
        }
        Ok(Some(state))
    }

    pub(super) fn save_bisect_state(&self, s: &BisectState) -> Res<()> {
        let mut text = format!("branch {}\n", s.branch);
        if let Some(b) = s.bad {
            text.push_str(&format!("bad {b}\n"));
        }
        for g in &s.good {
            text.push_str(&format!("good {g}\n"));
        }
        for k in &s.skip {
            text.push_str(&format!("skip {k}\n"));
        }
        crate::durable::write(self.bisect_state_path(), text)?;
        Ok(())
    }
}
