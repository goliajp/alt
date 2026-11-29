//! `alt lfs fetch` from a remote whose address names a user, against an LFS
//! server that lets one user in.

use std::fs;
use std::sync::{Arc, Mutex};

use alt_lfs::Pointer;

use crate::lfs::{git_lfs_repo, ok};
use crate::remote_url_user::{Helper, failed};

type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// Serves `content` through a batch API that wants `alice` with
/// `tok-alice`, from a place that answers `content_status`; returns the
/// `host:port` and the `Host` and `Authorization` of each batch request.
fn serve(content: Vec<u8>, content_status: u16) -> (String, Seen) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let host = server.server_addr().to_string();
    let seen = Seen::default();
    let (at, kept) = (host.clone(), seen.clone());
    let wanted = format!("Basic {}", alt_base64::STANDARD.encode("alice:tok-alice"));
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let url = req.url().to_owned();
            let header = |name: &'static str| {
                let found = req.headers().iter().find(|h| h.field.equiv(name));
                found.map(|h| h.value.as_str().to_owned())
            };
            if url == "/team/repo.git/info/lfs/objects/batch" {
                let authorization = header("Authorization");
                let named = header("Host").unwrap();
                let admitted = authorization.as_deref() == Some(wanted.as_str());
                kept.lock().unwrap().push((named, authorization));
                if !admitted {
                    req.respond(tiny_http::Response::empty(401)).unwrap();
                    continue;
                }
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let asked: alt_json::Value = alt_json::from_str(&body).unwrap();
                let oid = asked["objects"][0]["oid"].as_str().unwrap();
                let resp = alt_json::json!({"objects": [{"oid": oid, "size": asked["objects"][0]["size"],
                    "actions": {"download": {"href": format!("http://{at}/content")}}}]});
                req.respond(tiny_http::Response::from_string(resp.to_string()))
                    .unwrap();
            } else if url == "/content" {
                let found = tiny_http::Response::from_data(content.clone());
                req.respond(found.with_status_code(content_status)).unwrap();
            } else {
                req.respond(tiny_http::Response::empty(404)).unwrap();
            }
        }
    });
    (host, seen)
}

/// An alt repository whose HEAD has an LFS pointer and whose store lacks
/// the content, the server that has it, and a helper that knows its host.
fn lacking(content_status: u16) -> (alt_os::temp::TempDir, Vec<u8>, String, Seen, Helper) {
    let (s, d) = (
        alt_os::temp::tempdir().unwrap(),
        alt_os::temp::tempdir().unwrap(),
    );
    let content = git_lfs_repo(s.path());
    fs::remove_dir_all(s.path().join(".git/lfs")).unwrap();
    let (host, seen) = serve(content.clone(), content_status);
    let helper = Helper::at(&host);
    let to = d.path().display().to_string();
    ok(helper.alt(s.path(), &["import", &to], &[]));
    (d, content, host, seen, helper)
}

#[test]
fn an_lfs_fetch_asks_the_helper_for_the_user_of_the_address_at_its_host() {
    let (repo, content, host, seen, helper) = lacking(200);
    let url = format!("http://alice@{host}/team/repo");
    ok(helper.alt(repo.path(), &["remote", "add", "origin", &url], &[]));

    let out = ok(helper.alt(repo.path(), &["lfs", "fetch"], &[]));
    assert!(out.contains("fetched 1 LFS object(s); 1 file(s)"), "{out}");
    assert_eq!(fs::read(repo.path().join("model.bin")).unwrap(), content);
    assert_eq!(Pointer::of(&content).size, content.len() as u64);

    let asked = helper.asked();
    assert!(asked.contains(&format!("host={host}\n")), "{asked}");
    assert!(asked.contains("username=alice\n"), "{asked}");
    assert!(!asked.contains('@'), "{asked}");
    // as Git does: the user alone first, a helper once that is refused
    let sent = |as_: &str| Some(format!("Basic {}", alt_base64::STANDARD.encode(as_)));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0], (host.clone(), sent("alice:")));
    assert_eq!(seen[1..], [(host, sent("alice:tok-alice"))]);
}

#[test]
fn a_refused_lfs_fetch_tells_how_to_give_credentials_and_no_password() {
    let (repo, _, host, seen, helper) = lacking(200);
    let url = format!("http://alice:wrong-pw@{host}/team/repo");
    ok(helper.alt(repo.path(), &["remote", "add", "origin", &url], &[]));

    let said = failed(helper.alt(repo.path(), &["lfs", "fetch"], &[]));
    assert!(said.contains("status 401"), "{said}");
    assert!(
        said.contains(&format!("http://{host}/team/repo.git/info/lfs")),
        "{said}"
    );
    assert!(
        said.contains("hint: the request was sent as user 'alice'"),
        "{said}"
    );
    assert!(said.contains("ALT_HTTP_USER_ORIGIN"), "{said}");
    assert!(!said.contains("wrong-pw"), "{said}");
    assert_eq!(helper.asked(), "");
    let sent = format!("Basic {}", alt_base64::STANDARD.encode("alice:wrong-pw"));
    assert_eq!(*seen.lock().unwrap(), [(host, Some(sent))]);
}

/// The place a batch answer points at is sent no credentials of the remote:
/// a 401 from there is not one more credentials for the remote would mend.
#[test]
fn a_refusal_where_the_content_is_points_at_no_credentials_of_the_remote() {
    let (repo, _, host, seen, helper) = lacking(401);
    let url = format!("http://alice@{host}/team/repo");
    ok(helper.alt(repo.path(), &["remote", "add", "origin", &url], &[]));

    let said = failed(helper.alt(repo.path(), &["lfs", "fetch"], &[]));
    let refused = format!("LFS request to http://{host}/content failed: status 401");
    assert!(said.contains(&refused), "{said}");
    assert!(!said.contains("hint:"), "{said}");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// A password a helper gives is sent once: refused as well, the fetch ends
/// there, and the helper is not asked again.
#[test]
fn a_refused_password_of_a_helper_ends_the_lfs_fetch_after_two_requests() {
    let (repo, _, host, seen, helper) = lacking(200);
    let url = format!("http://wrong@{host}/team/repo");
    ok(helper.alt(repo.path(), &["remote", "add", "origin", &url], &[]));

    let said = failed(helper.alt(repo.path(), &["lfs", "fetch"], &[]));
    assert!(said.contains("status 401"), "{said}");
    assert!(
        said.contains("hint: the request was sent as user 'wrong'"),
        "{said}"
    );
    let asked = helper.asked();
    assert_eq!(asked.matches("username=wrong\n").count(), 1, "{asked}");
    let sent = |as_: &str| Some(format!("Basic {}", alt_base64::STANDARD.encode(as_)));
    let wanted = [
        (host.clone(), sent("wrong:")),
        (host, sent("wrong:tok-wrong")),
    ];
    assert_eq!(*seen.lock().unwrap(), wanted);
}
