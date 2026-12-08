//! Crash reporting.
//!
//! A panic in a GTK callback otherwise disappears when the window closes:
//! the user sees the program quit and has nothing to send.  This module
//! installs a panic hook that appends the message, the location and a
//! backtrace to a log file, then lets the previous hook print as usual.
//!
//! The file lives in the cache directory, not in the settings directory:
//! deleting the settings must not hide an old crash.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Where the crash log is written.
///
/// `ZS_CRASH_LOG` overrides the location, which is also what the tests
/// and a portable build use.
pub fn crash_log_path() -> PathBuf {
    if let Some(path) = std::env::var_os("ZS_CRASH_LOG") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("zipbox").join("crash.log")
}

/// Records every panic that reaches the default hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = write_panic(&crash_log_path(), info);
        previous(info);
    }));
}

/// Appends `text` to `path`, creating the parent directories.
pub fn append(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(text.as_bytes())?;
    file.flush()
}

fn write_panic(path: &Path, info: &std::panic::PanicHookInfo<'_>) -> std::io::Result<()> {
    let message = if let Some(text) = info.payload().downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    };
    let location = info
        .location()
        .map(|place| format!("{}:{}:{}", place.file(), place.line(), place.column()))
        .unwrap_or_else(|| "unknown location".to_string());
    let text = format!(
        "\n== zipbox {} crash ==\nwhen: {}\nwhere: {}\nmessage: {}\nbacktrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        timestamp(),
        location,
        message,
        std::backtrace::Backtrace::force_capture()
    );
    append(path, &text)
}

fn timestamp() -> String {
    // No date crate in the GUI: seconds since the epoch are enough to
    // match a crash to a session, and the backtrace has the details.
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => format!("unix {}", elapsed.as_secs()),
        Err(_) => "unix unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_and_creates_the_parent() {
        let dir = std::env::temp_dir().join(format!("zs-crash-{}", std::process::id()));
        let path = dir.join("nested").join("crash.log");
        let _ = fs::remove_dir_all(&dir);
        append(&path, "first\n").unwrap();
        append(&path, "second\n").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("first"), "{text}");
        assert!(text.contains("second"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
