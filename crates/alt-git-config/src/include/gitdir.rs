//! The `gitdir:` condition of an `includeIf`: a pattern held against the
//! path of the git directory.

use std::path::Path;

use super::IncludeContext;
use crate::wildmatch::wildmatch;

/// Whether the git directory of `ctx` is one the pattern of a `gitdir:`
/// condition is for.
pub(super) fn matches(pattern: &[u8], ctx: &IncludeContext, case_insensitive: bool) -> bool {
    let Some(git_dir) = &ctx.git_dir else {
        return false;
    };
    let mut pat = pattern.to_vec();
    if let Some(rest) = pat.strip_prefix(b"~/") {
        let Some(home) = &ctx.home else { return false };
        let mut p = spelled(home).into_owned();
        p.push(b'/');
        p.extend_from_slice(rest);
        pat = p;
    }
    // `./` is relative to the including file — git resolves it against the
    // config file's directory; only repo-local config is read, where the only
    // sensible anchor is the git dir's parent. Revisit with global config.
    if !(absolute(&pat) || pat.starts_with(b"**") || pat.starts_with(b"./")) {
        let mut p = b"**/".to_vec();
        p.extend_from_slice(&pat);
        pat = p;
    }
    if pat.ends_with(b"/") {
        pat.extend_from_slice(b"**");
    }
    wildmatch(&pat, &spelled(git_dir), case_insensitive)
}

/// Whether a pattern begins at the root: with `/`, and on Windows with
/// the letter of a drive as well.
fn absolute(pattern: &[u8]) -> bool {
    let drive = matches!(pattern, [letter, b':', ..] if letter.is_ascii_alphabetic());
    pattern.starts_with(b"/") || cfg!(windows) && drive
}

/// A path as git writes it to hold a pattern against it. On Windows that
/// is with `/` between its names and without what has a path taken to the
/// letter: `C:/work/.git` for `\\?\C:\work\.git`.
fn spelled(path: &Path) -> std::borrow::Cow<'_, [u8]> {
    let bytes = path.as_os_str().as_encoded_bytes();
    #[cfg(windows)]
    {
        let bytes = match bytes.strip_prefix(br"\\?\UNC\") {
            Some(share) => [b"//", share].concat(),
            None => bytes.strip_prefix(br"\\?\").unwrap_or(bytes).to_vec(),
        };
        let slashed = bytes.into_iter().map(|byte| match byte {
            b'\\' => b'/',
            byte => byte,
        });
        std::borrow::Cow::Owned(slashed.collect())
    }
    #[cfg(unix)]
    std::borrow::Cow::Borrowed(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::condition_holds;
    use super::*;

    fn ctx(git_dir: &str, branch: &str) -> IncludeContext {
        IncludeContext {
            git_dir: Some(git_dir.into()),
            branch: Some(branch.into()),
            home: Some("/home/u".into()),
        }
    }

    #[test]
    fn a_condition_on_the_git_directory_holds_where_git_has_it_hold() {
        let c = ctx("/work/proj/.git", "main");
        assert!(condition_holds(b"gitdir:/work/proj/.git".into(), &c));
        assert!(condition_holds(b"gitdir:proj/.git".into(), &c)); // **/ prepended
        assert!(condition_holds(b"gitdir:/work/".into(), &c)); // ** appended
        assert!(condition_holds(b"gitdir:**/proj/**".into(), &c));
        assert!(!condition_holds(b"gitdir:/other/".into(), &c));
        assert!(!condition_holds(b"gitdir:/WORK/".into(), &c));
        assert!(condition_holds(b"gitdir/i:/WORK/".into(), &c));
    }

    #[cfg(windows)]
    #[test]
    fn a_git_directory_of_windows_is_matched_as_git_spells_it() {
        for written in [r"C:\work\proj\.git", r"\\?\C:\work\proj\.git"] {
            let mut c = ctx(written, "main");
            c.home = Some(r"C:\work".into());
            assert!(condition_holds(b"gitdir:C:/work/proj/.git".into(), &c));
            assert!(condition_holds(b"gitdir:C:/work/".into(), &c));
            assert!(condition_holds(b"gitdir:proj/.git".into(), &c));
            assert!(condition_holds(b"gitdir:**/proj/**".into(), &c));
            assert!(condition_holds(b"gitdir:~/proj/".into(), &c));
            assert!(!condition_holds(b"gitdir:D:/work/".into(), &c));
            assert!(!condition_holds(b"gitdir:/work/".into(), &c));
            assert!(!condition_holds(b"gitdir:c:/WORK/".into(), &c));
            assert!(condition_holds(b"gitdir/i:c:/WORK/".into(), &c));
        }
        let share = ctx(r"\\?\UNC\server\share\proj\.git", "main");
        assert!(condition_holds(b"gitdir://server/share/".into(), &share));
    }
}
