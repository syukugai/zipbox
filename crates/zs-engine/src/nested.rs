//! Nested archive materialization.
//!
//! `7zz` cannot read an archive that sits inside another archive: it has
//! no random access and no way to list an entry in place.  The only
//! reliable route is to extract the inner archive to a temporary file
//! and open that file.  This module owns that cache, so the GUI does not
//! have to invent paths and clean-up rules.
//!
//! The cache is keyed by the outer file's identity (path, size and
//! modification time), the entry names and a fingerprint of the
//! passwords.  A changed outer archive therefore cannot serve a stale
//! inner one, and the password itself never reaches the disk.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::args::{ExtractRequest, OverwriteMode};
use crate::error::EngineError;
use crate::job::{CancelToken, Engine};
use crate::vfs::{split_entry_path, VfsError};

/// One archive inside its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestedStep {
    /// The entry path inside the archive above it.
    pub entry: String,
    /// The password of this inner archive; often the same as the outer.
    pub password: String,
}

/// The whole chain: the top archive and the entries that lead inward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestedRequest {
    pub root: PathBuf,
    pub root_password: String,
    pub steps: Vec<NestedStep>,
}

/// A materialized inner archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Materialized {
    /// The file 7-Zip should read.
    pub file: PathBuf,
    /// What the path bar shows, e.g. `outer.7z/inner.zip`.
    pub label: String,
}

#[derive(Debug)]
pub enum NestedError {
    Io(io::Error),
    Engine(EngineError),
    UnsafePath(VfsError),
    Missing(PathBuf),
    TooDeep(usize),
    Password { step: usize, entry: String },
}

impl std::fmt::Display for NestedError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NestedError::Io(error) => write!(formatter, "{error}"),
            NestedError::Engine(error) => write!(formatter, "{error}"),
            NestedError::UnsafePath(error) => write!(formatter, "unsafe entry: {error}"),
            NestedError::Missing(path) => {
                write!(
                    formatter,
                    "the inner archive was not extracted: {}",
                    path.display()
                )
            }
            NestedError::TooDeep(depth) => {
                write!(
                    formatter,
                    "the archive is nested {depth} levels deep (limit 8)"
                )
            }
            NestedError::Password { entry, .. } => {
                write!(formatter, "password required for {entry}")
            }
        }
    }
}

impl std::error::Error for NestedError {}

impl From<io::Error> for NestedError {
    fn from(error: io::Error) -> Self {
        NestedError::Io(error)
    }
}

impl From<EngineError> for NestedError {
    fn from(error: EngineError) -> Self {
        NestedError::Engine(error)
    }
}

impl From<VfsError> for NestedError {
    fn from(error: VfsError) -> Self {
        NestedError::UnsafePath(error)
    }
}

/// The on-disk cache of extracted inner archives.
#[derive(Debug, Clone)]
pub struct NestedCache {
    root: PathBuf,
    max_bytes: u64,
}

impl NestedCache {
    pub fn new(root: impl Into<PathBuf>, max_bytes: u64) -> Self {
        NestedCache {
            root: root.into(),
            max_bytes,
        }
    }

    /// `$XDG_CACHE_HOME/zipbox/nested`, 2 GiB by default.
    pub fn from_env() -> Self {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        let megabytes = std::env::var("ZIPBOX_NESTED_CACHE_MB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(2048);
        NestedCache::new(
            base.join("zipbox").join("nested"),
            megabytes.saturating_mul(1024 * 1024),
        )
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Overrides the limit; a zero value keeps the default.
    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        if max_bytes > 0 {
            self.max_bytes = max_bytes;
        }
        self
    }

    /// Extracts every step and returns the innermost file.
    ///
    /// The outer archive is opened first; each extracted entry becomes
    /// the input of the next step.  The returned label keeps the user's
    /// view (`outer.7z/inner.zip/deep.7z`) even though the file lives in
    /// the cache.
    pub fn materialize(
        &self,
        engine: &Engine,
        request: &NestedRequest,
        cancel: &CancelToken,
        on_progress: &mut dyn FnMut(&crate::progress::Progress),
    ) -> Result<Materialized, NestedError> {
        if request.steps.len() > 8 {
            return Err(NestedError::TooDeep(request.steps.len()));
        }

        // Refuse a hostile entry before creating anything.
        for step in &request.steps {
            let parts = split_entry_path(&step.entry)?;
            if parts.is_empty() {
                return Err(NestedError::UnsafePath(VfsError::Empty));
            }
        }

        // Make room before writing: pruning after the extraction could
        // delete the file the caller is about to open when it alone is
        // larger than the limit.
        self.prune()?;

        let key = cache_key(request);
        let key_dir = self.root.join(&key);
        fs::create_dir_all(&self.root)?;

        // A failed or cancelled run may have written part of an inner
        // archive.  That file is never used (the next run extracts over
        // it), but it holds disk until the LRU prunes it, so the whole
        // key directory goes away with the error.
        let outcome = Self::extract_steps(engine, request, cancel, on_progress, &key_dir);
        if outcome.is_err() {
            let _ = fs::remove_dir_all(&key_dir);
        }
        outcome
    }

    fn extract_steps(
        engine: &Engine,
        request: &NestedRequest,
        cancel: &CancelToken,
        on_progress: &mut dyn FnMut(&crate::progress::Progress),
        key_dir: &Path,
    ) -> Result<Materialized, NestedError> {
        let mut current = request.root.clone();
        let mut label = request.root.display().to_string();
        let mut last = current.clone();

        for (index, step) in request.steps.iter().enumerate() {
            let directory = key_dir.join(index.to_string());
            fs::create_dir_all(&directory)?;
            // 7-Zip keeps the directory part of the entry, so the file
            // lands at `<cache>/<entry>`, not at its base name.
            split_entry_path(&step.entry)?;
            let destination = directory.join(&step.entry);

            if !destination.is_file() {
                let mut extract = ExtractRequest::new(&current, &directory);
                extract.items = vec![step.entry.clone()];
                extract.password = password_for(step, &request.root_password);
                extract.overwrite = OverwriteMode::Overwrite;
                if let Err(error) = engine.extract(&extract, on_progress, cancel) {
                    if error.is_password_related() {
                        return Err(NestedError::Password {
                            step: index,
                            entry: step.entry.clone(),
                        });
                    }
                    return Err(NestedError::Engine(error));
                }
            }

            if !destination.is_file() {
                return Err(NestedError::Missing(destination));
            }
            current = destination;
            label.push('/');
            label.push_str(&step.entry);
            last = current.clone();
        }

        Ok(Materialized { file: last, label })
    }

    /// Removes the oldest cache directories until `max_bytes` is met.
    pub fn prune(&self) -> io::Result<()> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };

        let mut dirs = Vec::new();
        let mut total = 0u64;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let size = directory_size(&path);
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(UNIX_EPOCH);
            total += size;
            dirs.push((modified, size, path));
        }

        if total <= self.max_bytes {
            return Ok(());
        }

        dirs.sort_by_key(|(modified, _, _)| *modified);
        for (_, size, path) in dirs {
            if total <= self.max_bytes {
                break;
            }
            if fs::remove_dir_all(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
        Ok(())
    }
}

fn password_for(step: &NestedStep, root_password: &str) -> String {
    if step.password.is_empty() {
        root_password.to_string()
    } else {
        step.password.clone()
    }
}

fn cache_key(request: &NestedRequest) -> String {
    let mut text = String::new();
    text.push_str(&request.root.display().to_string());
    if let Ok(meta) = fs::metadata(&request.root) {
        text.push('|');
        text.push_str(&meta.len().to_string());
        if let Ok(modified) = meta.modified() {
            if let Ok(since) = modified.duration_since(UNIX_EPOCH) {
                text.push('|');
                text.push_str(&since.as_nanos().to_string());
            }
        }
    }
    for step in &request.steps {
        text.push('|');
        text.push_str(&step.entry);
        text.push('|');
        text.push_str(&fnv(&password_for(step, &request.root_password)).to_string());
    }
    format!("{:016x}", fnv(&text))
}

fn fnv(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn directory_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.metadata() {
            Ok(meta) if meta.is_dir() => total += directory_size(&path),
            Ok(meta) => total += meta.len(),
            Err(_) => {}
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(root: &str, entries: &[&str]) -> NestedRequest {
        NestedRequest {
            root: PathBuf::from(root),
            root_password: String::new(),
            steps: entries
                .iter()
                .map(|entry| NestedStep {
                    entry: (*entry).to_string(),
                    password: String::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn the_key_is_stable_and_password_sensitive() {
        let one = request("/tmp/a.7z", &["inner.zip"]);
        let two = request("/tmp/a.7z", &["inner.zip"]);
        assert_eq!(cache_key(&one), cache_key(&two));

        let mut locked = one.clone();
        locked.root_password = "secret".to_string();
        assert_ne!(cache_key(&one), cache_key(&locked));
    }

    #[test]
    fn the_label_keeps_the_user_view() {
        let cache = NestedCache::new("/tmp/zs-nested-test", 64 * 1024 * 1024);
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = std::env::temp_dir().join(format!("zs-nested-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("a.txt"), b"hello").unwrap();
        let inner = base.join("inner.zip");
        let outer = base.join("outer.zip");
        let status = std::process::Command::new(engine.path())
            .arg("a")
            .arg("-bso0")
            .arg("-bsp0")
            .arg(&inner)
            .arg("a.txt")
            .current_dir(&base)
            .status()
            .unwrap();
        assert!(status.success());
        let status = std::process::Command::new(engine.path())
            .arg("a")
            .arg("-bso0")
            .arg("-bsp0")
            .arg(&outer)
            .arg("inner.zip")
            .current_dir(&base)
            .status()
            .unwrap();
        assert!(status.success());

        let request = NestedRequest {
            root: outer,
            root_password: String::new(),
            steps: vec![NestedStep {
                entry: "inner.zip".to_string(),
                password: String::new(),
            }],
        };
        let done = cache
            .materialize(&engine, &request, &CancelToken::new(), &mut |_| {})
            .unwrap();
        assert!(done.file.is_file(), "{}", done.file.display());
        assert!(
            done.label.ends_with("outer.zip/inner.zip"),
            "{}",
            done.label
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(cache.root());
    }

    #[test]
    fn three_levels_materialize_in_order() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = std::env::temp_dir().join(format!("zs-nested-3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("deep.txt"), b"deep").unwrap();

        let make = |archive: &str, entry: &str| {
            let status = std::process::Command::new(engine.path())
                .arg("a")
                .arg("-bso0")
                .arg("-bsp0")
                .arg(base.join(archive))
                .arg(entry)
                .current_dir(&base)
                .status()
                .unwrap();
            assert!(status.success());
        };
        make("deep.zip", "deep.txt");
        make("inner.zip", "deep.zip");
        make("outer.zip", "inner.zip");

        let cache = NestedCache::new(base.join("cache"), 64 * 1024 * 1024);
        let request = NestedRequest {
            root: base.join("outer.zip"),
            root_password: String::new(),
            steps: vec![
                NestedStep {
                    entry: "inner.zip".to_string(),
                    password: String::new(),
                },
                NestedStep {
                    entry: "deep.zip".to_string(),
                    password: String::new(),
                },
            ],
        };
        let done = cache
            .materialize(&engine, &request, &CancelToken::new(), &mut |_| {})
            .unwrap();
        assert!(done.file.is_file(), "{}", done.file.display());
        assert!(
            done.label.ends_with("outer.zip/inner.zip/deep.zip"),
            "{}",
            done.label
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn unsafe_entries_are_rejected_before_extracting() {
        let cache = NestedCache::new("/tmp/zs-nested-unsafe", 1);
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let request = request("/tmp/a.7z", &["../etc/passwd"]);
        let result = cache.materialize(&engine, &request, &CancelToken::new(), &mut |_| {});
        assert!(matches!(result, Err(NestedError::UnsafePath(_))));
    }

    #[test]
    fn pruning_an_empty_cache_is_silent() {
        let root = std::env::temp_dir().join(format!("zs-prune-{}", std::process::id()));
        let cache = NestedCache::new(&root, 0);
        let _ = fs::remove_dir_all(&root);
        cache.prune().unwrap();
    }

    #[test]
    fn an_encrypted_inner_archive_reports_the_step() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = std::env::temp_dir().join(format!("zs-nested-pass-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("a.txt"), b"secret").unwrap();

        let inner = base.join("inner.7z");
        let status = std::process::Command::new(engine.path())
            .args(["a", "-psecret", "-mhe=on", "-bso0", "-bsp0"])
            .arg(&inner)
            .arg("a.txt")
            .current_dir(&base)
            .status()
            .unwrap();
        assert!(status.success());
        let outer = base.join("outer.zip");
        let status = std::process::Command::new(engine.path())
            .args(["a", "-bso0", "-bsp0"])
            .arg(&outer)
            .arg("inner.7z")
            .current_dir(&base)
            .status()
            .unwrap();
        assert!(status.success());

        let cache = NestedCache::new(base.join("cache"), 64 * 1024 * 1024);
        let request = NestedRequest {
            root: outer,
            root_password: String::new(),
            steps: vec![NestedStep {
                entry: "inner.7z".to_string(),
                password: String::new(),
            }],
        };
        let done = cache
            .materialize(&engine, &request, &CancelToken::new(), &mut |_| {})
            .unwrap();
        let error = engine
            .list(&crate::args::ListRequest::new(&done.file))
            .unwrap_err();
        assert!(error.is_password_related(), "{error:?}");
        let _ = fs::remove_dir_all(&base);
    }

    /// A cancelled extraction must not leave the half-written inner
    /// archive behind: it is never read again and would only hold disk
    /// until the LRU happened to prune it.
    #[test]
    fn a_cancelled_materialization_removes_the_partial_cache() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        let base = std::env::temp_dir().join(format!(
            "zs-nested-cancel-{}-{}",
            std::process::id(),
            cache_key(&request("/tmp/a.7z", &["show"]))
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("fake")).unwrap();

        // The fake engine writes part of the entry into the folder it
        // was given, then keeps running until the cancel kills it.
        let script = base.join("fake/7zz");
        fs::write(
            &script,
            "#!/bin/sh\n\
             for arg in \"$@\"; do case \"$arg\" in -o*) out=${arg#-o};; esac; done\n\
             mkdir -p \"$out\"\n\
             echo partial > \"$out/inner.7z\"\n\
             while :; do sleep 1; done\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).unwrap();

        let outer = base.join("outer.7z");
        fs::write(&outer, b"not really an archive").unwrap();
        let cache = NestedCache::new(base.join("cache"), 64 * 1024 * 1024);
        let request = NestedRequest {
            root: outer,
            root_password: String::new(),
            steps: vec![NestedStep {
                entry: "inner.7z".to_string(),
                password: String::new(),
            }],
        };
        let key_dir = cache.root().join(cache_key(&request));
        let destination = key_dir.join("0").join("inner.7z");

        let engine = Engine::at(&script);
        let token = CancelToken::new();
        let runner = {
            let engine = engine.clone();
            let cache = cache.clone();
            let request = request.clone();
            let token = token.clone();
            std::thread::spawn(move || cache.materialize(&engine, &request, &token, &mut |_| {}))
        };

        let deadline = Instant::now() + Duration::from_secs(10);
        while !destination.is_file() {
            if Instant::now() > deadline {
                panic!("the fake engine never wrote its output");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        token.cancel();
        let result = runner.join().unwrap();
        assert!(result.is_err(), "the cancelled run must not succeed");
        assert!(
            !key_dir.exists(),
            "the partial cache was kept: {}",
            key_dir.display()
        );

        let _ = fs::remove_dir_all(&base);
    }
}
