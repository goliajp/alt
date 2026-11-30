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

/// what a request says of the file it has already and of the part it wants;
/// a header sent in several lines is the one list of them
pub(super) fn conditions(values: &HeaderMap) -> crate::browse::Conditions {
    let text = |name: header::HeaderName| {
        let lines = values.get_all(name).iter();
        let lines: Option<Vec<&str>> = lines.map(|line| line.to_str().ok()).collect();
        lines.filter(|lines| !lines.is_empty()).map(|l| l.join(","))
    };
    crate::browse::Conditions {
        if_match: text(header::IF_MATCH),
        none_match: text(header::IF_NONE_MATCH),
        range: text(header::RANGE),
        if_range: text(header::IF_RANGE),
    }
}

/// The bytes of a file of a repository, under the headers they were found to
/// take. An answer with nothing of the file says no type of it.
pub(in crate::http) fn raw(answer: crate::browse::RawAnswer) -> Response<ResponseBody> {
    let len = answer.body.len;
    let (place, within) = answer.place.unzip();
    let body = ResponseBody::Raw(raw_body::RawBody::new(answer.body, place));
    let mut output = response(answer.status, answer.content_type.unwrap_or(""), body);
    if let Some(within) = within {
        output.extensions_mut().insert(connection::Within(within));
    }
    if answer.content_type.is_none() {
        output.headers_mut().remove(header::CONTENT_TYPE);
    } else {
        output
            .headers_mut()
            .insert(header::CONTENT_LENGTH, len.into());
        output.extensions_mut().insert(connection::DeclaredLength);
    }
    for (name, value) in answer.headers {
        let value = value.parse().expect("header of a raw answer");
        output.headers_mut().insert(name, value);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_condition_sent_in_several_lines_is_read_as_the_one_list_of_them() {
        let mut sent = HeaderMap::new();
        sent.append(header::IF_NONE_MATCH, "\"a\"".parse().unwrap());
        sent.append(header::IF_NONE_MATCH, "W/\"b\", \"c\"".parse().unwrap());
        sent.insert(header::RANGE, "bytes=0-3".parse().unwrap());
        let read = conditions(&sent);
        assert_eq!(read.none_match.as_deref(), Some("\"a\",W/\"b\", \"c\""));
        assert_eq!(read.range.as_deref(), Some("bytes=0-3"));
        assert_eq!((read.if_match, read.if_range), (None, None));
        // a line that is no text is no condition
        sent.append(header::RANGE, (&b"\xff"[..]).try_into().unwrap());
        assert_eq!(conditions(&sent).range, None);
    }

    #[test]
    fn an_answer_that_holds_a_place_tells_its_connection_how_long_it_is_sent_for() {
        let places = Arc::new(crate::browse::Costly::of(4));
        let answer = |place: Option<(crate::browse::Place, Duration)>| crate::browse::RawAnswer {
            status: 200,
            content_type: Some("image/png"),
            headers: Vec::new(),
            body: crate::browse::RawBody {
                head: vec![0; 4],
                rest: None,
                len: 4,
            },
            place,
        };
        let held = (places.begin("account").unwrap(), Duration::from_secs(61));
        let within = raw(answer(Some(held)));
        let told = within.extensions().get::<connection::Within>();
        assert_eq!(told.map(|within| within.0), Some(Duration::from_secs(61)));
        // the place is the body's until that is sent or given up
        assert!(places.begin("account").is_err());
        drop(within);
        assert!(places.begin("account").is_ok());
        let without = raw(answer(None));
        assert!(without.extensions().get::<connection::Within>().is_none());
    }
}
