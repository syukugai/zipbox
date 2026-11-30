//! Running the blocking engine calls away from the UI thread.
//!
//! Every 7-Zip invocation blocks; doing it on the main thread would freeze
//! the window.  The helpers here move the work to a worker thread and
//! deliver the outcome back to the component.

use std::path::{Path, PathBuf};

use zs_engine::args::{CompressRequest, ExtractRequest, ListRequest, SimpleRequest};
use zs_engine::job::{CancelToken, Engine};
use zs_engine::progress::Progress;
use zs_engine::ArchiveEntry;
use zs_engine::EngineError;

/// Which panel a result belongs to.  Both panels can show the same
/// folder, so the job carries the answer rather than the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// What the engine produced, delivered to the component.
#[derive(Debug)]
pub enum JobResult {
    /// Local folder listing: the folder and its entries.
    Folder {
        side: Side,
        path: PathBuf,
        entries: Vec<LocalEntry>,
    },
    /// Archive listing.
    Archive {
        side: Side,
        path: PathBuf,
        entries: Vec<ArchiveEntry>,
    },
    /// Extraction finished.  `new_folder` says whether `target` did not
    /// exist before, so the folder above it changed too (its entry is
    /// new).
    Extracted {
        target: PathBuf,
        count: usize,
        new_folder: bool,
    },
    /// Compression finished.
    Compressed { archive: PathBuf },
    /// A test / delete / rename / local file operation finished.
    Done {
        message: String,
        /// The folders and archives whose listing changed.  A test that
        /// only reads leaves this empty.
        changed: Vec<PathBuf>,
    },
    /// The file viewer finished reading a file.
    Viewed { title: String, content: String },
    /// The benchmark finished (or was stopped).
    BenchmarkDone { cancelled: bool },
    /// Progress of the running command.
    Progress { percent: i32, file: String },
    /// Something failed; the caller decides whether to ask for a password.
    Failed {
        error: EngineError,
        context: String,
        /// The failure of an extraction job: those collect in a report
        /// that stands in a modal dialog once the work has stopped.
        extract: bool,
    },
}

/// A local directory entry, ready to be shown.
#[derive(Debug, Clone)]
pub struct LocalEntry {
    /// Row label; for archive entries this is the path inside the archive.
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub is_parent: bool,
    pub kind: String,
    /// Modification time in nanoseconds since the epoch; 0 when unknown.
    pub modified_raw: i64,
}

impl LocalEntry {
    /// The row as a list item.
    pub fn to_item(&self) -> crate::file_item::FileItem {
        crate::file_item::FileItem::new(
            &self.name,
            &self.path.display().to_string(),
            self.size,
            &self.kind,
            self.modified_raw,
            self.is_dir,
            self.is_parent,
        )
    }
}

/// Lists a local folder.
pub fn list_folder<F>(notify: F, side: Side, path: PathBuf, show_hidden: bool) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress, cancel| {
        let mut entries = Vec::new();
        let dir = std::fs::read_dir(&path);

        match dir {
            Ok(reader) => {
                for item in reader.flatten() {
                    if cancel.is_cancelled() {
                        return cancelled();
                    }
                    let metadata = match item.metadata() {
                        Ok(metadata) => metadata,
                        Err(_) => continue,
                    };
                    let name = item.file_name().to_string_lossy().into_owned();
                    if !show_hidden && name.starts_with('.') {
                        continue;
                    }
                    entries.push(LocalEntry {
                        name: name.clone(),
                        path: item.path(),
                        size: metadata.len(),
                        is_dir: metadata.is_dir(),
                        is_parent: false,
                        kind: kind_name(&name, metadata.is_dir()),
                        modified_raw: time_nanos(metadata.modified().ok()),
                    });
                }
            }
            Err(error) => {
                return JobResult::Failed {
                    error: EngineError::Other(error.to_string()),
                    context: format!("cannot read {}", path.display()),
                    extract: false,
                };
            }
        }

        sort_entries(&mut entries);

        JobResult::Folder {
            side,
            path,
            entries,
        }
    })
}

/// A listing that was replaced by a newer one says nothing on the way
/// out.
fn cancelled() -> JobResult {
    JobResult::Failed {
        error: EngineError::Cancelled,
        context: String::new(),
        extract: false,
    }
}

/// Lists a local folder and everything under it, the Flat View.  The
/// rows are named by their path relative to `path`, the way the flat
/// view of 7zFM shows them.
pub fn list_folder_flat<F>(notify: F, side: Side, path: PathBuf, show_hidden: bool) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress, cancel| {
        let mut entries = Vec::new();
        if let Err(error) = walk_flat(&path, &path, &mut entries, cancel, show_hidden) {
            if matches!(error, EngineError::Cancelled) {
                return cancelled();
            }
            return JobResult::Failed {
                error,
                context: format!("cannot read {}", path.display()),
                extract: false,
            };
        }
        sort_entries(&mut entries);
        JobResult::Folder {
            side,
            path,
            entries,
        }
    })
}

/// How many rows the flat view collects before it stops.  The flat view
/// of a big tree (a home folder with build directories) holds every
/// file in memory and sorts them all; past this many rows nothing is
/// readable anyway, and the machine should not pay for it.
pub const FLAT_ROW_LIMIT: usize = 100_000;

/// Collects the rows of one folder level and descends into real
/// directories; symlinks are shown as items but never descended into,
/// so a link cycle cannot loop the walk.  A walk of a big tree is long,
/// so every step looks at the cancel token: a newer listing ends this
/// walk right here instead of piling up behind it.
fn walk_flat(
    base: &Path,
    dir: &Path,
    entries: &mut Vec<LocalEntry>,
    cancel: &CancelToken,
    show_hidden: bool,
) -> Result<(), EngineError> {
    let reader = std::fs::read_dir(dir).map_err(|error| EngineError::Other(error.to_string()))?;
    for item in reader.flatten() {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if entries.len() >= FLAT_ROW_LIMIT {
            return Ok(());
        }
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        let name = item.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let relative = item
            .path()
            .strip_prefix(base)
            .unwrap_or(&item.path())
            .display()
            .to_string();
        entries.push(LocalEntry {
            name: relative,
            path: item.path(),
            size: metadata.len(),
            is_dir: file_type.is_dir(),
            is_parent: false,
            kind: kind_name(&name, file_type.is_dir()),
            modified_raw: time_nanos(metadata.modified().ok()),
        });
        if file_type.is_dir() {
            walk_flat(base, &item.path(), entries, cancel, show_hidden)?;
        }
    }
    Ok(())
}

/// Folders first, then natural name order - the default of 7zFM, which
/// also uses the name as the tie-breaker of every other sort.  The
/// lower-cased keys are built once per row: comparing two lower-cased
/// strings per step allocates twice per comparison, which keeps a big
/// flat view sorting for minutes.
fn sort_entries(entries: &mut Vec<LocalEntry>) {
    let mut keyed: Vec<(bool, String, LocalEntry)> = std::mem::take(entries)
        .into_iter()
        .map(|entry| {
            let key = entry.name.to_lowercase();
            (entry.is_dir, key, entry)
        })
        .collect();
    keyed.sort_by(|a, b| match (a.0, b.0) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => crate::file_item::natural_cmp(&a.1, &b.1),
    });
    entries.extend(keyed.into_iter().map(|(_, _, entry)| entry));
}

/// Whether a path inside an archive is hidden: Unix hides the names
/// that start with a dot, folders included.
pub fn hidden_path(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.'))
}

pub fn time_nanos(time: Option<std::time::SystemTime>) -> i64 {
    use std::time::UNIX_EPOCH;

    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_nanos()).ok())
        .unwrap_or(0)
}

/// Lists an archive, reporting `PasswordRequired` when it is encrypted.
pub fn list_archive<F>(notify: F, side: Side, engine: Engine, request: ListRequest, path: PathBuf)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress, _cancel| {
        match engine.list(&request) {
            Ok(entries) => JobResult::Archive {
                side,
                path,
                entries,
            },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot open {}", path.display()),
                extract: false,
            },
        }
    });
}

/// Extracts an archive to `target`.
pub fn extract<F>(
    notify: F,
    engine: Engine,
    request: ExtractRequest,
    target: PathBuf,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    // A named selection is counted from the request; for a whole archive
    // the count stays at the progress reports and the message says
    // "all" when there is none.
    let expected = request.items.len();
    spawn(notify, move |progress, cancel| {
        // Taken before the engine runs: extracting into a folder that
        // did not exist adds a row to the folder above it as well.
        let new_folder = !target.is_dir();
        let mut count = 0usize;
        let result = engine.extract(
            &request,
            &mut |update| {
                progress(update.clone());
                count += 1;
            },
            cancel,
        );
        match result {
            Ok(_) => JobResult::Extracted {
                target,
                count: if expected > 0 { expected } else { count },
                new_folder,
            },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot extract to {}", target.display()),
                extract: true,
            },
        }
    })
}

/// Compresses into an archive.
pub fn compress<F>(notify: F, engine: Engine, request: CompressRequest) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let archive = request.archive.clone();
    spawn(notify, move |progress, cancel| {
        let result = engine.compress(
            &request,
            &mut |update| {
                progress(update.clone());
            },
            cancel,
        );
        match result {
            Ok(_) => JobResult::Compressed { archive },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot write {}", archive.display()),
                extract: false,
            },
        }
    })
}

/// The paths a command changed when it wrote an archive: the archive
/// itself, which a panel may be showing, and the folder that holds it,
/// where the row's size and time change.
pub fn archive_changed(archive: &Path) -> Vec<PathBuf> {
    let mut changed = vec![archive.to_path_buf()];
    if let Some(parent) = archive.parent() {
        changed.push(parent.to_path_buf());
    }
    changed
}

/// Runs a test / delete / rename.
pub fn simple<F>(notify: F, engine: Engine, request: SimpleRequest, verb: &str) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let verb = verb.to_string();
    // A test only reads; the others rewrite the archive.
    let changed = if verb == "test" {
        Vec::new()
    } else {
        archive_changed(&request.archive)
    };
    spawn(notify, move |_progress, _cancel| {
        let result = match verb.as_str() {
            "test" => engine.test(&request),
            "delete" => engine.delete(&request),
            _ => engine.rename(&request),
        }
        .map(|_| ());
        match result {
            Ok(_) => JobResult::Done {
                message: format!("{verb} finished"),
                changed,
            },
            Err(error) => JobResult::Failed {
                error,
                context: format!("{verb} failed"),
                extract: false,
            },
        }
    })
}

/// Runs a local file operation on a worker thread and delivers the
/// outcome as a [`JobResult`].  `verb` names the operation in the error
/// message when it fails.
pub fn local<F, R>(notify: F, verb: &str, changed: Vec<PathBuf>, work: R) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
    R: FnOnce() -> Result<String, EngineError> + Send + 'static,
{
    let verb = verb.to_string();
    spawn(notify, move |_progress, _cancel| match work() {
        Ok(message) => JobResult::Done { message, changed },
        Err(error) => JobResult::Failed {
            error,
            context: verb,
            extract: false,
        },
    })
}

/// Like [`run`], but the closure only needs the progress callback.
/// Runs `work` on a worker thread and delivers its result through
/// `notify`.  Progress updates go the same way while it runs.
/// Runs `work` on a worker thread and delivers its result through
/// `notify`.  Progress updates go the same way while it runs, and the
/// returned [`CancelToken`] stops an engine command that supports it.
pub fn spawn<F, N>(notify: N, work: F) -> CancelToken
where
    F: FnOnce(&mut dyn FnMut(Progress), &CancelToken) -> JobResult + Send + 'static,
    N: Fn(JobResult) + Send + Clone + 'static,
{
    let token = CancelToken::new();
    let running = token.clone();
    std::thread::spawn(move || {
        let progress_notify = notify.clone();
        let result = work(
            &mut move |update| {
                progress_notify(JobResult::Progress {
                    percent: update.percent,
                    file: update.file.clone(),
                });
            },
            &running,
        );
        notify(result);
    });
    token
}

fn kind_name(name: &str, is_dir: bool) -> String {
    if is_dir {
        return crate::i18n::t("Folder");
    }
    match name.rsplit_once('.') {
        Some((_, extension)) if !extension.is_empty() => {
            crate::i18n::format("%1 file", &[&extension.to_uppercase()])
        }
        _ => crate::i18n::t("File"),
    }
}

/// Convenience for the components: the folder the panels start in.
///
/// A snap runs with `HOME` set to its private data folder; the folder of
/// the person is `SNAP_REAL_HOME`, and the sandbox lets the program read
/// it.
pub fn home() -> PathBuf {
    if let Some(real) = std::env::var_os("SNAP_REAL_HOME") {
        return PathBuf::from(real);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}
