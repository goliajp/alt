//! Bytes of a repository as a page writes them.

/// bytes in hexadecimal, as a path is named in an address
pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A name, a path or a line of an object as text: what is no text, and what a
/// page would not show, written out by its bytes.
pub(super) fn display(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        text.chars()
            .flat_map(|c| {
                if c.is_control() || c == '\\' {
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
