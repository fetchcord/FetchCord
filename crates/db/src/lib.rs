//! The icon database.
//!
//! Source of truth is a directory of TOML files, one per entry:
//! `db/<category>/<id>.toml`, with images in `db/icons/<category>/`.
//! [`compile`] validates that directory and turns it into an [`Index`], which
//! is what gets published as `index.json` and what clients load into a
//! [`Database`] for matching.

mod compile;
mod matcher;
mod schema;

pub use compile::{compile, icon_file, slugify, Problem};
pub use matcher::{build_regex, Database, LoadError};
pub use schema::{Category, Entry, EntryFile, Index, INDEX_VERSION};
