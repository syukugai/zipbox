//! End-to-end tests against the real 7-Zip binary.
//!
//! These are the specification of the engine layer: they run the same
//! commands the Qt version ran and check the same outcomes.

use std::fs;
use std::path::{Path, PathBuf};

use zs_engine::args::{
    CompressRequest, ExtractRequest, ListRequest, OverwriteMode, SimpleRequest, UpdateMode,
};
use zs_engine::job::{CancelToken, Engine};
use zs_engine::EngineError;

/// A scratch directory removed when the test ends.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> WorkDir {
        let dir = std::env::temp_dir().join(format!(
            "zs-engine-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        WorkDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file and returns its full path.
    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        path
    }

    fn sub(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn engine() -> Engine {
    Engine::detect().expect("7-Zip engine not found on this system")
}

fn entry_names(engine: &Engine, archive: &Path) -> Vec<String> {
    let request = ListRequest::new(archive);
    let entries = engine.list(&request).expect("listing failed");
    entries.into_iter().map(|e| e.path).collect()
}

#[test]
fn engine_is_found_and_reports_a_version() {
    let engine = engine();
    let version = engine.version().expect("no version");
    assert!(!version.is_empty(), "empty version string");
    // Something like "23.01" or "26.05".
    assert!(version.contains('.'), "unexpected version: {version}");
}

#[test]
fn compress_list_extract_round_trip() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("src/hello.txt", "hello 7z-gui\n");
    work.write("src/sub/note.bin", "nested content\n");

    let archive = work.path().join("out.7z");
    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["src".to_string()];
    compress.working_dir = Some(work.path().to_path_buf());

    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .expect("compress failed");

    let names = entry_names(&engine, &archive);
    assert!(
        names.iter().any(|n| n.ends_with("hello.txt")),
        "missing hello.txt in {names:?}"
    );
    assert!(
        names.iter().any(|n| n.ends_with("note.bin")),
        "missing note.bin in {names:?}"
    );

    let out = work.sub("out");
    let mut extract = ExtractRequest::new(&archive, &out);
    extract.restore_paths = true;
    engine
        .extract(&extract, &mut |_| {}, &CancelToken::new())
        .expect("extract failed");

    let extracted = out.join("src/hello.txt");
    assert_eq!(
        fs::read_to_string(&extracted).unwrap(),
        "hello 7z-gui\n",
        "content differs after the round trip"
    );
}

#[test]
fn password_is_needed_to_list_an_encrypted_header() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("secret.txt", "top secret\n");
    let archive = work.path().join("locked.7z");

    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["secret.txt".to_string()];
    compress.password = "hunter2".to_string();
    compress.encrypt_names = true;
    compress.working_dir = Some(work.path().to_path_buf());

    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .expect("compress failed");

    // Without a password the header cannot even be listed.
    let no_password = ListRequest::new(&archive);
    let error = engine.list(&no_password).expect_err("listing should fail");
    assert!(
        error.is_password_related(),
        "expected a password error, got {error:?}"
    );

    // With the password the listing works.
    let mut with_password = ListRequest::new(&archive);
    with_password.password = "hunter2".to_string();
    let entries = engine.list(&with_password).expect("listing with password");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].encrypted, "entry should be marked encrypted");

    // Extraction needs the password too.
    let out = work.sub("out");
    let mut wrong = ExtractRequest::new(&archive, &out);
    wrong.password = "nope".to_string();
    let error = engine
        .extract(&wrong, &mut |_| {}, &CancelToken::new())
        .expect_err("extract with the wrong password should fail");
    assert!(error.is_password_related(), "got {error:?}");

    let mut right = ExtractRequest::new(&archive, &out);
    right.password = "hunter2".to_string();
    engine
        .extract(&right, &mut |_| {}, &CancelToken::new())
        .expect("extract with the password");
    assert_eq!(
        fs::read_to_string(out.join("secret.txt")).unwrap(),
        "top secret\n"
    );
}

#[test]
fn freshen_only_updates_files_already_in_the_archive() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("old/keep.txt", "old\n");
    work.write("old/gone.txt", "gone\n");
    work.write("new/keep.txt", "new\n");
    work.write("new/new.txt", "brand new\n");

    let archive = work.path().join("modes.7z");
    let mut base = CompressRequest::new(&archive);
    base.items = vec!["keep.txt".to_string(), "gone.txt".to_string()];
    base.working_dir = Some(work.path().join("old"));
    base.level = 0;
    engine
        .compress(&base, &mut |_| {}, &CancelToken::new())
        .expect("compress failed");

    let mut freshen = CompressRequest::new(&archive);
    freshen.update_mode = UpdateMode::Freshen;
    freshen.items = vec!["keep.txt".to_string(), "new.txt".to_string()];
    freshen.working_dir = Some(work.path().join("new"));
    freshen.level = 0;
    engine
        .compress(&freshen, &mut |_| {}, &CancelToken::new())
        .expect("freshen failed");

    let names = entry_names(&engine, &archive);
    assert!(names.contains(&"keep.txt".to_string()), "{names:?}");
    assert!(
        !names.contains(&"new.txt".to_string()),
        "freshen must not add new files: {names:?}"
    );
    assert!(names.contains(&"gone.txt".to_string()), "{names:?}");
}

#[test]
fn delete_and_rename_change_the_archive() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("src/one.txt", "1\n");
    work.write("src/two.txt", "2\n");
    let archive = work.path().join("edit.7z");

    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["one.txt".to_string(), "two.txt".to_string()];
    compress.working_dir = Some(work.path().join("src"));
    eprintln!(
        "DEBUG cwd={:?} exists={}",
        compress.working_dir,
        work.path().join("src").is_dir()
    );
    eprintln!(
        "DEBUG files={:?}",
        std::fs::read_dir(work.path().join("src"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>()
    );
    eprintln!(
        "DEBUG out={:?}",
        engine
            .compress(&compress, &mut |_| {}, &CancelToken::new())
            .map(|o| (o.exit_code, o.stdout.len(), o.stderr.clone()))
    );
    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .expect("compress failed");

    let rename = SimpleRequest {
        archive: archive.clone(),
        items: vec!["one.txt".to_string()],
        renames: vec!["uno.txt".to_string()],
        ..SimpleRequest::default()
    };
    eprintln!(
        "DEBUG rename out={:?}",
        engine
            .rename(&rename)
            .map(|o| (o.exit_code, o.stderr.clone()))
    );
    eprintln!(
        "DEBUG raw={:?}",
        engine
            .run_in(
                None,
                &zs_engine::args::ListRequest::new(&archive).build_args(),
                |_| {}
            )
            .unwrap()
            .stdout
    );
    eprintln!(
        "DEBUG names after rename={:?}",
        entry_names(&engine, &archive)
    );

    let names = entry_names(&engine, &archive);
    assert!(names.contains(&"uno.txt".to_string()), "{names:?}");
    assert!(!names.contains(&"one.txt".to_string()), "{names:?}");

    let delete = SimpleRequest {
        archive: archive.clone(),
        items: vec!["uno.txt".to_string()],
        ..SimpleRequest::default()
    };
    engine.delete(&delete).expect("delete failed");

    let names = entry_names(&engine, &archive);
    assert!(!names.contains(&"uno.txt".to_string()), "{names:?}");
    assert!(names.contains(&"two.txt".to_string()), "{names:?}");
}

#[test]
fn memory_limit_and_absolute_paths_reach_the_engine() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("data/payload.txt", "some compressible text\n");
    let archive = work.path().join("opts.7z");

    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["payload.txt".to_string()];
    compress.working_dir = Some(work.path().join("data"));
    compress.memory_limit = "1g".to_string();
    compress.extra = vec!["-mmt=1".to_string()];
    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .expect("compress with a memory limit failed");

    let mut absolute = CompressRequest::new(work.path().join("abs.7z"));
    absolute.items = vec![work
        .path()
        .join("data/payload.txt")
        .to_string_lossy()
        .into_owned()];
    absolute.path_mode = zs_engine::PathMode::Absolute;
    engine
        .compress(&absolute, &mut |_| {}, &CancelToken::new())
        .expect("compress with -spf failed");

    let names = entry_names(&engine, &work.path().join("abs.7z"));
    assert!(
        names.iter().any(|n| n.contains("payload.txt")),
        "absolute path not stored: {names:?}"
    );
}

#[test]
fn overwrite_modes_work() {
    let work = WorkDir::new();
    let engine = engine();

    work.write("src/a.txt", "first\n");
    let archive = work.path().join("ow.7z");
    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["a.txt".to_string()];
    compress.working_dir = Some(work.path().join("src"));
    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .expect("compress failed");

    let out = work.sub("out");
    fs::write(out.join("a.txt"), "already here\n").unwrap();

    // Skip keeps the file on disk untouched.
    let mut skip = ExtractRequest::new(&archive, &out);
    skip.overwrite = OverwriteMode::Skip;
    engine
        .extract(&skip, &mut |_| {}, &CancelToken::new())
        .expect("extract failed");
    assert_eq!(
        fs::read_to_string(out.join("a.txt")).unwrap(),
        "already here\n"
    );

    // Overwrite replaces it.
    let mut overwrite = ExtractRequest::new(&archive, &out);
    overwrite.overwrite = OverwriteMode::Overwrite;
    engine
        .extract(&overwrite, &mut |_| {}, &CancelToken::new())
        .expect("extract failed");
    assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "first\n");
}

#[test]
fn a_missing_archive_is_an_open_error() {
    let engine = engine();
    let request = ListRequest::new("/nonexistent/nowhere.7z");
    let error = engine.list(&request).expect_err("should fail");
    assert!(
        !error.is_password_related(),
        "a missing archive is not a password problem: {error:?}"
    );
}

#[test]
fn cancelling_stops_the_run() {
    let work = WorkDir::new();
    let engine = engine();

    // Something big enough that cancellation lands while it runs.
    let mut big = String::new();
    for i in 0..200_000 {
        big.push_str(&format!("line {i} of padding to compress slowly\\n"));
    }
    work.write("big.txt", &big);

    let archive = work.path().join("cancel.7z");
    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["big.txt".to_string()];
    compress.working_dir = Some(work.path().to_path_buf());

    let token = CancelToken::new();
    token.cancel(); // already cancelled before it starts

    let result = engine.compress(&compress, &mut |_| {}, &token);
    assert!(
        matches!(result, Err(EngineError::Cancelled)),
        "expected a cancellation, got {result:?}"
    );
}

#[test]
fn hashes_local_files() {
    let work = WorkDir::new();
    let engine = engine();
    let file = work.write("hello.txt", "hello\n");
    let text = engine.hash("SHA256", &[file], &CancelToken::new()).unwrap();
    let first = text.split_whitespace().next().unwrap_or("");
    assert_eq!(first.len(), 64, "not a SHA-256: {text:?}");
    assert!(first.chars().all(|c| c.is_ascii_hexdigit()), "{text:?}");
}

#[test]
fn update_replaces_one_entry_from_disk() {
    let work = WorkDir::new();
    let engine = engine();
    work.write("one.txt", "old");
    work.write("two.txt", "keep");
    let archive = work.path().join("update.7z");
    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["one.txt".to_string(), "two.txt".to_string()];
    compress.working_dir = Some(work.path().to_path_buf());
    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .unwrap();

    work.write("one.txt", "new contents");
    let request = SimpleRequest {
        archive: archive.clone(),
        items: vec!["one.txt".to_string()],
        password: String::new(),
        working_dir: Some(work.path().to_path_buf()),
        work_dir: None,
        ..SimpleRequest::default()
    };
    engine.update(&request).unwrap();

    let entries = engine.list(&ListRequest::new(&archive)).unwrap();
    let one = entries
        .iter()
        .find(|entry| entry.path == "one.txt")
        .unwrap();
    assert_eq!(one.size, "new contents".len() as u64);
}

#[test]
fn streaming_list_hands_out_every_entry() {
    let work = WorkDir::new();
    let engine = engine();
    work.write("one.txt", "one");
    work.write("sub/two.txt", "two");
    let archive = work.path().join("stream.7z");
    let mut compress = CompressRequest::new(&archive);
    compress.items = vec!["one.txt".to_string(), "sub/two.txt".to_string()];
    compress.working_dir = Some(work.path().to_path_buf());
    engine
        .compress(&compress, &mut |_| {}, &CancelToken::new())
        .unwrap();

    let mut seen = 0;
    let mut batches = 0;
    let count = engine
        .list_streaming(
            &ListRequest::new(&archive),
            &CancelToken::new(),
            &mut |entries| {
                batches += 1;
                seen += entries.len();
            },
        )
        .unwrap();
    assert_eq!(seen, count);
    assert!(count >= 2, "{count}");
    assert!(batches >= 1);
}
