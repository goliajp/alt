//! The two versions of a change as a review gives them whole.
use super::Room;

/// The two whole versions of a change of text, every line of the one after a
/// `-` and of the other after a `+`, each byte that is no UTF-8 written as
/// its mark, with those bytes by the line of the text and the place in it
/// each is at, as a hunk tells them; or why they are not given: one is no
/// text (`binary`), as the page of a commit holds a file to be, or there is
/// no room for what they are written in (`size`).
const HEAD: &str = "--- before (complete file)\n+++ after (complete file)\n";

/// What the two versions take of the room there is for them: no less than
/// what [`patch`] writes them and their marks in, and the same where no byte
/// of them is marked. Whether they are given and what is left once they are
/// both go by this.
fn written(before: Option<&[u8]>, after: Option<&[u8]>) -> usize {
    use crate::compared::marked_len;
    // a line is written after its sign and before its end
    let version = |version: &[u8]| {
        marked_len(version) + 2 * (1 + version.iter().filter(|b| **b == b'\n').count())
    };
    // the marks are told in a list, which is written in two bytes with none in it
    HEAD.len() + before.map_or(0, version) + after.map_or(0, version) + 2
}

pub(super) fn patch(
    (before, after): (Option<&[u8]>, Option<&[u8]>),
    room: &mut Room,
) -> std::result::Result<(String, Vec<[u64; 3]>), &'static str> {
    use crate::compared::{binary, marked};
    if [before, after].into_iter().flatten().any(binary) {
        return Err("binary");
    }
    let size = written(before, after);
    if size > room.versions {
        room.truncated = true;
        return Err("size");
    }
    room.versions -= size;
    let (mut patch, mut marks) = (String::with_capacity(size), Vec::new());
    patch.push_str(HEAD);
    let mut place = HEAD.lines().count() as u64;
    for (version, sign) in [(before, '-'), (after, '+')] {
        for line in version
            .iter()
            .flat_map(|bytes| bytes.split(|b| *b == b'\n'))
        {
            patch.push(sign);
            marked(line, &mut patch, 1, |at, byte| {
                marks.push([place, at, u64::from(byte)])
            });
            patch.push('\n');
            place += 1;
        }
    }
    Ok((patch, marks))
}
