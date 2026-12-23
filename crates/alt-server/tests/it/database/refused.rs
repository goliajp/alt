//! What is published in one request, without having been readied before it: what is
//! not as it was selected is refused, and nothing of it is seen.
use super::*;
use alt_wire_http::native::{Error, Transport};
use std::path::PathBuf;

fn begin(client: &Transport, payload: &Payload) {
    let state = client
        .begin(
            &BeginRequest {
                publication: payload.publication.clone(),
                manifest: payload.manifest.clone(),
            },
            limits(),
        )
        .unwrap();
    assert!(matches!(state, RequestState::Receiving { .. }));
}
fn upload(client: &Transport, payload: &Payload, at: usize) {
    let (key, entry) = (&payload.publication.key, &payload.manifest.entries[at]);
    for chunk in &entry.chunks {
        client
            .upload_chunk(key, chunk, &payload.contents[at])
            .unwrap();
    }
    client.assemble(key, &entry.blake3).unwrap();
}
fn stored(f: &Fixture, payload: &Payload, at: usize) -> PathBuf {
    f.root
        .path()
        .join("bytes/installation/repository")
        .join(&payload.manifest.entries[at].blake3)
}
/// changes a byte of what the server keeps as an entry of `payload`
fn replace(f: &Fixture, payload: &Payload, at: usize) {
    let path = stored(f, payload, at);
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, payload.contents[at]);
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&path, &bytes).unwrap();
}
fn refusal<T: std::fmt::Debug>(answer: std::result::Result<T, Error>) -> (u16, ErrorCode) {
    let Error::Rejected {
        status,
        failure: Some(failure),
    } = answer.unwrap_err()
    else {
        panic!("a refusal that says why")
    };
    (status, failure.code)
}
/// publishes what was not readied, which is refused for `why`
fn refused(f: &Fixture, client: &Transport, payload: &Payload, why: (u16, ErrorCode)) {
    let key = &payload.publication.key;
    assert_eq!(refusal(client.publish(key)), why);
    let RequestObservation::Recorded { result, .. } = client.query(key).unwrap() else {
        panic!("the request is on record")
    };
    assert!(matches!(*result, RequestState::Receiving { .. }));
    assert_eq!(f.counts(), (0, 0, 0));
    let head = payload.manifest.entries.last().unwrap();
    let mut read = Vec::new();
    refusal(client.download(&key.scope, &head.blake3, head.bytes, &mut read));
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn content_replaced_after_its_upload_is_not_published() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let client = portable::client(&server, &f.token);
    let payload = Payload::new("replaced", None);
    begin(&client, &payload);
    (0..2).for_each(|at| upload(&client, &payload, at));
    replace(&f, &payload, 1);
    refused(&f, &client, &payload, (422, ErrorCode::IntegrityError));
    // and it is not taken for the content whose only chunk it was
    let payload = Payload::new("replaced-chunk", None);
    begin(&client, &payload);
    upload(&client, &payload, 0);
    let (key, entry) = (&payload.publication.key, &payload.manifest.entries[1]);
    client
        .upload_chunk(key, &entry.chunks[0], &payload.contents[1])
        .unwrap();
    replace(&f, &payload, 1);
    let (status, _) = refusal(client.assemble(key, &entry.blake3));
    assert_eq!(status, 422);
    refused(&f, &client, &payload, (409, ErrorCode::PreconditionFailed));
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn a_publication_that_lacks_an_object_is_refused() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let client = portable::client(&server, &f.token);
    // selected and never uploaded
    let payload = Payload::new("not-uploaded", None);
    begin(&client, &payload);
    upload(&client, &payload, 0);
    refused(&f, &client, &payload, (409, ErrorCode::PreconditionFailed));
    // not selected, though the commit names it
    let mut payload = Payload::new("not-selected", None);
    payload.manifest.entries.remove(0);
    payload.contents.remove(0);
    payload.publication.content_manifest = payload.manifest.id(limits()).unwrap();
    begin(&client, &payload);
    upload(&client, &payload, 0);
    refused(&f, &client, &payload, (422, ErrorCode::IntegrityError));
    // uploaded, and gone from the volume since
    let payload = Payload::new("gone", None);
    begin(&client, &payload);
    (0..2).for_each(|at| upload(&client, &payload, at));
    std::fs::remove_file(stored(&f, &payload, 1)).unwrap();
    refused(&f, &client, &payload, (422, ErrorCode::IntegrityError));
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn content_that_is_not_what_its_digest_or_object_id_says_is_not_published() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let client = portable::client(&server, &f.token);
    let payload = Payload::new("other-bytes", None);
    let key = &payload.publication.key;
    begin(&client, &payload);
    upload(&client, &payload, 0);
    let entry = &payload.manifest.entries[1];
    let mut other = payload.contents[1].clone();
    other[0] ^= 1;
    let response = server.send(
        "PUT",
        &format!(
            "/v1/repositories/repository/epochs/1/requests/owner/other-bytes/chunks/{}",
            entry.blake3
        ),
        Some(&f.token),
        &other,
    );
    assert_eq!(response.status(), 422);
    refusal(client.assemble(key, &entry.blake3));
    refused(&f, &client, &payload, (409, ErrorCode::PreconditionFailed));
    // the bytes are those of their digest, and another object than is claimed
    let mut payload = Payload::new("other-object", None);
    let claimed = Payload::new("another commit", None).commit;
    payload.manifest.entries[1].git_oid = Some(claimed.to_string());
    payload.publication.refs[0].new = Some(claimed.to_string());
    payload.publication.content_manifest = payload.manifest.id(limits()).unwrap();
    begin(&client, &payload);
    upload(&client, &payload, 0);
    let (key, entry) = (&payload.publication.key, &payload.manifest.entries[1]);
    client
        .upload_chunk(key, &entry.chunks[0], &payload.contents[1])
        .unwrap();
    let (status, _) = refusal(client.assemble(key, &entry.blake3));
    assert_eq!(status, 422);
    refused(&f, &client, &payload, (409, ErrorCode::PreconditionFailed));
}
