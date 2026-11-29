//! A rule is asked about what the refs under its policy come to reach, not
//! about what a push carries: a commit pushed first to a ref no rule holds is
//! refused when a ref under the rule is moved to it, and what such refs
//! reached before the rule was set is not asked about again.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_commit_pushed_to_a_ref_no_rule_holds_is_refused_where_a_ref_under_the_rule_comes_to_reach_it()
{
    let mut f = Fixture::new();
    f.store.email_keys(Some(running::email_keys()));
    account(&mut f, "pusher", Some("owner"));
    let by = Authority::Operator;
    for address in ["shown@example.com", "hidden@example.com"] {
        (f.store.add_account_email(by, "pusher", address, true)).unwrap();
    }
    (f.store
        .set_public_email(by, "pusher", Some("shown@example.com")))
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
    // before any rule: a branch whose commit somebody else committed
    let old = work.commit("old", stranger, stranger);
    assert!(work.push(&token, "old").0);

    rules(&mut f, "refs/heads/", true, true);
    // to a ref the policy is not over, and then a ref under it to the same commit
    let smuggled = work.commit("smuggled", "hidden@example.com", stranger);
    assert!(work.push(&token, "smuggled:refs/elsewhere/smuggled").0);
    // this push carries no object: the commit is there already
    work.refused(
        &token,
        "smuggled:refs/heads/smuggled",
        &smuggled,
        commit_rules::COMMITTER,
    );
    // a commit of one's own on top of it: the ref would come to reach both
    ok(
        work.path,
        &token,
        &["checkout", "-q", "-B", "top", "smuggled"],
    );
    let own = [
        "-c",
        "user.name=Somebody",
        "-c",
        "user.email=shown@example.com",
    ];
    let commit = ["commit", "-q", "--allow-empty", "-m", "top"];
    ok(work.path, &token, &[&own[..], &commit[..]].concat());
    work.refused(&token, "top", &smuggled, commit_rules::COMMITTER);
    // with the other rule alone it is the author it is refused for
    rules(&mut f, "refs/heads/", false, true);
    work.refused(&token, "top", &smuggled, commit_rules::PRIVATE_AUTHOR);
    rules(&mut f, "refs/heads/", true, true);

    // What a ref under the policy reached before is not asked about: a commit
    // of one's own on the old branch, and another ref of the policy at the
    // old commit itself.
    ok(work.path, &token, &["checkout", "-q", "-B", "old", &old]);
    let commit = ["commit", "-q", "--allow-empty", "-m", "next"];
    ok(work.path, &token, &[&own[..], &commit[..]].concat());
    let (taken, said) = work.push(&token, "old");
    assert!(taken, "{said}");
    let (taken, said) = work.push(&token, &format!("{old}:refs/heads/beside"));
    assert!(taken, "{said}");
    // a ref of another policy with the rule did not reach it
    let mut policies = vec![RefPolicy::over(RefSelector::Namespace(
        "refs/heads/".into(),
    ))];
    policies.push(RefPolicy::over(RefSelector::Namespace("refs/tags/".into())));
    for policy in &mut policies {
        (policy.allow_force, policy.allow_delete) = (true, true);
        (policy.committer_is_pusher, policy.no_private_addresses) = (true, true);
    }
    (f.store.set_policies(&f.credential, "repository", &policies)).unwrap();
    work.refused(
        &token,
        &format!("{old}:refs/tags/old"),
        &old,
        commit_rules::COMMITTER,
    );

    // A tag made by a private address, to a ref no rule holds and then to one
    // a rule does; the commit it is of, which the tags did not reach, was
    // committed by somebody else, and that rule is off for the tags.
    policies[1].committer_is_pusher = false;
    (f.store.set_policies(&f.credential, "repository", &policies)).unwrap();
    let tagger = [
        "-c",
        "user.name=Somebody",
        "-c",
        "user.email=hidden@example.com",
    ];
    let tagged = ["tag", "-am", "tagged", "marked", "base"];
    ok(work.path, &token, &[&tagger[..], &tagged[..]].concat());
    let tag = text(ok(work.path, &token, &["rev-parse", "marked"]));
    assert!(
        work.push(&token, "refs/tags/marked:refs/elsewhere/marked")
            .0
    );
    work.refused(
        &token,
        "refs/tags/marked",
        &tag,
        commit_rules::PRIVATE_TAGGER,
    );
    let refs = (f.store.repository_info(&f.credential, "repository"))
        .unwrap()
        .refs;
    let held: Vec<&str> = refs.keys().map(String::as_str).collect();
    let all = [
        "refs/elsewhere/marked",
        "refs/elsewhere/smuggled",
        "refs/heads/beside",
        "refs/heads/old",
    ];
    assert_eq!(held, all);
}

#[test]
#[ignore = "requires explicitly isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn a_publication_that_brings_no_object_is_held_to_the_rules_of_the_ref_it_moves() {
    let mut f = Fixture::new();
    let server = Running::start(&f);
    let token = f.token.clone();
    // the actor of the token has no account, and so no address to commit with
    rules(&mut f, "refs/heads/", true, false);
    let mut elsewhere = Payload::new("smuggled", None);
    elsewhere.publication.refs[0].name = "refs/elsewhere/smuggled".into();
    let (status, told) = published(&server, &token, &elsewhere, "smuggled");
    assert_eq!(status, 200, "{told}");
    // the same commit, which the repository holds now, for a ref under the rule
    let mut again = Payload::new("smuggled", None);
    again.publication.key.request_id = "again".into();
    let (status, told) = published(&server, &token, &again, "again");
    assert_eq!(status, 403, "{told}");
    let request = "/v1/repositories/repository/epochs/1/requests/owner/again";
    let (_, state) = server.command("GET", request, &token);
    let said = state["result"]["failure"]["message"].as_str().unwrap();
    assert_eq!(
        said,
        format!("object {}: {}", again.commit, commit_rules::COMMITTER)
    );
    let refs = (f.store.repository_info(&f.credential, "repository"))
        .unwrap()
        .refs;
    assert_eq!(refs.keys().collect::<Vec<_>>(), ["refs/elsewhere/smuggled"]);
}
