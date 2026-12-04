use super::*;
use alt_browser_auth::PublicOrigin;
use alt_json::{Value, json};
mod accounts;
use accounts::{disabled, user};
mod changes;
mod changes_pages;
mod closed_idle;
mod downloads;
mod entries;
mod history_sought;
mod last_changed;
mod led_to;
mod limits;
mod links;
mod migration;
mod migration_room;
mod migration_turns;
mod pages;
mod private_addresses;
mod profiles;
mod published;
mod raw;
mod records_page;
mod reserved;
mod reviews;
mod settings;
mod signers;
mod stored;
mod tree_pages;
mod unwaited;
mod withheld;
const ORIGIN: &str = "https://workbench.example.test";
const PASSWORD: &str = "a private browser acceptance password";
fn start(f: &mut Fixture) -> Running {
    let browser = browser(f);
    Running::start_with_browser(f, Some(browser))
}
/// the pages of the service of `f`, as its store was told they are served
fn browser(f: &mut Fixture) -> alt_server::WebOptions {
    let origin = PublicOrigin::parse(ORIGIN).unwrap();
    f.store.enable_browser(&f.credential, &origin).unwrap();
    let assets = f.root.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(
        assets.join("index.html"),
        "<!doctype html><title>alt</title>",
    )
    .unwrap();
    alt_server::WebOptions {
        origin,
        assets: alt_server::WebAssets::load(&assets).unwrap(),
        session_ttl_ms: 60_000,
    }
}
fn send(
    server: &Running,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> ureq::Response {
    // timeouts of the connection, set once: a deadline for the request has
    // ureq set them again before each read, which macOS refuses with EINVAL
    // once the server has reset the connection, the response there to read
    let agent = ureq::AgentBuilder::new()
        .timeout_read(Duration::from_secs(15))
        .timeout_write(Duration::from_secs(15))
        .build();
    let mut request = agent.request(method, &format!("{}{path}", server.url));
    if let Some(cookie) = cookie {
        request = request.set("Cookie", cookie);
    }
    if let Some(origin) = origin {
        request = request.set("Origin", origin);
    }
    if let Some(csrf) = csrf {
        request = request.set("X-Alt-CSRF", csrf);
    }
    let response = if let Some(body) = body {
        request
            .set("Content-Type", "application/json")
            .send_bytes(&alt_json::to_vec(&body).unwrap())
    } else {
        request.call()
    };
    match response {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(error) => panic!("browser transport: {error}"),
    }
}
fn login(server: &Running, actor: &str) -> (String, Value) {
    let response = send(
        server,
        "POST",
        "/web/login",
        None,
        Some(ORIGIN),
        None,
        Some(json!({"login_name":actor,"password":PASSWORD})),
    );
    assert_eq!(
        response.status(),
        200,
        "{}",
        response.into_string().unwrap()
    );
    let cookie = response.header("Set-Cookie").unwrap().to_owned();
    assert!(cookie.starts_with("__Host-alt_session="));
    assert!(
        cookie.contains("; Secure")
            && cookie.contains("; HttpOnly")
            && cookie.contains("; SameSite=Strict")
    );
    assert!(!cookie.contains("Domain="));
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let session: Value = crate::database::json::body(response);
    assert_eq!(session["user"]["login_name"], actor);
    assert!(!alt_json::to_string(&session).unwrap().contains("alt1_"));
    (cookie, session)
}
fn get(server: &Running, path: &str, cookie: &str) -> (u16, Value) {
    let response = send(server, "GET", path, Some(cookie), None, None, None);
    (response.status(), crate::database::json::body(response))
}
#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn cookie_sessions_csrf_revocation_and_origin_binding_are_enforced_over_http() {
    let mut f = Fixture::new();
    user(&mut f, "browser", true);
    user(&mut f, "member", false);
    let server = start(&mut f);
    assert_eq!(
        send(&server, "GET", "/web/session", None, None, None, None).status(),
        401
    );
    assert_eq!(
        send(
            &server,
            "POST",
            "/web/login",
            None,
            Some("https://other.example.test"),
            None,
            Some(json!({"login_name":"browser","password":PASSWORD}))
        )
        .status(),
        403
    );
    assert_eq!(
        f.client()
            .query_one("SELECT count(*) FROM alt_web_sessions", &[])
            .unwrap()
            .get::<_, i64>(0),
        0
    );
    let (cookie, session) = login(&server, "browser");
    let proof = session["csrf"].as_str().unwrap();
    assert_eq!(
        send(&server, "GET", "/web/instance", None, None, None, None).status(),
        401
    );
    let (member_cookie, _) = login(&server, "member");
    assert_eq!(get(&server, "/web/instance", &member_cookie).0, 403);
    assert_eq!(get(&server, "/web/instance/audit", &member_cookie).0, 403);
    let (status, operations) = get(&server, "/web/instance", &cookie);
    assert_eq!(status, 200);
    assert_eq!(operations["repositories"], "1");
    assert_eq!(operations["runtime_generation"], "1");
    assert!(operations["last_restore"].is_null());
    assert_eq!(get(&server, "/web/instance/audit", &cookie).0, 200);
    assert_ne!(get(&server, "/web/instance/audit?after=01", &cookie).0, 200);

    assert_eq!(get(&server, "/web/session", &cookie).1, session);
    assert_eq!(
        get(&server, "/web/repositories", &cookie).1["items"],
        json!([])
    );
    f.store
        .set_grants(&f.credential, "repository", "browser", true, false, &[])
        .unwrap();
    assert_eq!(
        get(&server, "/web/repositories", &cookie).1["items"][0]["scope"]["repository_instance_id"],
        "repository"
    );
    assert_eq!(get(&server, "/web/repositories/absent", &cookie).0, 403);
    let (other_cookie, _) = login(&server, "browser");
    let (status, sessions) = get(&server, "/web/sessions", &cookie);
    assert_eq!(status, 200, "{sessions}");
    let other_id = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["current"] == false)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    assert_eq!(
        send(
            &server,
            "POST",
            &format!("/web/sessions/{}/revoke", "0".repeat(64)),
            Some(&cookie),
            Some(ORIGIN),
            Some(proof),
            Some(json!({}))
        )
        .status(),
        403
    );
    assert_eq!(
        send(
            &server,
            "POST",
            &format!("/web/sessions/{other_id}/revoke"),
            Some(&cookie),
            Some(ORIGIN),
            Some(proof),
            Some(json!({}))
        )
        .status(),
        200
    );
    assert_eq!(get(&server, "/web/session", &other_cookie).0, 401);
    let duplicate = format!("{cookie}; {cookie}");
    assert_eq!(get(&server, "/web/session", &duplicate).0, 401);
    for (origin, csrf) in [
        (None, Some(proof)),
        (Some(ORIGIN), None),
        (Some("null"), Some(proof)),
        (Some(ORIGIN), Some("wrong")),
    ] {
        assert_eq!(
            send(
                &server,
                "POST",
                "/web/logout",
                Some(&cookie),
                origin,
                csrf,
                Some(json!({}))
            )
            .status(),
            403
        );
    }
    assert_eq!(get(&server, "/web/session", &cookie).0, 200);
    let response = send(
        &server,
        "POST",
        "/web/logout",
        Some(&cookie),
        Some(ORIGIN),
        Some(proof),
        Some(json!({})),
    );
    assert_eq!(response.status(), 200);
    assert!(response.header("Set-Cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(get(&server, "/web/session", &cookie).0, 401);
    assert_eq!(get(&server, "/web/repositories", &cookie).0, 403);
    let (cookie, _) = login(&server, "browser");
    disabled(&mut f, "browser");
    assert_eq!(get(&server, "/web/session", &cookie).0, 401);
    // runtime refuses missing config after persistent browser enablement
    assert!(f.store.check_browser_binding(None).is_err());
    // and says why, instead of leaving the operator with an unknown outcome
    assert_eq!(
        Running::refusal(&f, None),
        "the browser origin recorded in the database differs from the configured one"
    );
    let response = send(&server, "GET", "/", None, None, None, None);
    assert_eq!(response.status(), 200);
    assert!(
        response
            .header("Content-Security-Policy")
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(
        send(&server, "GET", "/.env", None, None, None, None).status(),
        404
    );
    assert_eq!(
        send(&server, "GET", "/healthz", None, None, None, None).status(),
        200
    );
}
