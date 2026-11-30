//! The headers of browser requests and of what they are answered with.
use super::*;

pub(super) fn csrf(token: &str, key: &alt_crypto::ed25519::SigningKey) -> String {
    let secret = alt_hash::blake3::derive_key("alt browser CSRF key v1", &key.to_bytes());
    alt_hash::blake3::keyed_hash(&secret, token.as_bytes())
        .to_hex()
        .to_string()
}
pub(super) fn headers<'a>(values: &'a HeaderMap, name: &str) -> Result<Vec<&'a str>> {
    values
        .get_all(name)
        .iter()
        .map(|v| v.to_str().map_err(|_| Error::Unauthorized))
        .collect()
}
pub(super) fn secure(mut value: Response<ResponseBody>) -> Response<ResponseBody> {
    // the bytes of a file of a repository come with a policy of their own,
    // under which nothing in them runs
    if !value.headers().contains_key("Content-Security-Policy") {
        value.headers_mut().insert("Content-Security-Policy", "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'".parse().unwrap());
    }
    value
        .headers_mut()
        .insert("Referrer-Policy", "no-referrer".parse().unwrap());
    value
        .headers_mut()
        .insert("X-Frame-Options", "DENY".parse().unwrap());
    value.headers_mut().insert(
        "Cross-Origin-Resource-Policy",
        "same-origin".parse().unwrap(),
    );
    value
}

/// what a request says of the file it has already and of the part it wants
pub(super) fn conditions(values: &HeaderMap) -> crate::browse::Conditions {
    let text = |name: header::HeaderName| {
        let value = values.get(name);
        value
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    crate::browse::Conditions {
        none_match: text(header::IF_NONE_MATCH),
        range: text(header::RANGE),
        if_range: text(header::IF_RANGE),
    }
}

/// the bytes of a file of a repository, under the headers they were found to take
pub(in crate::http) fn raw(answer: crate::browse::RawAnswer) -> Response<ResponseBody> {
    let mut output = response(answer.status, answer.content_type, full(answer.body));
    for (name, value) in answer.headers {
        let value = value.parse().expect("header of a raw answer");
        output.headers_mut().insert(name, value);
    }
    output
}
