//! What a push says of each ref it was asked to push, as JSON.

use super::push_said::{Asked, Line};
use super::*;

/// Writes the outcome of a push as JSON: what the server answered to each
/// command it was sent, then the refs in `current`, which it already had
/// at the pushed value and so were not sent, then the refs of `asked`
/// refused here, which were not sent either. `sent` is the number of
/// objects and of pack bytes. A push that sent nothing has the same
/// fields.
pub(super) fn render(
    out: &mut impl Write,
    remote_name: &str,
    sent: (usize, usize),
    commands: &[alt_wire::CommandStatus],
    current: &[alt_wire::RefUpdate],
    asked: &[(Asked, Option<Line>)],
) -> Res<()> {
    use crate::json::Json;
    let (objects, pack_bytes) = sent;
    let accepted = |s: &alt_wire::CommandStatus| matches!(s, alt_wire::CommandStatus::Ok(_));
    let answered = commands.iter().map(|s| match s {
        alt_wire::CommandStatus::Ok(name) => {
            Json::Object(vec![("name", Json::str(name)), ("status", Json::str("ok"))])
        }
        alt_wire::CommandStatus::Ng { name, reason } => Json::Object(vec![
            ("name", Json::str(name)),
            ("status", Json::str("ng")),
            ("reason", Json::str(reason)),
        ]),
    });
    let unsent = current.iter().map(|u| {
        Json::Object(vec![
            ("name", Json::str(&u.name)),
            ("status", Json::str("up-to-date")),
        ])
    });
    let refused = asked.iter().filter_map(|((_, update), line)| {
        let reason = line.as_ref()?.refusal?.reason();
        Some(Json::Object(vec![
            ("name", Json::str(&update.name)),
            ("status", Json::str("rejected")),
            ("reason", Json::str(reason)),
        ]))
    });
    crate::json::emit(
        out,
        vec![
            ("remote", Json::str(remote_name)),
            ("objects", Json::Num(objects as i64)),
            ("pack_bytes", Json::Num(pack_bytes as i64)),
            (
                "refs",
                Json::Array(answered.chain(unsent).chain(refused).collect()),
            ),
            ("updated", Json::Bool(commands.iter().any(accepted))),
        ],
    )?;
    Ok(())
}
