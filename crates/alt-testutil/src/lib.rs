//! Internal test fixtures: builds real git repositories exercising every
//! object kind and tree-entry mode, and walks their objects.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use alt_git_codec::{LooseStore, ObjectId, RawObject};

mod apart;
pub use apart::{apart, empty_home, git_at, git_command};
mod idents;
pub use idents::{asked, commit_signed, ident_lines, tag_signed, written};

pub fn git(repo: &Path, args: &[&str]) -> String {
    let out = crate::git_command()
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=alt",
            "-c",
            "user.email=alt@test",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git must be runnable");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Two branches with a merge, an annotated tag, a gitlink, a symlink, an
/// executable, and awkward file names — all objects left loose (no gc).
///
/// The objects, the trees among them, are the same on every system. On
/// Windows the working tree and the configuration are not: `link` is a
/// plain file that holds `a.txt`, the file with quotes in its name is not
/// there (the index has it marked `skip-worktree`), `exec.sh` is a file
/// like the others, and the repository sets `core.filemode`,
/// `core.symlinks`, `core.autocrlf` and `core.protectNTFS` to `false`.
/// A test of what reads objects and trees uses this on every system; a
/// test that holds a working tree against the index does not get on
/// Windows the case it gets elsewhere, and builds its own.
pub fn make_repo(dir: &Path, object_format: &str) {
    make_repo_opts(dir, object_format, "files");
}

/// [`make_repo`] with an explicit ref storage format (`files`/`reftable`).
pub fn make_repo_opts(dir: &Path, object_format: &str, ref_format: &str) {
    let out = crate::git_command()
        .args(["init", "-q", "-b", "main"])
        .args(["--object-format", object_format])
        .args(["--ref-format", ref_format])
        .arg(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git init failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    stage_first_files(dir);
    git(dir, &["commit", "-q", "-m", "first"]);

    // Gitlink entry; the target id just has to be well-formed, so reuse HEAD.
    let head = git(dir, &["rev-parse", "HEAD"]);
    git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},submod", head.trim()),
        ],
    );
    git(dir, &["commit", "-q", "-m", "add gitlink"]);

    git(dir, &["checkout", "-q", "-b", "feat"]);
    fs::write(dir.join("f.txt"), "feature\n").unwrap();
    git(dir, &["add", "f.txt"]);
    git(dir, &["commit", "-q", "-m", "feat work"]);
    git(dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("a.txt"), "hello again\n").unwrap();
    let big: String = (0..201)
        .map(|i| format!("line {i} of some text\n"))
        .collect();
    fs::write(dir.join("big.txt"), &big).unwrap();
    git(dir, &["commit", "-q", "-am", "second"]);
    git(dir, &["merge", "-q", "--no-ff", "-m", "merge feat", "feat"]);

    git(
        dir,
        &["tag", "-a", "v0", "-m", "annotated tag\n\nwith body"],
    );
}

/// Writes and stages the files of the first commit.
fn stage_first_files(dir: &Path) {
    fs::write(dir.join("a.txt"), "hello world\n").unwrap();
    // large enough that repacking will delta its two versions
    let big: String = (0..200)
        .map(|i| format!("line {i} of some text\n"))
        .collect();
    fs::write(dir.join("big.txt"), &big).unwrap();
    fs::write(dir.join("b.bin"), [0u8, 159, 146, 150]).unwrap();
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/c.txt"), "nested\n").unwrap();
    fs::write(dir.join("exec.sh"), "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        fs::set_permissions(dir.join("exec.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("a.txt", dir.join("link")).unwrap();
        fs::write(dir.join("has \"quotes\".txt"), "q\n").unwrap();
        git(dir, &["add", "."]);
    }
    #[cfg(windows)]
    add_what_windows_cannot_hold(dir);
}

/// Stages what [`stage_first_files`] has written and, by the index alone, the three
/// entries a file system of Windows does not hold: an executable, a
/// symbolic link and a name with quotes in it. The tree is the one the
/// other systems make.
#[cfg(windows)]
fn add_what_windows_cannot_hold(dir: &Path) {
    for (key, value) in [
        // the index says what is executable and what is a link
        ("core.filemode", "false"),
        ("core.symlinks", "false"),
        // a file is added with the bytes it was written with
        ("core.autocrlf", "false"),
        // a name the file system refuses is kept in the index
        ("core.protectNTFS", "false"),
    ] {
        git(dir, &["config", key, value]);
    }
    // what a link holds is the path it points to
    fs::write(dir.join("link"), "a.txt").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["update-index", "--chmod=+x", "exec.sh"]);
    let link = git(dir, &["rev-parse", ":link"]);
    let as_link = format!("120000,{},link", link.trim());
    git(dir, &["update-index", "--cacheinfo", &as_link]);

    let quoted = "has \"quotes\".txt";
    fs::write(dir.join("quoted"), "q\n").unwrap();
    let blob = git(dir, &["hash-object", "-w", "quoted"]);
    fs::remove_file(dir.join("quoted")).unwrap();
    let as_file = format!("100644,{},{quoted}", blob.trim());
    git(dir, &["update-index", "--add", "--cacheinfo", &as_file]);
    // no file of the name is looked for, or made, in the working tree
    git(dir, &["update-index", "--skip-worktree", quoted]);
}

/// Repacks everything into a single packfile (deltas allowed) and drops the
/// loose copies; returns the `.git/objects/pack` directory.
pub fn pack_repo(dir: &Path) -> std::path::PathBuf {
    git(dir, &["repack", "-adq"]);
    dir.join(".git/objects/pack")
}

/// Calls `f` with every loose object in the repository; returns the count.
pub fn for_each_loose(repo: &Path, mut f: impl FnMut(ObjectId, RawObject)) -> usize {
    let objects = repo.join(".git/objects");
    let store = LooseStore::new(&objects);
    let mut count = 0;
    for entry in fs::read_dir(&objects).unwrap() {
        let entry = entry.unwrap();
        let fanout = entry.file_name().into_string().unwrap();
        if fanout.len() != 2 {
            continue; // info/, pack/
        }
        for obj in fs::read_dir(entry.path()).unwrap() {
            let rest = obj.unwrap().file_name().into_string().unwrap();
            let oid = ObjectId::from_hex(format!("{fanout}{rest}").as_bytes()).unwrap();
            f(oid, store.read(&oid).unwrap());
            count += 1;
        }
    }
    count
}
