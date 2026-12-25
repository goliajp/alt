//! `alt bisect run`: a command judges each commit.

use super::super::*;
use super::Next;

impl NativeRepo<'_> {
    /// `alt bisect run <cmd> [<arg>...]`: let a command decide each step, with
    /// git's exit-code rules: 0 good, 125 skip, 1–127 bad, 128 or more stops.
    pub fn bisect_run(&mut self, cmd: &[String], out: &mut impl Write) -> Res<()> {
        let state = self
            .bisect_state()?
            .ok_or("bisect run: no bisect in progress; run `alt bisect start`")?;
        let missing = || {
            crate::machine::Failure::refusal(
                "precondition_failed",
                "bisect run: mark both a good and a bad commit before running a command",
            )
        };
        if state.bad.is_none() || state.good.is_empty() {
            return Err(missing().into());
        }
        let script = format!("{} \"$@\"", cmd[0]);
        loop {
            let at = self.bisect_checkout()?;
            writeln!(out, "running {}", cmd.join(" "))?;
            let output = alt_os::process::Command::new("sh")
                .arg("-c")
                .arg(&script)
                .arg(&cmd[0])
                .args(&cmd[1..])
                .current_dir(&self.root)
                .output()
                .map_err(|e| format!("bisect run: could not run '{}': {e}", cmd[0]))?;
            out.write_all(&output.stdout)?;
            crate::diagnostics::emit(&output.stderr)?;
            let status = output.status;
            let verdict = match status.code() {
                Some(0) => "good",
                Some(125) => "skip",
                Some(c) if (1..128).contains(&c) => "bad",
                _ => {
                    return Err(format!(
                        "bisect run: '{}' exited with {status} on {at}; stopping",
                        cmd.join(" ")
                    )
                    .into());
                }
            };
            match self.mark(verdict, &[], out)? {
                Next::Test(..) => continue,
                Next::Found(_) => return Ok(()),
                Next::Both(c) => {
                    return Err(format!("bisect run: {c} was both 'good' and 'bad'").into());
                }
                Next::OnlySkipped(_) => {
                    return Err(
                        "bisect run: cannot bisect more, only skipped commits are left".into(),
                    );
                }
                Next::Waiting => return Err(missing().into()),
            }
        }
    }
}
