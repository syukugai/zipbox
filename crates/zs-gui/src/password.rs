//! The password prompt and what it is asking for.

use std::path::PathBuf;

use zs_engine::args::{CompressRequest, ExtractRequest, ListRequest};

use crate::jobs::Side;

/// What needs a password.
#[derive(Debug, Clone)]
pub enum PasswordRequest {
    /// Opening an archive: the header itself is encrypted.
    Open { side: Side, path: PathBuf },
    /// Listing an archive.
    List {
        side: Side,
        path: PathBuf,
        request: ListRequest,
    },
    /// Extracting an archive.
    Extract {
        request: ExtractRequest,
        target: PathBuf,
    },
    /// Writing an archive.
    Compress { request: CompressRequest },
    /// Testing an archive: encrypted entries need the password too.
    Test { path: PathBuf },
    /// A nested archive inside another archive.
    Nested { entry: String },
}

/// The answer the dialog gives back.
#[derive(Debug, Clone, Default)]
pub struct PasswordResponse {
    pub password: String,
    /// False when the user cancelled.
    pub accepted: bool,
    /// Keep this password for the rest of the session.
    pub remember: bool,
}
