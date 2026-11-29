//! A `credential.helper` written for a test, and `alt` run with it.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

/// A `credential.helper` that knows `alice` and `bob` at one host, and keeps
/// what it is asked.
pub(crate) struct Helper {
    _dir: alt_os::temp::TempDir,
    script: PathBuf,
    asked: PathBuf,
}

impl Helper {
    /// The helper for `host`: asked for `alice` there it answers with her
    /// password, for `wrong` with one, for `shared` or for nobody with `bob`
    /// and his, and asked of another host or user it answers nothing.
    pub(crate) fn at(host: &str) -> Helper {
        let dir = alt_os::temp::tempdir().unwrap();
        let script = dir.path().join("helper.sh");
        let asked = dir.path().join("asked");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\n\
                 [ \"$1\" = get ] || exit 0\n\
                 asked=$(cat)\n\
                 printf '%s\\n\\n' \"$asked\" >> '{asked}'\n\
                 printf '%s\\n' \"$asked\" | grep -qxF 'host={host}' || exit 0\n\
                 case \"$asked\" in\n\
                 *username=alice*) echo password=tok-alice ;;\n\
                 *username=wrong*) echo password=tok-wrong ;;\n\
                 *username=shared*) echo username=bob; echo password=tok-bob ;;\n\
                 *username=*) ;;\n\
                 *) echo username=bob; echo password=tok-bob ;;\n\
                 esac\n",
                asked = asked.display(),
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        Helper {
            _dir: dir,
            script,
            asked,
        }
    }

    /// What the helper was asked so far, each request as git wrote it.
    pub(crate) fn asked(&self) -> String {
        match fs::read_to_string(&self.asked) {
            Ok(asked) => asked,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => panic!("{e}"),
        }
    }

    /// `alt` with this helper as git's only one, and nobody to prompt.
    pub(crate) fn alt(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
        crate::alt_command()
            .current_dir(dir)
            .env("ALT_NO_DAEMON", "1")
            .env("GIT_AUTHOR_NAME", "tester")
            .env("GIT_AUTHOR_EMAIL", "t@e")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "credential.helper")
            .env("GIT_CONFIG_VALUE_0", &self.script)
            .envs(env.iter().copied())
            .args(args)
            .output()
            .unwrap()
    }

    /// What `alt` with `args` prints, run in `dir` and to end well.
    pub(crate) fn said(&self, dir: &Path, args: &[&str]) -> String {
        let done = self.alt(dir, args, &[]);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{args:?}: {stderr}");
        String::from_utf8(done.stdout).unwrap()
    }

    /// The remotes a shell is offered in `dir` for `alt fetch <typed>`.
    pub(crate) fn offered(&self, dir: &Path, typed: &str) -> String {
        let asked = ["complete", "--shell", "zsh", "--current", "2", "--"];
        self.said(dir, &[&asked[..], &["alt", "fetch", typed]].concat())
    }
}

/// None of `parts` is in any of `shown`.
pub(crate) fn nowhere(parts: &[&str], shown: &[&str]) {
    for shown in shown {
        assert!(!parts.iter().any(|part| shown.contains(part)), "{shown}");
    }
}

/// Both streams of a command that was to fail.
pub(crate) fn failed(o: Output) -> String {
    assert!(
        !o.status.success(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
