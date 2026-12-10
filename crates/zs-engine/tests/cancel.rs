//! Cancellation and pause tests against a scripted stand-in for 7-Zip.
//!
//! A real archive is either too small to cancel in time or too big to
//! build in a test, so these tests point [`Engine`] at a shell script that
//! behaves the way the interesting moments of a real run do: compute
//! silently, print a listing in pieces, start a helper process, or tick
//! away until it is stopped.  That makes every cancellation window
//! deterministic instead of a race against compression speed.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zs_engine::args::{CompressRequest, ListRequest};
use zs_engine::job::{CancelToken, Engine};
use zs_engine::EngineError;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// The fake engines are executable files written at test time.  A fork in
/// one test while another test has the script open for writing makes the
/// following exec fail with `ETXTBSY` ("Text file busy"), so the tests in
/// this file run one at a time.  Together they take a few seconds.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|error| error.into_inner())
}

/// A temporary directory holding one fake engine script.
struct Fake {
    dir: PathBuf,
    engine: Engine,
}

impl Fake {
    fn new(script: &str) -> Fake {
        let dir = std::env::temp_dir().join(format!(
            "zs-fake-engine-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create fake engine dir");
        let path = dir.join("7zz");
        fs::write(&path, format!("#!/bin/sh\nset -u\n{script}\n")).expect("write fake engine");
        let mut perms = fs::metadata(&path).expect("stat fake engine").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).expect("chmod fake engine");
        Fake {
            dir,
            engine: Engine::at(&path),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn compress_request(&self) -> CompressRequest {
        let mut request = CompressRequest::new(self.file("out.7z"));
        request.items = vec!["input.bin".to_string()];
        request.working_dir = Some(self.dir.clone());
        request
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn wait_until(mut check: impl FnMut() -> bool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    check()
}

/// The state letter from `/proc/<pid>/stat`, or `None` once it is gone.
fn process_state(pid: &str) -> Option<char> {
    let stat = fs::read_to_string(Path::new("/proc").join(pid).join("stat")).ok()?;
    // The command name is in parentheses and may contain spaces, so the
    // state is the first field after the last ')'.
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|state| state.chars().next())
}

/// A zombie is already dead for our purposes: it has no children and
/// holds no file descriptors, it only waits for its parent to reap it.
fn process_runs(pid: &str) -> bool {
    matches!(process_state(pid), Some(state) if state != 'Z' && state != 'X')
}

fn line_count(path: &Path) -> usize {
    fs::read_to_string(path)
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.display())
}

/// Cancel while the engine computes and prints nothing.
///
/// This is the case the stdout channel exists for: a compression writes
/// rarely, so a blocking read would hide the cancel flag for seconds.
#[test]
fn cancelling_reaches_a_silent_computation() {
    let _serial = serial();
    let fake = Fake::new("sleep 10");
    let token = CancelToken::new();
    let request = fake.compress_request();

    let started = Instant::now();
    let cancel_later = token.clone();
    let watcher = std::thread::spawn(move || {
        // The process must be running before the cancel can mean anything.
        std::thread::sleep(Duration::from_millis(100));
        cancel_later.cancel();
    });

    let result = fake.engine.compress(&request, &mut |_| {}, &token);
    watcher.join().expect("watcher thread");

    assert!(
        matches!(result, Err(EngineError::Cancelled)),
        "expected a cancellation, got {result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "cancellation took {:?}",
        started.elapsed()
    );
}

/// Cancel from inside the streaming callback: no further entries may be
/// handed out once the flag is set.
#[test]
fn cancelling_during_a_streamed_listing_stops_the_stream() {
    let _serial = serial();
    let fake = Fake::new(
        "printf 'Path = one.txt\\nSize = 1\\n\\n'\nsleep 0.5\n\
         printf 'Path = two.txt\\nSize = 2\\n\\n'\nsleep 10",
    );
    let token = CancelToken::new();
    let request = ListRequest::new(fake.file("fake.7z"));
    let mut seen: Vec<String> = Vec::new();
    let mut cancelled_on_first = false;

    let result = fake
        .engine
        .list_streaming(&request, &token, &mut |entries| {
            for entry in &entries {
                seen.push(entry.path.clone());
            }
            if !cancelled_on_first {
                cancelled_on_first = true;
                token.cancel();
            }
        });

    assert!(
        matches!(result, Err(EngineError::Cancelled)),
        "expected a cancellation, got {result:?}"
    );
    assert!(
        !seen.iter().any(|path| path == "two.txt"),
        "entries kept arriving after the cancel: {seen:?}"
    );
}

/// Cancelling kills the whole process group, not just the leader.
#[test]
fn cancelling_leaves_no_process_behind() {
    let _serial = serial();
    let pid_file = std::env::temp_dir().join(format!(
        "zs-cancel-helper-{}-{}.pid",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_file(&pid_file);
    let fake = Fake::new(&format!("sleep 30 &\necho $! > {}\nwait", quote(&pid_file)));
    let token = CancelToken::new();
    let request = fake.compress_request();

    let cancel_later = token.clone();
    let watcher_token = token.clone();
    let watcher = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && watcher_token.child_pid().is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Give the script a moment to start its helper.
        std::thread::sleep(Duration::from_millis(200));
        cancel_later.cancel();
    });

    let result = fake.engine.compress(&request, &mut |_| {}, &token);
    watcher.join().expect("watcher thread");

    assert!(
        matches!(result, Err(EngineError::Cancelled)),
        "expected a cancellation, got {result:?}"
    );

    let helper = fs::read_to_string(&pid_file)
        .expect("the script should have written its helper pid")
        .trim()
        .to_string();
    assert!(
        wait_until(|| !process_runs(&helper), Duration::from_secs(3)),
        "helper process {helper} survived the cancel (state: {:?})",
        process_state(&helper)
    );
    let _ = fs::remove_file(&pid_file);
}

/// Pause freezes the process group and resume lets it finish.
#[test]
fn pausing_freezes_the_process_until_it_resumes() {
    let _serial = serial();
    let log = std::env::temp_dir().join(format!(
        "zs-cancel-ticks-{}-{}.log",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_file(&log);
    let fake = Fake::new(&format!(
        "i=0\nwhile [ \"$i\" -lt 20 ]; do\n\
         echo tick >> {}\n\
         sleep 0.1\n\
         i=$((i + 1))\ndone",
        quote(&log)
    ));
    let token = CancelToken::new();
    let request = fake.compress_request();

    // Pause before the run: the first sync inside the read loop should
    // stop the child as soon as it exists.
    token.pause();
    let resume_later = token.clone();
    let watcher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        resume_later.resume();
    });

    let result = fake.engine.compress(&request, &mut |_| {}, &token);
    watcher.join().expect("watcher thread");

    assert!(result.is_ok(), "the resumed run failed: {result:?}");
    assert!(
        line_count(&log) >= 20,
        "only {} ticks were written",
        line_count(&log)
    );
    let _ = fs::remove_file(&log);
}

/// A paused run must not make progress while it is frozen.
#[test]
fn a_paused_process_does_not_advance() {
    let _serial = serial();
    let log = std::env::temp_dir().join(format!(
        "zs-cancel-paused-{}-{}.log",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_file(&log);
    let fake = Fake::new(&format!(
        "i=0\nwhile [ \"$i\" -lt 40 ]; do\n\
         echo tick >> {}\n\
         sleep 0.05\n\
         i=$((i + 1))\ndone",
        quote(&log)
    ));
    let token = CancelToken::new();
    let request = fake.compress_request();

    let watcher_token = token.clone();
    let watcher_log = log.clone();
    let watcher = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && watcher_token.child_pid().is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        watcher_token.pause();
        std::thread::sleep(Duration::from_millis(400));
        let frozen = line_count(&watcher_log);
        std::thread::sleep(Duration::from_millis(400));
        let still = line_count(&watcher_log);
        watcher_token.resume();
        (frozen, still)
    });

    let result = fake.engine.compress(&request, &mut |_| {}, &token);
    let (frozen, still) = watcher.join().expect("watcher thread");

    assert!(result.is_ok(), "the resumed run failed: {result:?}");
    assert_eq!(
        frozen, still,
        "the paused child kept writing ticks ({frozen} -> {still})"
    );
    let _ = fs::remove_file(&log);
}

/// A cancelled token stays cancelled: it is not a reusable "start/stop".
#[test]
fn a_cancelled_token_cancels_the_next_run_too() {
    let _serial = serial();
    let fake = Fake::new("sleep 10");
    let token = CancelToken::new();
    let request = fake.compress_request();

    token.cancel();
    let first = fake.engine.compress(&request, &mut |_| {}, &token);
    let second = fake.engine.compress(&request, &mut |_| {}, &token);

    assert!(matches!(first, Err(EngineError::Cancelled)), "{first:?}");
    assert!(matches!(second, Err(EngineError::Cancelled)), "{second:?}");
}

/// `Engine::at` runs the given program; the fake must really be on disk
/// and executable, which is also what the cancellation tests rely on.
#[test]
fn the_fake_engine_is_usable() {
    let _serial = serial();
    let fake = Fake::new("exit 0");
    let output = Command::new(fake.engine.path())
        .output()
        .expect("run the fake engine");
    assert_eq!(output.status.code(), Some(0));
}
