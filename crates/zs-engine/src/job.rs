//! Running the 7-Zip binary.
//!
//! The engine is a separate process; this module is responsible for
//! starting it, streaming its output, and turning what it prints into
//! [`EngineError`].  Two details matter a lot:
//!
//! * **stdin is closed**.  With an open stdin 7-Zip blocks waiting for a
//!   password on the console instead of failing, and the caller hangs.
//! * **stderr is drained on a thread**.  Reading only stdout deadlocks as
//!   soon as stderr fills its pipe buffer.
//!
//! The password is passed as `-p...` on the command line, exactly like the
//! Windows 7-Zip File Manager does.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::args::{CompressRequest, ExtractRequest, ListRequest, SimpleRequest};
use crate::entry::ArchiveEntry;
use crate::error::EngineError;
use crate::progress::{Event, Progress, ProgressParser};
use crate::slt::SltParser;

/// A shared "stop" flag for a running operation.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What a finished command produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Summary of an extraction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractReport {
    pub output: CommandOutput,
    /// Last progress seen, if any.
    pub last_progress: Option<Progress>,
}

/// The 7-Zip executable and the operations it supports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    path: PathBuf,
}

impl Engine {
    /// Uses an explicit binary; the path must exist.
    pub fn at(path: impl Into<PathBuf>) -> Engine {
        Engine { path: path.into() }
    }

    /// Looks for the engine in this order:
    ///
    /// 1. `$SEVENZIP_GUI_BINARY`
    /// 2. the binary bundled with the application
    /// 3. `7zz`, `7z`, `7za`, `7zr` on `$PATH`
    /// 4. `/usr/lib/7zip/7z` (Ubuntu's wrapper target)
    pub fn detect() -> Result<Engine, EngineError> {
        if let Some(path) = std::env::var_os("SEVENZIP_GUI_BINARY") {
            let candidate = PathBuf::from(path);
            if candidate.is_file() {
                return Ok(Engine::at(candidate));
            }
        }

        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            for candidate in [
                dir.join("7zz"),
                dir.join("../lib/7zipshell/7zz"),
                PathBuf::from("/usr/lib/7zipshell/7zz"),
                PathBuf::from("/usr/local/lib/7zipshell/7zz"),
            ] {
                if candidate.is_file() {
                    return Ok(Engine::at(candidate));
                }
            }
        }

        for name in ["7zz", "7z", "7za", "7zr"] {
            if let Some(found) = which(name) {
                return Ok(Engine::at(found));
            }
        }

        let ubuntu = PathBuf::from("/usr/lib/7zip/7z");
        if ubuntu.is_file() {
            return Ok(Engine::at(ubuntu));
        }

        Err(EngineError::EngineNotFound)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The version string from the banner, e.g. `"26.05"`.
    pub fn version(&self) -> Result<String, EngineError> {
        let output = self.run(&[], |_| {})?;
        let text = output.stdout;

        let start = text
            .find("7-Zip")
            .ok_or_else(|| EngineError::Other("no version banner in 7-Zip output".to_string()))?;
        // Skip past the word "7-Zip": its leading 7 is not the version.
        let digits = &text[start + "7-Zip".len()..];
        let offset = digits
            .find(|c: char| c.is_ascii_digit())
            .ok_or_else(|| EngineError::Other("no version number in 7-Zip output".to_string()))?;
        let digits = &digits[offset..];
        let end = digits
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(digits.len());
        Ok(digits[..end].trim_end_matches('.').to_string())
    }

    /// Lists the archive; an encrypted header needs `password`.
    pub fn list(&self, request: &ListRequest) -> Result<Vec<ArchiveEntry>, EngineError> {
        let args = request.build_args();
        let mut parser = SltParser::new();
        let output = self.run_in(request.working_dir.as_deref(), &args, |chunk| {
            parser.feed(chunk)
        })?;
        ensure_success(&output)?;
        parser.finish();
        Ok(parser.take_entries())
    }

    /// Extracts the archive, reporting progress as it goes.
    pub fn extract(
        &self,
        request: &ExtractRequest,
        on_progress: &mut dyn FnMut(&Progress),
        cancel: &CancelToken,
    ) -> Result<ExtractReport, EngineError> {
        let args = request.build_args();
        let mut progress = ProgressParser::new();
        let mut last = None;

        let mut handler = |chunk: &[u8]| {
            for event in progress.feed(chunk) {
                if let Event::Progress(update) = event {
                    on_progress(&update);
                    last = Some(update);
                }
            }
        };
        let output =
            self.run_cancellable(request.working_dir.as_deref(), &args, cancel, &mut handler)?;

        ensure_success(&output)?;
        Ok(ExtractReport {
            output,
            last_progress: last,
        })
    }

    /// Adds or updates the archive (`a` / `u` / freshen / synchronize).
    pub fn compress(
        &self,
        request: &CompressRequest,
        on_progress: &mut dyn FnMut(&Progress),
        cancel: &CancelToken,
    ) -> Result<CommandOutput, EngineError> {
        let args = request.build_args();
        let mut progress = ProgressParser::new();
        let mut handler = |chunk: &[u8]| {
            for event in progress.feed(chunk) {
                if let Event::Progress(update) = event {
                    on_progress(&update);
                }
            }
        };
        let output =
            self.run_cancellable(request.working_dir.as_deref(), &args, cancel, &mut handler)?;
        ensure_success(&output)?;
        Ok(output)
    }

    /// `t` - checks that the archive can be read.
    pub fn test(&self, request: &SimpleRequest) -> Result<CommandOutput, EngineError> {
        let output = self.run_in(request.working_dir.as_deref(), &request.test_args(), |_| {})?;
        ensure_success(&output)?;
        Ok(output)
    }

    /// `d` - removes entries from the archive.
    pub fn delete(&self, request: &SimpleRequest) -> Result<CommandOutput, EngineError> {
        let output = self.run_in(
            request.working_dir.as_deref(),
            &request.delete_args(),
            |_| {},
        )?;
        ensure_success(&output)?;
        Ok(output)
    }

    /// `rn` - renames entries inside the archive.
    pub fn rename(&self, request: &SimpleRequest) -> Result<CommandOutput, EngineError> {
        let output = self.run_in(
            request.working_dir.as_deref(),
            &request.rename_args(),
            |_| {},
        )?;
        ensure_success(&output)?;
        Ok(output)
    }

    /// Runs a command, forwarding stdout in chunks to `on_stdout`.
    ///
    /// A non-zero exit code is returned in [`CommandOutput`]; only a
    /// failure to start is an error here, so the caller can inspect the
    /// message.
    /// Runs a command in `working_dir`, forwarding stdout in chunks.
    pub fn run_in(
        &self,
        working_dir: Option<&Path>,
        args: &[OsString],
        on_stdout: impl FnMut(&[u8]),
    ) -> Result<CommandOutput, EngineError> {
        self.run_cancellable(working_dir, args, &CancelToken::new(), &mut { on_stdout })
    }

    fn run(
        &self,
        args: &[OsString],
        on_stdout: impl FnMut(&[u8]),
    ) -> Result<CommandOutput, EngineError> {
        self.run_in(None, args, on_stdout)
    }

    fn run_cancellable(
        &self,
        working_dir: Option<&Path>,
        args: &[OsString],
        cancel: &CancelToken,
        on_stdout: &mut dyn FnMut(&[u8]),
    ) -> Result<CommandOutput, EngineError> {
        let mut command = Command::new(&self.path);
        command
            .args(args)
            // Relative item names resolve against this directory.
            .current_dir(working_dir.unwrap_or(Path::new(".")))
            // stdin MUST be closed: 7-Zip otherwise waits for a password
            // on the console and the caller hangs forever.
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command
            .spawn()
            .map_err(|error| EngineError::StartFailed(error.to_string()))?;

        // Drain stderr on its own thread: a pipe has a limited buffer and
        // reading only stdout deadlocks on a chatty failure.
        let mut stderr_pipe = child.stderr.take().expect("piped stderr");
        let stderr_thread = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stderr_pipe.read_to_end(&mut buffer);
            buffer
        });

        // stdout is read on its own thread as well: a blocking read in
        // this loop would keep the cancel flag from being noticed while
        // the command computes (a compression writes rarely).  The chunks
        // come back over a channel that is polled with a timeout.
        let (sender, receiver) = std::sync::mpsc::channel::<Vec<u8>>();
        let mut stdout_pipe = child.stdout.take().expect("piped stdout");
        let stdout_thread = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match stdout_pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => {
                        buffer.extend_from_slice(&chunk[..count]);
                        if sender.send(chunk[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            buffer
        });

        loop {
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                // The pipes close with the process; the readers finish
                // and the join collects what is left.
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(EngineError::Cancelled);
            }

            match receiver.recv_timeout(std::time::Duration::from_millis(50)) {
                Ok(chunk) => on_stdout(&chunk),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        let status = child
            .wait()
            .map_err(|error| EngineError::Other(error.to_string()))?;
        let stdout_buffer = stdout_thread.join().unwrap_or_default();
        let stderr_bytes = stderr_thread.join().unwrap_or_default();

        Ok(CommandOutput {
            stdout: String::from_utf8_lossy(&stdout_buffer).into_owned(),
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
            exit_code: status.code().unwrap_or(-1),
        })
    }
}

/// Turns a failed command into the error the caller can react to.  An
/// encrypted header and encrypted data look the same to 7-Zip, so both
/// become [`EngineError::PasswordRequired`].
fn ensure_success(output: &CommandOutput) -> Result<(), EngineError> {
    if output.exit_code == 0 {
        return Ok(());
    }

    let combined = format!("{}\n{}", output.stdout, output.stderr);
    let lower = combined.to_ascii_lowercase();
    if lower.contains("password") || lower.contains("encrypted") {
        return Err(EngineError::PasswordRequired);
    }
    if lower.contains("no such file") || lower.contains("cannot open") {
        return Err(EngineError::OpenFailed(combined.trim().to_string()));
    }

    Err(EngineError::CommandFailed {
        exit_code: output.exit_code,
        stderr: combined.trim().to_string(),
    })
}

/// `which` for a few well known names, without an external crate.
fn which(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

impl EngineError {
    /// Helper for callers that only care whether the engine is there.
    pub fn is_not_found(&self) -> bool {
        matches!(self, EngineError::EngineNotFound)
    }
}
