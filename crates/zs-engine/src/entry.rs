//! One entry of an archive listing.
//!
//! The fields mirror what `7z l -slt -ba` reports; not every format fills
//! every field (a tar listing has `Mode`, a 7z listing has `Attributes`).

use chrono::NaiveDateTime;

/// A file, directory or link stored inside an archive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Full path inside the archive, e.g. `docs/guide.txt`.
    pub path: String,
    /// Last component of [`Self::path`], e.g. `guide.txt`.
    pub name: String,
    /// Everything before the last `/` of [`Self::path`], empty at the root.
    pub parent_path: String,

    pub entry_type: String,
    /// 7-Zip attribute flags, e.g. `A -rw-rw-r--`.
    pub attributes: String,
    /// POSIX mode, e.g. `drwxr-xr-x` (tar and other unix formats).
    pub mode: String,
    pub crc: String,
    /// Compression method, e.g. `LZMA2:12 7zAES:19`.
    pub method: String,
    pub comment: String,
    pub sym_link_target: String,
    pub hard_link_target: String,

    pub size: u64,
    pub packed_size: u64,
    /// False when the format does not report a packed size at all.
    pub packed_known: bool,

    pub modified: Option<NaiveDateTime>,
    pub created: Option<NaiveDateTime>,
    pub accessed: Option<NaiveDateTime>,

    pub is_dir: bool,
    pub is_sym_link: bool,
    pub is_hard_link: bool,
    /// True for entries stored with a password (header or data).
    pub encrypted: bool,
    /// Solid block index; -1 when the listing does not report one.
    pub block: i32,
}

impl ArchiveEntry {
    /// The parser drops noise blocks (totals, separators) by leaving the
    /// path empty, so only entries with a path are real.
    pub fn is_valid(&self) -> bool {
        !self.path.is_empty()
    }

    /// Modification time in nanoseconds since the epoch; 0 when unknown.
    pub fn modified_nanos(&self) -> i64 {
        self.modified
            .and_then(|time| time.and_utc().timestamp_nanos_opt())
            .unwrap_or(0)
    }
}
