//! `log --json`.

use std::io::Write;

use alt_git_codec::ObjectId;
use alt_repo::Repository;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// `log --json`: `{schema_version, commits:[{oid, tree, parents, author,
/// committer, message, note_message}]}`. `author`/`committer` are the raw
/// ident lines (`Name <email> ts tz`); `message` is the full commit message,
/// `note_message` the replacement a metadata note holds (or null).
pub(crate) fn run_json(
    out: &mut impl Write,
    repo: &Repository,
    walked: impl Iterator<Item = Res<(ObjectId, Vec<u8>)>>,
) -> Res<()> {
    use crate::json::Json;
    let notes = crate::meta::Notes::of(repo)?;
    let mut commits = Vec::new();
    for item in walked {
        let (oid, data) = item?;
        let commit = alt_git_codec::Commit::parse(&data)?;
        let opt = |v: Option<&alt_bytes::BStr>| match v {
            Some(s) => Json::str(s),
            None => Json::Null,
        };
        let parents: Vec<Json> = commit.parents().map(|p| Json::str(p.to_string())).collect();
        commits.push(Json::Object(vec![
            ("oid", Json::str(oid.to_string())),
            (
                "tree",
                match commit.tree() {
                    Some(t) => Json::str(t.to_string()),
                    None => Json::Null,
                },
            ),
            ("parents", Json::Array(parents)),
            ("author", opt(commit.author())),
            ("committer", opt(commit.committer())),
            ("message", Json::str(commit.message())),
            (
                "note_message",
                crate::meta::Notes::message(&notes, repo, oid)?.map_or(Json::Null, Json::str),
            ),
        ]));
    }
    let doc = Json::Object(vec![
        ("schema_version", Json::Num(1)),
        ("commits", Json::Array(commits)),
    ]);
    doc.write(out)?;
    out.write_all(b"\n")?;
    Ok(())
}
