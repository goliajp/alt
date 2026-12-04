//! Running an operator command with something on its standard input, and what one that failed said.
use super::*;

impl OperatorDb {
    /// The configuration names an email key from now on, and the path of it:
    /// the file is made by whoever has the instance digest addresses.
    pub(in crate::database::operator) fn names_email_key(&self) -> String {
        let mut config: alt_json::Value =
            alt_json::from_slice(&std::fs::read(&self.config).unwrap()).unwrap();
        let file = self.path("email.key");
        config["email_key_file"] = alt_json::json!(file);
        std::fs::write(&self.config, alt_json::to_vec(&config).unwrap()).unwrap();
        file
    }
    /// the outcome of the command with `input` as its standard input
    pub(in crate::database::operator) fn run_given(&self, args: &[&str], input: &str) -> Output {
        use std::io::Write;
        let mut command = self.command();
        command.args(args).stdin(alt_os::process::Stdio::piped());
        command.stdout(alt_os::process::Stdio::piped());
        command.stderr(alt_os::process::Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }
    /// what the command says where it succeeds, given `input` as its standard input
    pub(in crate::database::operator) fn ok_given(
        &self,
        args: &[&str],
        input: &str,
    ) -> alt_json::Value {
        let result = self.run_given(args, input);
        let said = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{args:?}: {said}");
        alt_json::from_slice(&result.stdout).unwrap()
    }
}

/// what a command that failed said
pub(super) fn failure(done: &Output) -> String {
    assert!(
        !done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stdout)
    );
    String::from_utf8_lossy(&done.stderr).into_owned()
}
