//! Git object model codec.
//!
//! Parses and serializes git's core object types (blob, tree, commit, tag)
//! and computes their object ids (SHA-1 / SHA-256). This crate is
//! business-agnostic: it knows the git on-disk object format and nothing
//! about alt.

mod commit;
mod headers;
mod ident;
mod kind;
mod loose;
mod names;
mod oid;
mod tag;
mod tree;

pub use commit::Commit;
pub use headers::ObjectParseError;
pub use ident::Ident;
pub use kind::{ObjectKind, ParseKindError};
pub use loose::{LooseError, LooseStore, RawObject};
pub use names::{dot_file, unsafe_name};
pub use oid::{HashAlgo, ObjectId, ParseOidError};
pub use tag::Tag;
pub use tree::{EntryMode, MODE_DIGITS, Tree, TreeEntry};
