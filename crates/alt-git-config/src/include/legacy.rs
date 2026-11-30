//! The name of a file as Git for Windows makes one of the bytes a config
//! file spells: UTF-8 where they are UTF-8, and where they are not, what
//! lets a file written in a legacy encoding name the files it named.

/// The UTF-16 units Git for Windows turns `bytes` into. A byte that is
/// no part of a UTF-8 sequence is the code point of its own value from
/// `0xA0` on, as Latin-1 and Windows-1252 read it, and its two
/// hexadecimal digits below that. What UTF-8 would spell in too many
/// bytes or past U+10FFFF is no sequence; a surrogate spelled in three
/// bytes is one, and comes out unpaired.
pub(super) fn wide(bytes: &[u8]) -> Vec<u16> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut units = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    // a byte that goes on a sequence
    let more = |byte: u8| byte & 0xC0 == 0x80;
    while let [first, after @ ..] = rest {
        let first = *first;
        let (unit, taken) = match (first, after) {
            (..0x80, _) => (u32::from(first), 0),
            (0xC2..0xE0, [a, ..]) if more(*a) => {
                (u32::from(first & 0x1F) << 6 | u32::from(a & 0x3F), 1)
            }
            (0xE0..0xF0, [a, b, ..]) if more(*a) && more(*b) && !(first == 0xE0 && *a < 0xA0) => (
                u32::from(first & 0x0F) << 12 | u32::from(a & 0x3F) << 6 | u32::from(b & 0x3F),
                2,
            ),
            (0xF0..0xF5, [a, b, c, ..])
                if more(*a)
                    && more(*b)
                    && more(*c)
                    && !(first == 0xF0 && *a < 0x90)
                    && !(first == 0xF4 && *a >= 0x90) =>
            {
                let high = u32::from(first & 0x07) << 18 | u32::from(a & 0x3F) << 12;
                (high | u32::from(b & 0x3F) << 6 | u32::from(c & 0x3F), 3)
            }
            (0xA0.., _) => (u32::from(first), 0),
            _ => {
                units.push(u16::from(HEX[usize::from(first >> 4)]));
                (u32::from(HEX[usize::from(first & 0x0F)]), 0)
            }
        };
        match unit.checked_sub(0x1_0000) {
            Some(above) => units.extend([
                0xD800 | (above >> 10) as u16,
                0xDC00 | (above & 0x3FF) as u16,
            ]),
            None => units.push(unit as u16),
        }
        rest = &after[taken..];
    }
    units
}

#[cfg(test)]
mod tests {
    use super::wide;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// Each as Git for Windows 2.56.1 was seen to look for the file.
    #[test]
    fn bytes_that_are_not_utf8_are_read_as_git_for_windows_reads_them() {
        for (bytes, read) in [
            (&b"caf\xe9.inc"[..], "caf\u{e9}.inc"),
            (b"a\x93b.inc", "a93b.inc"),
            (b"x\xc3y.inc", "x\u{c3}y.inc"),
            (b"z\xe9\xc3\xa9.inc", "z\u{e9}\u{e9}.inc"),
            (b"q\xe0\xa0.inc", "q\u{e0}\u{a0}.inc"),
            (b"h\xf8k.inc", "h\u{f8}k.inc"),
        ] {
            assert_eq!(wide(bytes), units(read), "{bytes:?}");
        }
    }

    #[test]
    fn utf8_is_read_as_what_it_spells() {
        for text in [
            "",
            "plain.inc",
            "caf\u{e9}",
            "\u{65e5}\u{672c}",
            "\u{7ff}\u{800}\u{ffff}",
        ] {
            assert_eq!(wide(text.as_bytes()), units(text), "{text}");
        }
        // past the units of one, by a pair of them
        assert_eq!(
            wide("\u{10000}\u{1f600}\u{10ffff}".as_bytes()),
            units("\u{10000}\u{1f600}\u{10ffff}")
        );
    }

    #[test]
    fn what_utf8_may_not_spell_is_read_byte_by_byte() {
        // two bytes for what one spells, three for what two spell, four
        // for what three spell, and past the last code point
        assert_eq!(wide(b"\xc0\xaf"), [0xC0, 0xAF]);
        assert_eq!(wide(b"\xc1\xbf"), [0xC1, 0xBF]);
        assert_eq!(
            wide(b"\xe0\x9f\xbf"),
            [0xE0, u16::from(b'9'), u16::from(b'f'), 0xBF]
        );
        assert_eq!(
            wide(b"\xf0\x8f\xbf\xbf"),
            [0xF0, u16::from(b'8'), u16::from(b'f'), 0xBF, 0xBF]
        );
        assert_eq!(wide(b"\xf4\x90\x80\x80").len(), 7);
        assert_eq!(wide(b"\xf5\x80\x80\x80").len(), 7);
        // a sequence the bytes end in the middle of
        assert_eq!(wide(b"\xe6\x97"), [0xE6, u16::from(b'9'), u16::from(b'7')]);
        assert_eq!(
            wide(b"\xf0\x9f\x98"),
            [
                0xF0,
                u16::from(b'9'),
                u16::from(b'f'),
                u16::from(b'9'),
                u16::from(b'8')
            ]
        );
        assert_eq!(
            wide(b"\x80\x9f\xa0\xff"),
            [0x38, 0x30, 0x39, 0x66, 0xA0, 0xFF]
        );
        // a surrogate in three bytes is taken, and is half a pair
        assert_eq!(wide(b"\xed\xa0\x80"), [0xD800]);
    }
}
