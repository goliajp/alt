//! The two rules a repository may hold the commits of a push to, by who signed
//! them, over real Git pushes: both off until a policy sets one, and what a
//! refusal tells whoever pushes.
use super::*;
use alt_repository_service::RefPolicy;
use alt_server_store::{AccountKind, Authority, NewAccount, commit_rules};

mod reached;

fn account(f: &mut Fixture, login: &str, principal: Option<&str>) {
    let new = NewAccount {
        kind: AccountKind::Human,
        login_name: login,
        display_name: login,
        administrator: false,
        parent: None,
        password: None,
        reserved_name: false,
        principal,
    };
    f.store.create_account(Authority::Operator, &new).unwrap();
}
fn rules(f: &mut Fixture, under: &str, committer_is_pusher: bool, no_private_addresses: bool) {
    let policy = RefPolicy {
        refs: RefSelector::Namespace(under.into()),
        allow_force: true,
        allow_delete: true,
        require_review: false,
        committer_is_pusher,
        no_private_addresses,
    };
    (f.store)
        .set_policies(&f.credential, "repository", &[policy])
        .unwrap();
}

/// what is pushed as: a branch off the first commit with one commit by `author`, committed by `committer`
struct Work<'a> {
    path: &'a Path,
    token: &'a str,
    url: String,
}
impl Work<'_> {
    fn commit(&self, branch: &str, author: &str, committer: &str) -> String {
        let (path, token) = (self.path, self.token);
        ok(path, token, &["checkout", "-q", "-B", branch, "base"]);
        std::fs::write(path.join("file"), format!("{branch}\n")).unwrap();
        ok(path, token, &["add", "file"]);
        let (name, email) = (
            "user.name=Somebody".to_owned(),
            format!("user.email={committer}"),
        );
        let author = format!("--author=Somebody <{author}>");
        let commit = ["-c", &name, "-c", &email, "commit", "-qm", branch, &author];
        ok(path, token, &commit);
        text(ok(path, token, &["rev-parse", "HEAD"]))
    }
    /// pushes `refspec` with `token`: whether it was taken, and what Git said
    fn push(&self, token: &str, refspec: &str) -> (bool, String) {
        let pushed = git(self.path, token, &["push", &self.url, refspec]);
        let said = String::from_utf8_lossy(&pushed.stderr).into_owned();
        (pushed.status.success(), said)
    }
    fn refused(&self, token: &str, refspec: &str, commit: &str, rule: &str) {
        let (taken, said) = self.push(token, refspec);
        assert!(!taken, "{refspec}: {said}");
        // the object and the rule beside the report, and the ref refused in it
        assert!(
            said.contains(&format!("remote: error: object {commit}: {rule}")),
            "{said}"
        );
        assert!(
            said.contains("[remote rejected]")
                && said.contains("a commit is refused by a rule of this repository"),
            "{said}"
        );
        // no address is said back, and so not whose one is
        assert!(
            !said.contains("example.com") && !said.contains('@'),
            "{said}"
        );
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_is_held_to_the_rules_of_who_signed_its_commits_where_a_policy_sets_them() {
    let mut f = Fixture::new();
    f.store.email_keys(Some(running::email_keys()));
    // the account of the actor the token pushes as, and one of somebody else
    account(&mut f, "pusher", Some("owner"));
    account(&mut f, "eve", None);
    let by = Authority::Operator;
    for (login, address, verified) in [
        ("pusher", "shown@example.com", true),
        ("pusher", "hidden@example.com", true),
        ("pusher", "waiting@example.com", false),
        ("eve", "eve-hidden@example.com", true),
    ] {
        (f.store.add_account_email(by, login, address, verified)).unwrap();
    }
    (f.store
        .set_public_email(by, "pusher", Some("shown@example.com")))
    .unwrap();
    // a token of an actor that has no account, with the same grants
    let attribution = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let future = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 3_600_000;
    let bare = (f.store)
        .issue_local_token(&f.credential, "robot", &attribution, future, false)
        .unwrap();
    let all = [Grant {
        refs: RefSelector::Namespace("refs/".into()),
        create: true,
        update: true,
        delete: true,
        force: true,
        paths: None,
    }];
    (f.store)
        .set_grants(&f.credential, "repository", "robot", true, false, &all)
        .unwrap();
    let token = f.token.clone();
    let server = Running::start(&f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = Work {
        path: temp.path(),
        token: &token,
        url: format!("{}/git/repository", server.url),
    };
    ok(work.path, &token, &["init", "-q", "--initial-branch=main"]);
    identity(work.path, &token);
    std::fs::write(work.path.join("file"), "base\n").unwrap();
    ok(work.path, &token, &["add", "file"]);
    ok(work.path, &token, &["commit", "-qm", "base"]);
    ok(work.path, &token, &["tag", "base"]);
    let stranger = "stranger@example.com";

    // no policy sets a rule: a push is held to none, whoever signed its commits
    work.commit("unruled", "hidden@example.com", "eve-hidden@example.com");
    assert!(work.push(&token, "unruled").0);

    // The committer is to be the one who pushes: a verified address of that
    // account, shown or not, in whatever case; the author is anybody.
    rules(&mut f, "refs/heads/", true, false);
    let other = work.commit("other", "shown@example.com", stranger);
    work.refused(&token, "other", &other, commit_rules::COMMITTER);
    let waiting = work.commit("waiting", "shown@example.com", "waiting@example.com");
    work.refused(&token, "waiting", &waiting, commit_rules::COMMITTER);
    let refs = (f.store.repository_info(&f.credential, "repository"))
        .unwrap()
        .refs;
    assert!(!refs.contains_key("refs/heads/other") && !refs.contains_key("refs/heads/waiting"));
    work.commit("own", stranger, "Shown@Example.com");
    assert!(work.push(&token, "own").0);
    work.commit("own-hidden", stranger, "hidden@example.com");
    assert!(work.push(&token, "own-hidden").0);
    // an actor without an account has no address to commit with
    let robot = work.commit("robot", stranger, stranger);
    work.refused(&bare, "robot", &robot, commit_rules::COMMITTER);
    // a ref the policy is not over is held to nothing, and a deleted one brings nothing
    assert!(work.push(&token, "other:refs/elsewhere/other").0);
    assert!(work.push(&token, ":refs/heads/own").0);

    // No private address: not as author, not as committer, not of one's own
    // account and not of another's, and not as the tagger of a tag.
    rules(&mut f, "refs/", false, true);
    let author = work.commit("private-author", "Hidden@Example.com", stranger);
    work.refused(
        &token,
        "private-author",
        &author,
        commit_rules::PRIVATE_AUTHOR,
    );
    let committer = work.commit("private-committer", stranger, "eve-hidden@example.com");
    work.refused(
        &bare,
        "private-committer",
        &committer,
        commit_rules::PRIVATE_COMMITTER,
    );
    work.commit("public", "shown@example.com", stranger);
    let tagged = [
        "-c",
        "user.name=Somebody",
        "-c",
        "user.email=hidden@example.com",
    ];
    ok(
        work.path,
        &token,
        &[&tagged[..], &["tag", "-am", "tagged", "marked"]].concat(),
    );
    let tag = text(ok(work.path, &token, &["rev-parse", "marked"]));
    work.refused(
        &token,
        "refs/tags/marked",
        &tag,
        commit_rules::PRIVATE_TAGGER,
    );
    // an address an account shows, one nobody verified and one of nobody are committed with
    assert!(work.push(&token, "public").0);
    work.commit("unverified", "waiting@example.com", stranger);
    assert!(work.push(&bare, "unverified").0);
    // nothing of a refused push is kept as a ref
    let refs = (f.store.repository_info(&f.credential, "repository"))
        .unwrap()
        .refs;
    for refused in ["private-author", "private-committer", "robot"] {
        assert!(
            !refs.contains_key(&format!("refs/heads/{refused}")),
            "{refused}"
        );
    }
    assert!(!refs.contains_key("refs/tags/marked") && refs.contains_key("refs/heads/public"));
}

/// uploads what `p` selects and asks for it to be published: the status and the answer
fn published(server: &Running, token: &str, p: &Payload, name: &str) -> (u16, alt_json::Value) {
    let base = "/v1/repositories/repository/epochs/1/requests";
    let request = format!("{base}/owner/{name}");
    let begin = alt_server::BeginRequest {
        publication: p.publication.clone(),
        manifest: p.manifest.clone(),
    };
    assert_eq!(server.json("POST", base, token, &begin).0, 200);
    for (entry, bytes) in p.manifest.entries.iter().zip(&p.contents) {
        let path = format!("{request}/content/{}", entry.blake3);
        assert_eq!(server.send("PUT", &path, Some(token), bytes).status(), 200);
    }
    assert_eq!(
        server
            .command("POST", &format!("{request}/prepare"), token)
            .0,
        200
    );
    server.command("POST", &format!("{request}/publish"), token)
}

#[test]
#[ignore = "requires explicitly isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn a_publication_that_is_no_push_of_git_is_held_to_the_same_rules() {
    let mut f = Fixture::new();
    let server = Running::start(&f);
    let token = f.token.clone();
    // the actor of the token has no account, and so no address to commit with
    rules(&mut f, "refs/", true, false);
    let refused = Payload::new("refused", None);
    let (status, told) = published(&server, &token, &refused, "refused");
    assert_eq!(status, 403, "{told}");
    let request = "/v1/repositories/repository/epochs/1/requests/owner/refused";
    let (_, state) = server.command("GET", request, &token);
    assert_eq!(state["result"]["state"], "rejected", "{state}");
    let said = state["result"]["failure"]["message"].as_str().unwrap();
    assert_eq!(
        said,
        format!("object {}: {}", refused.commit, commit_rules::COMMITTER)
    );
    let refs = (f.store.repository_info(&f.credential, "repository"))
        .unwrap()
        .refs;
    assert!(refs.is_empty(), "{refs:?}");
    // with no rule over the ref the same commit is published
    rules(&mut f, "refs/", false, false);
    let taken = Payload::new("taken", None);
    let (status, told) = published(&server, &token, &taken, "taken");
    assert_eq!(
        (status, &told["result"]["state"]),
        (200, &alt_json::json!("committed")),
        "{told}"
    );
}
