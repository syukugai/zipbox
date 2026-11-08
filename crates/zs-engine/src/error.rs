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

    /// The part of a failed command's output that says what went wrong.
    ///
    /// A failed run writes its banner, the names it scanned and its
    /// progress - with the backspaces of the progress line - around the
    /// errors.  A dialog shows this summary instead of the whole log:
    /// the error lines are the ones the user can act on.
    pub fn summary(&self) -> String {
        match self {
            EngineError::CommandFailed { stderr, .. } => error_lines(stderr),
            EngineError::OpenFailed(text) => error_lines(text),
            other => other.to_string(),
        }
    }
}

/// Picks the error lines out of a command log, in the order 7-Zip wrote
/// them and without the duplicates of its repeated summaries.  When no
/// line reads like an error, the last lines of the log are the closest
/// to the failure.
fn error_lines(text: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        let looks_like_error = lower.contains("error")
            || lower.contains("cannot")
            || lower.contains("wrong password")
            || lower.contains("unsupported");
        if !looks_like_error {
            continue;
        }
        let line = line.trim_end();
        if !kept.contains(&line) {
            kept.push(line);
        }
        if kept.len() == 20 {
            break;
        }
    }
    if !kept.is_empty() {
        return kept.join("\n");
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(6)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::EngineError;

    #[test]
    fn summary_keeps_the_error_lines_of_a_failed_run() {
        let error = EngineError::CommandFailed {
            exit_code: 2,
            stderr: "7-Zip (z) 26.05\nScanning the drive...\n\nERROR: CRC Failed : one.bin\n\nSub items Errors: 1".to_string(),
        };
        let summary = error.summary();
        assert!(summary.contains("ERROR: CRC Failed : one.bin"));
        assert!(summary.contains("Sub items Errors: 1"));
        assert!(!summary.contains("Scanning the drive"));
        assert!(!summary.contains("7-Zip (z)"));
    }

    #[test]
    fn summary_falls_back_to_the_last_lines() {
        let error = EngineError::CommandFailed {
            exit_code: 1,
            stderr: "banner\nnote one\nnote two".to_string(),
        };
        assert_eq!(error.summary(), "banner\nnote one\nnote two");
    }
}
