//! Single integration-test binary for alt-git-codec (one link, one process).
//! Add new integration modules here instead of new files under `tests/`.

mod corpus_sweep;
mod ident_git_interop;
mod loose_git_interop;
mod object_roundtrip;
