//! Errors produced by the engine wrapper.

use std::fmt;
use std::path::PathBuf;

/// Everything that can go wrong while driving `7zz`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The `7zz` / `7z` binary could not be located.
    EngineNotFound,
    /// The binary was found but could not be started.
    StartFailed(String),
    /// The archive needs a password: listing or extracting failed and the
    /// output says the data or the header is encrypted.
    /// The archive needs a password, or not the one that was tried.  The
    /// payload is what the engine said about it: the record of the
    /// extraction window shows it to the user.
    PasswordRequired(String),
    /// The archive is damaged, missing, or of an unsupported type.
    OpenFailed(String),
    /// The command finished with a non-zero exit code.
    CommandFailed { exit_code: i32, stderr: String },
    /// The user cancelled the operation.
    Cancelled,
    /// A local file was expected but is not there.
    MissingFile(PathBuf),
    /// Anything else.
    Other(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::EngineNotFound => {
                write!(f, "7-Zip engine not found (7zz / 7z)")
            }
            EngineError::StartFailed(msg) => write!(f, "cannot start 7-Zip: {msg}"),
            EngineError::PasswordRequired(text) => write!(f, "password required: {text}"),
            EngineError::OpenFailed(msg) => write!(f, "cannot open archive: {msg}"),
            EngineError::CommandFailed { exit_code, stderr } => {
                write!(f, "7-Zip failed with code {exit_code}: {stderr}")
            }
            EngineError::Cancelled => write!(f, "cancelled"),
            EngineError::MissingFile(path) => {
                write!(f, "file not found: {}", path.display())
            }
            EngineError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl EngineError {
    /// True when asking the user for a password and retrying is worth it:
    /// 7-Zip reports both an encrypted header and encrypted data the same
    /// way, and a listing of an encrypted archive fails the same way an
    /// extraction does.
    pub fn is_password_related(&self) -> bool {
        match self {
            EngineError::PasswordRequired(_) => true,
            EngineError::CommandFailed { stderr, .. } => {
                let lower = stderr.to_ascii_lowercase();
                lower.contains("password") || lower.contains("encrypted")
            }
            _ => false,
        }
    }
}
