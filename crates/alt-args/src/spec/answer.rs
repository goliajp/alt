//! What the description of a type is asked, and what it answers: the
//! one function a [`Node`](super::Node) holds.

use super::{Node, Spec};

pub(super) enum Ask<'a> {
    Text,
    Typed,
    Version,
    Check(usize, &'a str),
    Preset(usize),
    Part(usize),
}

pub(super) enum Answer {
    Text(&'static str),
    Checked(Result<(), String>),
    Preset(String),
    Part(Node),
}

pub(super) fn answer<T: Spec>(ask: Ask<'_>) -> Answer {
    match ask {
        Ask::Text => Answer::Text(T::TEXT),
        Ask::Typed => Answer::Text(T::TYPED),
        Ask::Version => Answer::Text(T::VERSION),
        Ask::Check(number, value) => Answer::Checked(T::check(number, value)),
        Ask::Preset(number) => Answer::Preset(T::preset(number)),
        Ask::Part(number) => Answer::Part(T::part(number)),
    }
}
