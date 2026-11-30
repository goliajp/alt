//! Bytes of a repository as a page writes them.

/// bytes in hexadecimal, as a path is named in an address
pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether a character changes the direction text after it is shown in, or
/// says nothing but that: with one in it a name is shown as another than it is.
fn reorders(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A name, a path or a line of an object as text: what is no text, and what a
/// page would not show or would show as something else, written out by its
/// bytes or its number.
pub(super) fn display(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        text.chars()
            .flat_map(|c| {
                if c.is_control() || c == '\\' || reorders(c) {
                    c.escape_default().collect::<Vec<_>>()
                } else {
                    vec![c]
                }
            })
            .collect()
    } else {
        bytes
            .iter()
            .map(|b| {
                if (32..127).contains(b) && *b != b'\\' {
                    char::from(*b).to_string()
                } else {
                    format!("\\x{b:02x}")
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_turns_the_direction_of_a_name_is_written_out_by_its_number() {
        // shown as it is, this name reads `evil.txt.exe` backwards from its middle
        assert_eq!(
            display("evil\u{202e}exe.txt".as_bytes()),
            "evil\\u{202e}exe.txt"
        );
        assert_eq!(
            display("a\u{2066}b\u{2069}\u{200f}".as_bytes()),
            "a\\u{2066}b\\u{2069}\\u{200f}"
        );
        // text in a script written the other way is as it is
        assert_eq!(
            display("\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt".as_bytes()),
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt"
        );
        assert_eq!(display(b"tab\there\\"), "tab\\there\\\\");
        assert_eq!(display(b"caf\xe9"), "caf\\xe9");
    }
}
