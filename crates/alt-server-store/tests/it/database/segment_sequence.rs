//! The order the live segments of a repository are read in: each has a sequence
//! of its own, taken under the lock of the row of its repository.
use super::*;

mod published;
