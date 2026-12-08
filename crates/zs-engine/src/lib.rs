//! `zs-engine` - the 7-Zip command line engine wrapper.
//!
//! Everything here talks to the official `7zz` / `7z` binary; the archive
//! format handling, encryption and compression all live there.  This crate
//! is responsible for
//!
//! * building the command lines ([`args`]),
//! * turning the console stream into progress and log events ([`progress`]),
//! * parsing the machine readable output ([`slt`]),
//! * the small file-format helpers ([`volume`]),
//! * running the binary itself ([`job`]).
//!
//! The modules are deliberately free of any UI toolkit so the same code can
//! back the GTK interface and the tests.
//!
//! # Example
//!
//! ```no_run
//! use zs_engine::slt::SltParser;
//!
//! let listing = std::fs::read("listing.txt").unwrap();
//! for entry in SltParser::parse(&listing) {
//!     println!("{} ({} bytes)", entry.path, entry.size);
//! }
//! ```

pub mod args;
pub mod entry;
pub mod error;
pub mod job;
pub mod nested;
pub mod probe;
pub mod progress;
pub mod slt;
pub mod vfs;
pub mod volume;

pub use args::{
    CompressRequest, ExtractRequest, OverwriteMode, PathMode, SimpleRequest, UpdateMode,
};
pub use entry::ArchiveEntry;
pub use error::EngineError;
pub use nested::{Materialized, NestedCache, NestedRequest, NestedStep};
pub use probe::Format;
pub use progress::{Event, Progress, ProgressParser};
pub use vfs::{ArchiveSource, Node, Source, VfsError};
pub use volume::{Scheme, VolumeSet};
