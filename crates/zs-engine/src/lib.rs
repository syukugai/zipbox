//! `zs-engine` - the 7-Zip command line engine wrapper.
//!
//! Everything here talks to the official `7zz` / `7z` binary; the archive
//! format handling, encryption and compression all live there.  This crate
//! is responsible for
//!
//! * building the command lines ([`job`]),
//! * parsing the machine readable output ([`slt`]),
//! * the small file-format helpers ([`volume`]).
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

pub mod entry;
pub mod error;
pub mod slt;
pub mod volume;

pub use entry::ArchiveEntry;
pub use error::EngineError;

// Placeholder for the next step: process handling (compress / extract /
// test / delete / rename) with the password retry contract.
// pub mod job;
