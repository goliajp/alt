//! The steps of a random run: changes to the files, and commands.

use std::path::PathBuf;

use super::held::check;
use super::{BODIES, BRANCHES, NAMES, write_bulk};
use crate::scan_daemon::{output, run, write};
use crate::written_unstaged::listed;

pub(super) struct Rng(pub(super) u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn of<'a>(&mut self, among: &[&'a str]) -> &'a str {
        among[self.below(among.len())]
    }
}

/// What a run has made so far, and where.
pub(super) struct Run {
    root: PathBuf,
    scratch: PathBuf,
    daemon: bool,
    /// the features started and not finished
    features: Vec<String>,
    workspaces: usize,
}

impl Run {
    pub(super) fn new(root: PathBuf, scratch: PathBuf, daemon: bool) -> Run {
        Run {
            root,
            scratch,
            daemon,
            features: Vec::new(),
            workspaces: 0,
        }
    }

    pub(super) fn check(&self, at: &str) {
        let index = self.root.join(".alt/index");
        check(&self.root, &index, &self.scratch, self.daemon, at);
    }

    /// A change to the files that is no command.
    fn edit(&self, rng: &mut Rng, kind: usize) -> String {
        let (root, name) = (&self.root, rng.of(&NAMES));
        match kind {
            0..=5 => {
                let body = rng.of(&BODIES);
                let _ = std::fs::remove_file(root.join(name));
                write(root, name, body);
                format!("write {name} {body:?}")
            }
            6 => {
                let _ = std::fs::remove_file(root.join(name));
                format!("remove {name}")
            }
            7 | 8 => {
                let body = rng.of(&BODIES);
                write_bulk(root, body);
                format!("write bulk {body:?}")
            }
            9 => {
                let to = rng.of(&["a", "b", "nowhere", "sub"]);
                let _ = std::fs::remove_file(root.join(name));
                let linked = std::os::unix::fs::symlink(to, root.join(name));
                format!("link {name} -> {to}: {}", linked.is_ok())
            }
            _ => {
                use std::os::unix::fs::PermissionsExt;
                let Ok(meta) = root.join(name).metadata() else {
                    return format!("no {name} to change the mode of");
                };
                let mode = meta.permissions().mode() ^ 0o111;
                let set = std::fs::Permissions::from_mode(mode);
                let _ = std::fs::set_permissions(root.join(name), set);
                format!("chmod {mode:o} {name}")
            }
        }
    }

    /// Another workspace, on a branch of its own at the current commit:
    /// what `status` says in its tree is as exact, there and here.
    fn workspace(&mut self, rng: &mut Rng, at: &str) -> String {
        self.workspaces += 1;
        let name = format!("w{}", self.workspaces);
        let tree = self.scratch.join(&name);
        let added = ["workspace", "add", &name, tree.to_str().unwrap()];
        if !output(&self.root, &added, self.daemon).status.success() {
            return format!("{added:?} refused");
        }
        let index = self.root.join(".alt/workspaces").join(&name).join("index");
        let check = |after: &str| {
            let at = format!("in workspace {name} after {after}, {at}");
            check(&tree, &index, &self.scratch, self.daemon, &at);
        };
        check("its checkout");
        write(&tree, rng.of(&NAMES), rng.of(&BODIES));
        write_bulk(&tree, rng.of(&BODIES));
        check("edits");
        let stashed = output(&tree, &["stash"], self.daemon).status.success();
        check("stash");
        let popped = output(&tree, &["stash", "pop"], self.daemon)
            .status
            .success();
        check("stash pop");
        format!("{added:?}, stash {stashed}, pop {popped}")
    }

    /// One command, or one change to the files, chosen by `rng`.
    pub(super) fn step(&mut self, rng: &mut Rng, n: usize, at: &str) -> String {
        let name = rng.of(&NAMES);
        let other = rng.of(&["a", "moved/m", "sub/k", "sub"]);
        let branch = rng.of(&BRANCHES);
        let fresh = format!("topic{n}");
        let feature = format!("f{n}");
        let open = self.features.last().cloned().unwrap_or_default();
        if let Some(said) = self.end_what_stopped(rng) {
            return said;
        }
        let kind = rng.below(64);
        // a merge and its like are refused over changes: mostly they
        // find none
        let committed = matches!(kind, 28..=41 | 60..) && rng.below(4) > 0;
        if committed {
            self.alt(&["add", "-A"]);
            self.alt(&["commit", "-m", "before"]);
        }
        let args: Vec<&str> = match kind {
            kind @ 0..=10 => return self.edit(rng, kind),
            11 => return self.workspace(rng, at),
            12 => vec!["add", "-A"],
            13 => vec!["add", "--", name],
            14 | 15 => vec!["commit", "-m", "step"],
            16 => {
                self.alt(&["add", "-u"]);
                vec!["commit", "-m", "all tracked"]
            }
            17 => vec!["commit", "--amend", "-m", "amended"],
            18 => vec!["stash"],
            19 => vec!["stash", "-u"],
            20 => vec!["stash", "push", "--", name],
            21 | 22 => vec!["stash", "pop"],
            23 => vec!["stash", "apply"],
            24 => vec!["stash", "pop", "--index"],
            25 | 26 => vec!["switch", branch],
            27 => vec!["switch", "-c", &fresh],
            28 | 29 => vec!["merge", branch],
            30 | 31 => vec!["merge", "--abort"],
            32 | 33 => vec!["cherry-pick", branch],
            34 => vec!["cherry-pick", "--abort"],
            35 => vec!["cherry-pick", "--continue"],
            36 => vec![
                "revert",
                rng.of(&["HEAD", "HEAD~1", "HEAD~2", "side", "other"]),
            ],
            37 => vec!["revert", "--abort"],
            38 | 39 => vec!["rebase", branch],
            40 => vec!["rebase", "--abort"],
            41 => vec!["rebase", "--continue"],
            42 => vec!["reset", "--hard"],
            43 => vec!["reset", "--hard", "HEAD~1"],
            44 => vec!["reset"],
            45 => vec!["reset", "--soft", "HEAD~1"],
            46 => vec!["restore", "--", name],
            47 => vec!["restore", "--staged", "--", name],
            48 => vec!["restore", "--source", branch, "--", name],
            49 => vec!["restore", "--source", branch, "--staged", "--worktree", "."],
            50 => vec!["restore", "--source", branch, "--", "."],
            51 => vec!["checkout", branch, "--", name],
            52 => vec!["restore", "--source", branch, "--", "bulk"],
            53..=55 => vec!["undo"],
            56 => vec!["rm", "--", name],
            57 => vec!["rm", "--cached", "--", name],
            58 | 59 => vec!["mv", name, other],
            60 | 61 => vec!["flow", "feature", "start", &feature],
            _ => vec!["flow", "feature", "finish", &open],
        };
        let code = self.alt(&args);
        if args.starts_with(&["reset", "--hard"]) && code == Some(0) {
            self.all_as_checked_out(at);
        }
        match (args.starts_with(&["flow", "feature", "start"]), code) {
            (true, Some(0)) => self.features.push(feature.clone()),
            (false, Some(0)) if args[0] == "flow" => drop(self.features.pop()),
            _ => {}
        }
        format!(
            "{}{args:?} -> {code:?}",
            if committed { "commit all, " } else { "" }
        )
    }

    /// After a hard reset every file is the one a checkout of its entry
    /// makes, whatever attribute file the reset changed: none is listed
    /// but one stored with CRLF, which a path that is text is not
    /// stored as again.
    fn all_as_checked_out(&self, at: &str) {
        let json = run(&self.root, &["status", "--json"], self.daemon);
        for path in listed(&json, "unstaged") {
            let named = format!("HEAD:{path}");
            let blob = output(&self.root, &["cat-file", "-p", &named], false).stdout;
            let crlf = blob.windows(2).any(|pair| pair == b"\r\n");
            assert!(crlf, "{path} is listed after a hard reset, {at}\n{json}");
        }
    }

    fn alt(&self, args: &[&str]) -> Option<i32> {
        output(&self.root, args, self.daemon).status.code()
    }

    /// Half of the time while a merge, pick, revert or rebase is
    /// stopped: gives it up, or stages what is there and goes on.
    fn end_what_stopped(&self, rng: &mut Rng) -> Option<String> {
        let json = run(&self.root, &["status", "--json"], self.daemon);
        let from = json.find("\"operation\":{\"kind\":\"")? + 21;
        let kind = &json[from..from + json[from..].find('"')?];
        let ended = match (rng.below(4), kind) {
            (0, _) => vec![kind, "--abort"],
            (1, "merge") => vec!["commit", "-m", "merged"],
            (1, _) => vec![kind, "--continue"],
            _ => return None,
        };
        if ended[0] != kind || ended[1] == "--continue" {
            self.alt(&["add", "-A"]);
        }
        Some(format!("add all, {ended:?} -> {:?}", self.alt(&ended)))
    }
}
