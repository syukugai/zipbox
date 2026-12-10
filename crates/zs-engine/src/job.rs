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
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;

use crate::args::{CompressRequest, ExtractRequest, ListRequest, SimpleRequest};
use crate::entry::ArchiveEntry;
use crate::error::EngineError;
use crate::progress::{Event, Progress, ProgressParser};
use crate::slt::SltParser;

/// The shared state of a running operation: it can be stopped, and the
/// process behind it can be paused.
#[derive(Debug, Default)]
struct TokenState {
    cancelled: AtomicBool,
    paused: AtomicBool,
    /// The process to stop or freeze; 0 before it starts.
    child: AtomicI32,
    /// What the process was last told to do about the pause.
    signalled: AtomicBool,
}

/// The handle of a running operation: stop it, pause it, resume it.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<TokenState>);

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// Linux: freezing and thawing a process.
const SIGSTOP: i32 = 19;
const SIGCONT: i32 = 18;
const SIGKILL: i32 = 9;

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// Whether both handles name the same run.
    ///
    /// The queue uses this to tell "the job that just reported" from a
    /// job the same callback already started: a handler that begins the
    /// next phase installs a new token, and the finished one must not
    /// clear it.
    pub fn same_job(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Freezes the work where it stands; [`resume`] continues it.
    pub fn pause(&self) {
        self.0.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.0.paused.store(false, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.0.paused.load(Ordering::SeqCst)
    }

    /// The process group leader behind the work, once it has started.
    ///
    /// This is for diagnostics and tests: the pid stays set after the run
    /// ends, so it must not be used to signal anything.  Pause, resume and
    /// cancel go through the token itself.
    pub fn child_pid(&self) -> Option<u32> {
        let pid = self.0.child.load(Ordering::SeqCst);
        if pid > 0 {
            Some(pid as u32)
        } else {
            None
        }
    }

    /// Remembers the process behind the work, so that pause and cancel
    /// can reach it.
    pub(crate) fn set_child(&self, pid: u32) {
        self.0.child.store(pid as i32, Ordering::SeqCst);
    }

    /// Brings the process in line with the pause flag.  The read loop
    /// calls it often: pausing is a signal, not a state 7-Zip knows.
    pub(crate) fn sync_child(&self) {
        let pid = self.0.child.load(Ordering::SeqCst);
        if pid <= 0 {
            return;
        }
        let paused = self.0.paused.load(Ordering::SeqCst);
        if paused == self.0.signalled.load(Ordering::SeqCst) {
            return;
        }
        self.0.signalled.store(paused, Ordering::SeqCst);
        // The child is a process-group leader, so the signal reaches
        // stdbuf and anything else it started.
        unsafe {
            kill(-pid, if paused { SIGSTOP } else { SIGCONT });
        }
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
                dir.join("../lib/zipbox/7zz"),
                PathBuf::from("/usr/lib/zipbox/7zz"),
                PathBuf::from("/usr/local/lib/zipbox/7zz"),
                // Where the engine sat before the program was called
                // zipbox: still useful on a machine that has not been
                // reinstalled yet.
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

    /// Lists the archive, handing out entries as the parser completes
    /// them.  The callback may run on the calling thread many times; the
    /// GUI batches them into list-store updates.
    pub fn list_streaming(
        &self,
        request: &ListRequest,
        cancel: &CancelToken,
        on_entries: &mut dyn FnMut(Vec<ArchiveEntry>),
    ) -> Result<usize, EngineError> {
        let args = request.build_args();
        let mut parser = SltParser::new();
        let output = self.run_cancellable(
            request.working_dir.as_deref(),
            &args,
            cancel,
            &mut |chunk| {
                parser.feed(chunk);
                let entries = parser.take_entries();
                if !entries.is_empty() {
                    on_entries(entries);
                }
            },
        )?;
        ensure_success(&output)?;
        parser.finish();
        let entries = parser.take_entries();
        if !entries.is_empty() {
            on_entries(entries);
        }
        Ok(parser.entry_count())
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

    /// `u` - updates entries from their files on disk.
    pub fn update(&self, request: &SimpleRequest) -> Result<CommandOutput, EngineError> {
        let output = self.run_in(
            request.working_dir.as_deref(),
            &request.update_args(),
            |_| {},
        )?;
        ensure_success(&output)?;
        Ok(output)
    }

    /// `h` - the checksum of local files.
    ///
    /// Returns only the lines that carry a hash: 7-Zip prints a banner
    /// and a table around them, and the caller shows the result as text.
    pub fn hash(
        &self,
        method: &str,
        paths: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<String, EngineError> {
        if paths.is_empty() {
            return Ok(String::new());
        }
        let mut args: Vec<OsString> = vec![
            "h".into(),
            // 26.05 wants the method attached directly: -scrcSHA256.
            format!("-scrc{method}").into(),
        ];
        args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));

        let mut stdout = Vec::new();
        let output = self.run_cancellable(None, &args, cancel, &mut |chunk| {
            stdout.extend_from_slice(chunk)
        })?;
        ensure_success(&output)?;

        let text = String::from_utf8_lossy(&stdout);
        let mut kept = String::new();
        for line in text.lines() {
            let first = line.split_whitespace().next().unwrap_or("");
            let is_hash = first.len() >= 8
                && first.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
                && first.chars().any(|c| c.is_ascii_alphanumeric());
            if is_hash {
                kept.push_str(line.trim_end());
                kept.push('\n');
            }
        }
        Ok(kept.trim_end().to_string())
    }

    /// `b` - the built-in benchmark, streaming its output as 7-Zip writes
    /// it.  The CLI buffers stdout when it is a pipe, so the run goes
    /// through `stdbuf -oL` when that helper is available; without it the
    /// same command still runs, only the report arrives at the end.
    pub fn benchmark(
        &self,
        cancel: &CancelToken,
        on_stdout: &mut dyn FnMut(&[u8]),
    ) -> Result<CommandOutput, EngineError> {
        let stdbuf_args = [
            OsString::from("-oL"),
            self.path.clone().into_os_string(),
            OsString::from("b"),
        ];
        let direct_args = [OsString::from("b")];
        let output = match self.run_cancellable_program(
            Path::new("stdbuf"),
            None,
            &stdbuf_args,
            cancel,
            on_stdout,
        ) {
            Ok(output) if output.exit_code == 0 => output,
            // 125/126/127 mean stdbuf itself could not start 7-Zip; the
            // benchmark may still run without it.
            Ok(output) if matches!(output.exit_code, 125..=127) => {
                self.run_cancellable(None, &direct_args, cancel, on_stdout)?
            }
            Ok(output) => output,
            Err(EngineError::StartFailed(_)) => {
                self.run_cancellable(None, &direct_args, cancel, on_stdout)?
            }
            Err(error) => return Err(error),
        };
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
        self.run_cancellable_program(&self.path, working_dir, args, cancel, on_stdout)
    }

    fn run_cancellable_program(
        &self,
        program: &Path,
        working_dir: Option<&Path>,
        args: &[OsString],
        cancel: &CancelToken,
        on_stdout: &mut dyn FnMut(&[u8]),
    ) -> Result<CommandOutput, EngineError> {
        let mut command = Command::new(program);
        command
            .process_group(0)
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
        cancel.set_child(child.id());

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
            cancel.sync_child();
            if cancel.is_cancelled() {
                let pid = child.id() as i32;
                unsafe {
                    kill(-pid, SIGKILL);
                }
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
        // What the engine said about it goes along: the extraction
        // window puts it in its record of failures.
        let detail = if output.stderr.trim().is_empty() {
            output.stdout.trim().to_string()
        } else {
            output.stderr.trim().to_string()
        };
        return Err(EngineError::PasswordRequired(detail));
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

#[cfg(test)]
mod tests {
    use super::CancelToken;

    #[test]
    fn token_starts_live() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        assert!(!token.is_paused());
    }

    #[test]
    fn token_stops_the_work() {
        let token = CancelToken::new();
        token.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn token_pauses_and_resumes() {
        let token = CancelToken::new();
        token.pause();
        assert!(token.is_paused());
        token.resume();
        assert!(!token.is_paused());
    }

    #[test]
    fn token_reports_no_child_before_it_starts() {
        let token = CancelToken::new();
        assert_eq!(token.child_pid(), None);
    }

    #[test]
    fn token_syncs_no_process_without_one() {
        // With no child set there is nothing to signal: it must be a
        // quiet no-op, not a crash.
        let token = CancelToken::new();
        token.pause();
        token.sync_child();
        token.resume();
        token.sync_child();
    }

    #[test]
    fn a_clone_is_the_same_run_and_a_new_token_is_not() {
        // The queue compares handles to tell whether a finished job's
        // cleanup may clear the token a callback just installed.
        let token = CancelToken::new();
        assert!(token.same_job(&token.clone()));
        assert!(!token.same_job(&CancelToken::new()));

        let clone = token.clone();
        clone.cancel();
        assert!(token.same_job(&clone));
        assert!(token.is_cancelled(), "the clone must share the state");
    }
}
