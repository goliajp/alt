//! The request line and the headers of a request.

use std::io::BufRead;

pub(super) struct Head {
    pub method: String,
    pub url: String,
    pub content_length: usize,
    pub git_protocol: Option<String>,
    pub host: String,
    /// The value of `Authorization`, as sent.
    pub authorization: Option<String>,
}

/// Reads through the empty line that ends the headers. `None` is a request
/// line that is not one.
pub(super) fn read(reader: &mut impl BufRead) -> std::io::Result<Option<Head>> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let parts: Vec<&str> = line.trim_end().split(' ').collect();
    if parts.len() < 3 {
        return Ok(None);
    }
    let mut head = Head {
        method: parts[0].to_owned(),
        url: parts[1].to_owned(),
        content_length: 0,
        git_protocol: None,
        host: String::new(),
        authorization: None,
    };
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let trimmed = header.trim_end_matches(['\r', '\n']);
        let Some((name, value)) = trimmed.split_once(':') else {
            return Ok(Some(head));
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => head.content_length = value.parse().unwrap_or(0),
            "git-protocol" => head.git_protocol = Some(value.to_ascii_lowercase()),
            "host" => head.host = value.to_owned(),
            "authorization" => head.authorization = Some(value.to_owned()),
            _ => {}
        }
    }
}
