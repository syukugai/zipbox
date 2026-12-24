//! Running the blocking engine calls away from the UI thread.
//!
//! Every 7-Zip invocation blocks; doing it on the main thread would freeze
//! the window.  The helpers here move the work to a worker thread and
//! deliver the outcome back to the component.

use std::path::{Path, PathBuf};

use zs_engine::args::{
    CompressRequest, ExtractRequest, ListRequest, OverwriteMode, PathMode, SimpleRequest,
};
use zs_engine::job::{CancelToken, Engine};
use zs_engine::progress::Progress;
use zs_engine::ArchiveEntry;
use zs_engine::EngineError;
use zs_engine::{NestedCache, NestedRequest};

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
    /// A batch of archive entries, as the parser hands them out.
    ArchiveChunk {
        side: Side,
        path: PathBuf,
        entries: Vec<ArchiveEntry>,
    },
    /// The archive listing is complete.
    ArchiveDone {
        side: Side,
        path: PathBuf,
        count: usize,
    },
    /// One archive entry was extracted for F4 and is ready to edit.
    EditReady {
        archive: PathBuf,
        entry: String,
        temp_dir: PathBuf,
        temp_file: PathBuf,
        password: String,
    },
    /// An edited file was written back to its archive.
    Edited { archive: PathBuf },
    /// A nested archive needs a password before it can be materialized.
    NestedPassword {
        side: Side,
        request: NestedRequest,
        step: usize,
        entry: String,
    },
    /// A checksum run finished: the method and the lines 7-Zip printed.
    Hashed { method: String, text: String },
    /// An inner archive was extracted to the cache and is ready to list.
    NestedReady {
        side: Side,
        file: PathBuf,
        label: String,
        root: PathBuf,
        steps: Vec<zs_engine::NestedStep>,
        password: String,
    },
    /// Extraction finished.  `count` is how many entries the request
    /// named, 0 for a whole archive.  `skipped` lists the entries the
    /// user chose to skip because they already exist.
    Extracted {
        target: PathBuf,
        count: usize,
        skipped: Vec<PathBuf>,
    },
    /// Local copy/move looked at its target first: the relative names
    /// of the items that already exist there.
    LocalChecked { conflicts: Vec<String> },
    /// The archive was read before extracting: what it would write, and
    /// which of those files already exist in the target folder.
    CheckedExtract {
        // Boxed: the request is much larger than the other variants.
        request: Box<ExtractRequest>,
        target: PathBuf,
        /// File entries the request selects, relative to the archive.
        files: Vec<String>,
        /// Directory entries the request selects.
        dirs: Vec<String>,
        /// Entries whose target file already exists.
        conflicts: Vec<String>,
        /// Root folder the -spe option drops, when it applies.
        strip_root: Option<String>,
    },
    /// Compression finished.
    Compressed { archive: PathBuf },
    /// Entries were moved from one archive to another: the target gained
    /// them and every source lost them.
    Moved {
        target: PathBuf,
        sources: Vec<PathBuf>,
        count: usize,
    },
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
    /// How many bytes the running operation has to process.  Sent once,
    /// before the first progress report; the window turns the
    /// percentage into a rate with it.
    Total { bytes: u64 },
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
    /// Archive-only properties, empty/false for local files.
    pub method: String,
    pub crc: String,
    pub encrypted: bool,
    pub comment: String,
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
                        method: String::new(),
                        crc: String::new(),
                        encrypted: false,
                        comment: String::new(),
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
            method: String::new(),
            crc: String::new(),
            encrypted: false,
            comment: String::new(),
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
pub(crate) fn sort_entries(entries: &mut Vec<LocalEntry>) {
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
pub fn list_archive<F>(
    notify: F,
    side: Side,
    engine: Engine,
    request: ListRequest,
    path: PathBuf,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let chunks = notify.clone();
    spawn(notify, move |_progress, cancel| {
        let chunk_path = path.clone();
        let result = engine.list_streaming(&request, cancel, &mut |entries| {
            chunks(JobResult::ArchiveChunk {
                side,
                path: chunk_path.clone(),
                entries,
            });
        });
        match result {
            Ok(count) => JobResult::ArchiveDone { side, path, count },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot open {}", path.display()),
                extract: false,
            },
        }
    })
}

/// The archive entry a write-back job updates.
#[derive(Debug, Clone)]
pub struct EditTarget {
    pub archive: PathBuf,
    pub entry: String,
    pub temp_dir: PathBuf,
    pub password: String,
}

/// Extracts one entry to a temporary folder for F4.
pub fn prepare_edit<F>(
    notify: F,
    engine: Engine,
    archive: PathBuf,
    entry: String,
    password: String,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let context = format!("cannot edit {}", entry);
    spawn(notify, move |_progress, cancel| {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let temp_dir =
            std::env::temp_dir().join(format!("zipbox-edit-{}-{stamp}", std::process::id()));
        let mut request = ExtractRequest::new(&archive, &temp_dir);
        request.items = vec![entry.clone()];
        request.password = password.clone();
        request.restore_paths = true;
        request.overwrite = OverwriteMode::Overwrite;
        match engine.extract(&request, &mut |_| {}, cancel) {
            Ok(_) => {
                let temp_file = temp_dir.join(&entry);
                if temp_file.is_file() {
                    JobResult::EditReady {
                        archive,
                        entry,
                        temp_dir,
                        temp_file,
                        password,
                    }
                } else {
                    JobResult::Failed {
                        error: EngineError::MissingFile(temp_file),
                        context,
                        extract: false,
                    }
                }
            }
            Err(error) => JobResult::Failed {
                error,
                context,
                extract: false,
            },
        }
    })
}

/// Writes the edited file back through a temporary archive.
pub fn write_back<F>(notify: F, engine: Engine, target: EditTarget) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let archive = target.archive.clone();
    let context = format!("cannot update {}", archive.display());
    spawn(notify, move |_progress, cancel| {
        match write_back_now(&engine, &target, cancel) {
            Ok(()) => JobResult::Edited {
                archive: target.archive,
            },
            Err(error) => JobResult::Failed {
                error,
                context,
                extract: false,
            },
        }
    })
}

fn write_back_now(
    engine: &Engine,
    target: &EditTarget,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    let name = target
        .archive
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".to_string());
    let temp = target
        .archive
        .with_file_name(format!(".{name}.zipbox-edit"));
    let backup = target.archive.with_file_name(format!("{name}.zipbox-bak"));
    let _ = std::fs::remove_file(&temp);
    std::fs::copy(&target.archive, &temp).map_err(|error| EngineError::Other(error.to_string()))?;

    let request = SimpleRequest {
        archive: temp.clone(),
        items: vec![target.entry.clone()],
        password: target.password.clone(),
        working_dir: Some(target.temp_dir.clone()),
        work_dir: None,
        ..SimpleRequest::default()
    };
    if let Err(error) = engine.update(&request) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    let test = SimpleRequest {
        archive: temp.clone(),
        password: target.password.clone(),
        ..SimpleRequest::default()
    };
    if let Err(error) = engine.test(&test) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    std::fs::copy(&target.archive, &backup)
        .map_err(|error| EngineError::Other(error.to_string()))?;
    std::fs::rename(&temp, &target.archive)
        .map_err(|error| EngineError::Other(error.to_string()))?;
    let _ = cancel;
    Ok(())
}

/// Hashes the selected local files with the requested method.
pub fn hash<F>(notify: F, engine: Engine, method: String, paths: Vec<PathBuf>) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let context = format!("cannot compute {} checksums", method);
    spawn(notify, move |_progress, cancel| {
        match engine.hash(&method, &paths, cancel) {
            Ok(text) => JobResult::Hashed { method, text },
            Err(error) => JobResult::Failed {
                error,
                context,
                extract: false,
            },
        }
    })
}

/// Extracts a chain of inner archives to the cache before listing one.
pub fn materialize_nested<F>(
    notify: F,
    side: Side,
    engine: Engine,
    request: NestedRequest,
    cache_mb: u64,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let context = format!("cannot open {}", request.root.display());
    spawn(notify, move |progress, cancel| {
        let cache =
            NestedCache::from_env().with_max_bytes(cache_mb.max(1).saturating_mul(1024 * 1024));
        let root = request.root.clone();
        let steps = request.steps.clone();
        let password = request.root_password.clone();
        let result = cache.materialize(&engine, &request, cancel, &mut |update: &Progress| {
            progress(update.clone())
        });
        match result {
            Ok(done) => JobResult::NestedReady {
                side,
                file: done.file,
                label: done.label,
                root,
                steps,
                password,
            },
            Err(zs_engine::nested::NestedError::Password { step, entry }) => {
                JobResult::NestedPassword {
                    side,
                    request,
                    step,
                    entry,
                }
            }
            Err(error) => JobResult::Failed {
                error: EngineError::Other(error.to_string()),
                context,
                extract: false,
            },
        }
    })
}

/// What to do with one target file that already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    Overwrite,
    Rename,
    Skip,
}

/// How an extraction applies the answers of the conflict dialog.
#[derive(Debug, Clone)]
pub struct ExtractPlan {
    /// The overwrite mode of a single pass, or of the plain pass of a
    /// mixed plan.
    pub overwrite: OverwriteMode,
    /// True when the choices cannot be expressed by one 7-Zip run: some
    /// files are overwritten while others are renamed or skipped.
    pub mixed: bool,
    /// File entries of the plain pass, only used by a mixed plan.
    pub plain_items: Vec<String>,
    /// File entries extracted with the auto-rename mode, only used by a
    /// mixed plan.
    pub rename_items: Vec<String>,
    /// Directory entries of a mixed plan; 7-Zip would take the files
    /// under them as well, so the program creates them itself.
    pub directories: Vec<String>,
    /// Entries the user chose to skip; reported after the extraction.
    pub skipped: Vec<String>,
    /// Root folder 7-Zip drops with -spe, when it applies.
    pub strip_root: Option<String>,
}

impl Default for ExtractPlan {
    fn default() -> Self {
        ExtractPlan {
            overwrite: OverwriteMode::Overwrite,
            mixed: false,
            plain_items: Vec::new(),
            rename_items: Vec::new(),
            directories: Vec::new(),
            skipped: Vec::new(),
            strip_root: None,
        }
    }
}

/// Builds the pass structure from the per-file choices of the conflict
/// dialog.  A choice that applies to every conflict keeps the single
/// original 7-Zip run; only a mixture needs more than one pass.
pub fn plan_extraction(
    files: &[String],
    dirs: &[String],
    actions: &[(String, ConflictAction)],
    strip_root: Option<String>,
) -> ExtractPlan {
    if actions.is_empty() {
        return ExtractPlan {
            strip_root,
            ..ExtractPlan::default()
        };
    }
    let first = actions[0].1;
    if actions.iter().all(|(_, action)| *action == first) {
        return match first {
            ConflictAction::Overwrite => ExtractPlan {
                strip_root,
                ..ExtractPlan::default()
            },
            ConflictAction::Rename => ExtractPlan {
                overwrite: OverwriteMode::AutoRenameExtracting,
                strip_root,
                ..ExtractPlan::default()
            },
            ConflictAction::Skip => ExtractPlan {
                overwrite: OverwriteMode::Skip,
                skipped: actions.iter().map(|(entry, _)| entry.clone()).collect(),
                strip_root,
                ..ExtractPlan::default()
            },
        };
    }

    let has = |wanted: ConflictAction, entry: &str| {
        actions
            .iter()
            .any(|(name, action)| name == entry && *action == wanted)
    };
    let mut plan = ExtractPlan {
        mixed: true,
        directories: dirs.to_vec(),
        strip_root,
        ..ExtractPlan::default()
    };
    for entry in files {
        if has(ConflictAction::Rename, entry) {
            plan.rename_items.push(entry.clone());
        } else if has(ConflictAction::Skip, entry) {
            plan.skipped.push(entry.clone());
        } else {
            plan.plain_items.push(entry.clone());
        }
    }
    // An action can name an entry the listing did not return (a file
    // added between the check and the extraction, for example).  Keep it
    // in the pass that matches the answer.
    for (entry, action) in actions {
        if files.iter().any(|known| known == entry) {
            continue;
        }
        match action {
            ConflictAction::Rename => plan.rename_items.push(entry.clone()),
            ConflictAction::Skip => plan.skipped.push(entry.clone()),
            ConflictAction::Overwrite => plan.plain_items.push(entry.clone()),
        }
    }
    plan
}

/// Reads the archive before extracting it and reports which target files
/// already exist.  The password of the request is used, so an encrypted
/// header is asked for before the conflict dialog, not in the middle of
/// the extraction.
pub fn check_extract<F>(
    notify: F,
    engine: Engine,
    request: ExtractRequest,
    target: PathBuf,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress, cancel| {
        let mut listing = ListRequest::new(&request.archive);
        listing.password = request.password.clone();
        listing.work_dir = request.work_dir.clone();
        let entries = match engine.list(&listing) {
            Ok(entries) => entries,
            Err(error) => {
                return JobResult::Failed {
                    error,
                    context: format!("cannot read {}", request.archive.display()),
                    extract: true,
                }
            }
        };
        if cancel.is_cancelled() {
            return JobResult::Failed {
                error: EngineError::Cancelled,
                context: String::new(),
                extract: false,
            };
        }
        let strip = strip_root(&request, &entries);
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        let mut conflicts = Vec::new();
        for entry in entries {
            if !selected(&request, &entry.path) {
                continue;
            }
            if entry.is_dir {
                dirs.push(entry.path);
                continue;
            }
            files.push(entry.path.clone());
            if target
                .join(destination(&request, &entry.path, strip.as_deref()))
                .exists()
            {
                conflicts.push(entry.path);
            }
        }
        JobResult::CheckedExtract {
            request: Box::new(request),
            target,
            files,
            dirs,
            conflicts,
            strip_root: strip,
        }
    })
}

/// Extracts an archive, applying the plan from the conflict dialog.
pub fn extract_with_plan<F>(
    notify: F,
    engine: Engine,
    request: ExtractRequest,
    target: PathBuf,
    plan: ExtractPlan,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    // A named selection is counted from the request; for a whole archive
    // the count stays at the progress reports and the message says
    // "all" when there is none.
    let expected = request.items.len();
    let total_engine = engine.clone();
    let total_request = request.clone();
    spawn_measured(
        notify,
        move || extraction_total(&total_engine, &total_request),
        move |progress, cancel| {
            let mut report = |update: &Progress| progress(update.clone());
            match run_plan(&engine, &request, &plan, &mut report, cancel) {
                Ok(()) => JobResult::Extracted {
                    target: target.clone(),
                    count: expected,
                    skipped: plan
                        .skipped
                        .iter()
                        .map(|entry| {
                            target.join(destination(&request, entry, plan.strip_root.as_deref()))
                        })
                        .collect(),
                },
                Err(error) => JobResult::Failed {
                    error,
                    context: format!("cannot extract to {}", target.display()),
                    extract: true,
                },
            }
        },
    )
}

/// Runs the one or two 7-Zip passes of a plan.  A mixed plan creates the
/// directories itself: passing a directory entry to 7-Zip would unpack
/// every file below it, including the ones the user asked to skip.
pub fn run_plan(
    engine: &Engine,
    request: &ExtractRequest,
    plan: &ExtractPlan,
    progress: &mut dyn FnMut(&Progress),
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    if !plan.mixed {
        let mut request = request.clone();
        request.overwrite = plan.overwrite;
        engine.extract(&request, &mut |update| progress(update), cancel)?;
        return Ok(());
    }

    if request.restore_paths && request.path_mode != PathMode::NoPaths {
        for dir in &plan.directories {
            let _ = std::fs::create_dir_all(request.output_dir.join(destination(
                request,
                dir,
                plan.strip_root.as_deref(),
            )));
        }
    }

    let mut passes: Vec<(&Vec<String>, OverwriteMode)> = Vec::new();
    if !plan.plain_items.is_empty() {
        passes.push((&plan.plain_items, OverwriteMode::Overwrite));
    }
    if !plan.rename_items.is_empty() {
        passes.push((&plan.rename_items, OverwriteMode::AutoRenameExtracting));
    }
    let total = passes.len() as i32;
    for (index, (items, mode)) in passes.into_iter().enumerate() {
        let mut request = request.clone();
        request.items = items.clone();
        request.overwrite = mode;
        engine.extract(
            &request,
            &mut |update| {
                let percent = if update.percent < 0 {
                    update.percent
                } else {
                    ((index as i32) * 100 + update.percent) / total
                };
                progress(&Progress {
                    percent,
                    file: update.file.clone(),
                });
            },
            cancel,
        )?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
    }
    Ok(())
}

/// Whether the request names this archive entry.  An empty selection is
/// the whole archive.
/// The uncompressed size of the entries a request selects.
///
/// 7-Zip reports percentages, not bytes; with the total the window can
/// show a rate.  A listing that fails (an encrypted header without its
/// password, a damaged archive) is not an error here: the extraction
/// itself will report it, and until then the rate simply stays hidden.
fn extraction_total(engine: &Engine, request: &ExtractRequest) -> Option<u64> {
    let mut listing = ListRequest::new(&request.archive);
    listing.password = request.password.clone();
    listing.work_dir = request.work_dir.clone();
    let entries = engine.list(&listing).ok()?;
    let total: u64 = entries
        .iter()
        .filter(|entry| !entry.is_dir && selected(request, &entry.path))
        .map(|entry| entry.size)
        .sum();
    (total > 0).then_some(total)
}

/// The size of what a compression reads: the items, with folders walked.
///
/// A failed lookup counts as zero rather than failing the job; the
/// engine reports unreadable inputs itself.
fn compression_total(request: &CompressRequest) -> Option<u64> {
    let root = request
        .working_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    let total: u64 = request
        .items
        .iter()
        .map(|item| path_size(&root.join(item)))
        .sum();
    (total > 0).then_some(total)
}

fn path_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| path_size(&entry.path()))
        .sum()
}

fn selected(request: &ExtractRequest, entry: &str) -> bool {
    request.items.is_empty()
        || request.items.iter().any(|item| {
            entry == item
                || entry
                    .strip_prefix(item)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// The root folder 7-Zip drops when `-spe` applies: the archive has a
/// single root folder and the output folder carries the same name.
fn strip_root(request: &ExtractRequest, entries: &[ArchiveEntry]) -> Option<String> {
    if !request.eliminate_root_duplication {
        return None;
    }
    let name = request
        .output_dir
        .file_name()?
        .to_string_lossy()
        .into_owned();
    if name.is_empty() {
        return None;
    }
    let prefix = format!("{name}/");
    if !entries.is_empty() && entries.iter().all(|entry| entry.path.starts_with(&prefix)) {
        Some(name)
    } else {
        None
    }
}

/// The path of an entry below the output folder, honouring the Path
/// mode of the request and the root folder `-spe` drops.
fn destination(request: &ExtractRequest, entry: &str, strip_root: Option<&str>) -> PathBuf {
    let entry = match strip_root {
        Some(root) => entry
            .strip_prefix(root)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(entry),
        None => entry,
    };
    let flat = !request.restore_paths || request.path_mode == PathMode::NoPaths;
    if flat {
        Path::new(entry)
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(entry))
    } else {
        PathBuf::from(entry)
    }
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
    let total_engine = engine.clone();
    let total_request = request.clone();
    spawn_measured(
        notify,
        move || extraction_total(&total_engine, &total_request),
        move |progress, cancel| {
            let result = engine.extract(
                &request,
                &mut |update| {
                    progress(update.clone());
                },
                cancel,
            );
            match result {
                Ok(_) => JobResult::Extracted {
                    target,
                    count: expected,
                    skipped: Vec::new(),
                },
                Err(error) => JobResult::Failed {
                    error,
                    context: format!("cannot extract to {}", target.display()),
                    extract: true,
                },
            }
        },
    )
}

/// Copies entries of other archives into `target`: each source is
/// extracted to a temporary folder and then added in one append run.
pub fn add_entries_to_archive<F>(
    notify: F,
    engine: Engine,
    target: PathBuf,
    target_password: String,
    sources: Vec<(PathBuf, Vec<String>, String)>,
    work_dir: Option<PathBuf>,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let context = format!("cannot write {}", target.display());
    spawn(notify, move |_progress, cancel| {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let temp =
            std::env::temp_dir().join(format!("zipbox-paste-{}-{stamp}", std::process::id()));
        let result = (|| -> Result<(), EngineError> {
            std::fs::create_dir_all(&temp)
                .map_err(|error| EngineError::Other(error.to_string()))?;
            let mut names = Vec::new();
            for (archive, entries, password) in sources {
                let mut request = ExtractRequest::new(&archive, &temp);
                request.items = entries.clone();
                request.password = password;
                request.restore_paths = true;
                request.overwrite = OverwriteMode::Overwrite;
                request.work_dir = work_dir.clone();
                engine.extract(&request, &mut |_| {}, cancel)?;
                names.extend(entries);
            }
            names.sort();
            names.dedup();
            if names.is_empty() {
                return Ok(());
            }
            let mut request = CompressRequest::new(&target);
            request.append = true;
            request.items = names;
            request.working_dir = Some(temp.clone());
            request.work_dir = work_dir;
            request.password = target_password;
            engine.compress(&request, &mut |_| {}, cancel)?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&temp);
        match result {
            Ok(()) => JobResult::Compressed { archive: target },
            Err(error) => JobResult::Failed {
                error,
                context,
                extract: false,
            },
        }
    })
}

/// Moves entries between archives: copy them into the target first, then
/// delete them from the sources.
///
/// The order matters: nothing is deleted before the copy has succeeded,
/// so an interrupted run leaves every entry somewhere.  When the delete
/// fails the copy is rolled back, so a move either happens completely or
/// not at all.
pub fn move_entries_between_archives<F>(
    notify: F,
    engine: Engine,
    target: PathBuf,
    target_password: String,
    sources: Vec<(PathBuf, Vec<String>, String)>,
    work_dir: Option<PathBuf>,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let context = format!("cannot move into {}", target.display());
    spawn(notify, move |_progress, cancel| {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let temp = std::env::temp_dir().join(format!("zipbox-move-{}-{stamp}", std::process::id()));
        let count: usize = sources.iter().map(|(_, entries, _)| entries.len()).sum();

        let result = (|| -> Result<(), EngineError> {
            for (archive, ..) in &sources {
                if same_file(archive, &target) {
                    return Err(EngineError::Other(
                        "the source and target archive are the same".to_string(),
                    ));
                }
            }

            std::fs::create_dir_all(&temp)
                .map_err(|error| EngineError::Other(error.to_string()))?;

            // What the target already holds, so a rollback can remove
            // exactly the entries this run added.
            let before: std::collections::HashSet<String> = engine
                .list(&ListRequest {
                    archive: target.clone(),
                    password: target_password.clone(),
                    work_dir: work_dir.clone(),
                    ..ListRequest::default()
                })?
                .into_iter()
                .map(|entry| entry.path)
                .collect();

            // 1. Copy: extract to the staging folder, then append.
            let mut names = Vec::new();
            for (archive, entries, password) in &sources {
                let mut request = ExtractRequest::new(archive, &temp);
                request.items = entries.clone();
                request.password = password.clone();
                request.restore_paths = true;
                request.overwrite = OverwriteMode::Overwrite;
                request.work_dir = work_dir.clone();
                engine.extract(&request, &mut |_| {}, cancel)?;
                names.extend(entries.iter().cloned());
            }
            names.sort();
            names.dedup();
            if names.is_empty() {
                return Ok(());
            }
            let mut request = CompressRequest::new(&target);
            request.append = true;
            request.items = names;
            request.working_dir = Some(temp.clone());
            request.work_dir = work_dir.clone();
            request.password = target_password.clone();
            engine.compress(&request, &mut |_| {}, cancel)?;

            // A cancel between the copy and the delete would otherwise
            // leave a duplicate behind: undo the copy instead.
            if cancel.is_cancelled() {
                let _ = remove_added(&engine, &target, &target_password, &work_dir, &before);
                return Err(EngineError::Cancelled);
            }

            // 2. Delete from every source, dirs and the files inside.
            for (archive, entries, password) in &sources {
                let listing = engine.list(&ListRequest {
                    archive: archive.clone(),
                    password: password.clone(),
                    work_dir: work_dir.clone(),
                    ..ListRequest::default()
                })?;
                let doomed = expand_entries(entries, &listing);
                if doomed.is_empty() {
                    continue;
                }
                let request = SimpleRequest {
                    archive: archive.clone(),
                    items: doomed,
                    password: password.clone(),
                    work_dir: work_dir.clone(),
                    ..SimpleRequest::default()
                };
                if let Err(error) = engine.delete(&request) {
                    // The sources are intact; take the copies back so the
                    // pair of archives looks exactly like before.
                    let _ = remove_added(&engine, &target, &target_password, &work_dir, &before);
                    return Err(error);
                }
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&temp);
        match result {
            Ok(()) => JobResult::Moved {
                target,
                sources: sources
                    .iter()
                    .map(|(archive, ..)| archive.clone())
                    .collect(),
                count,
            },
            Err(error) => JobResult::Failed {
                error,
                context,
                extract: false,
            },
        }
    })
}

/// The entry itself plus everything below it, as stored in the archive.
fn expand_entries(entries: &[String], listing: &[ArchiveEntry]) -> Vec<String> {
    let mut doomed = Vec::new();
    for wanted in entries {
        let prefix = format!("{wanted}/");
        for entry in listing {
            if entry.path == *wanted || entry.path.starts_with(&prefix) {
                doomed.push(entry.path.clone());
            }
        }
    }
    doomed.sort();
    doomed.dedup();
    doomed
}

/// Deletes everything the move added to the target and nothing else.
fn remove_added(
    engine: &Engine,
    target: &Path,
    password: &str,
    work_dir: &Option<PathBuf>,
    before: &std::collections::HashSet<String>,
) -> Result<(), EngineError> {
    let listing = engine.list(&ListRequest {
        archive: target.to_path_buf(),
        password: password.to_string(),
        work_dir: work_dir.clone(),
        ..ListRequest::default()
    })?;
    let mut added: Vec<String> = listing
        .into_iter()
        .map(|entry| entry.path)
        .filter(|path| !before.contains(path))
        .collect();
    if added.is_empty() {
        return Ok(());
    }
    // Deepest first: a folder can only go once it is empty.
    added.sort_by_key(|path| std::cmp::Reverse(path.len()));
    let request = SimpleRequest {
        archive: target.to_path_buf(),
        items: added,
        password: password.to_string(),
        work_dir: work_dir.clone(),
        ..SimpleRequest::default()
    };
    engine.delete(&request)?;
    Ok(())
}

/// True when two paths name the same file, even through a symlink.
fn same_file(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

/// Compresses into an archive.
pub fn compress<F>(notify: F, engine: Engine, request: CompressRequest) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let archive = request.archive.clone();
    let total_request = request.clone();
    spawn_measured(
        notify,
        move || compression_total(&total_request),
        move |progress, cancel| {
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
        },
    )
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

/// Looks for target files that already exist before a local copy or
/// move starts, so the conflict dialog can ask first.
pub fn check_local_conflicts<F>(notify: F, paths: Vec<PathBuf>, target: PathBuf) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(
        notify,
        move |_progress, cancel| match crate::ops::conflicts(&paths, &target, cancel) {
            Ok(conflicts) => JobResult::LocalChecked { conflicts },
            Err(EngineError::Cancelled) => cancelled(),
            Err(error) => JobResult::Failed {
                error,
                context: String::new(),
                extract: false,
            },
        },
    )
}

/// Runs a local file operation on a worker thread and delivers the
/// outcome as a [`JobResult`].  `verb` names the operation in the error
/// message when it fails.
pub fn local<F, R>(notify: F, verb: &str, changed: Vec<PathBuf>, work: R) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
    R: FnOnce() -> Result<String, EngineError> + Send + 'static,
{
    local_with_progress(notify, verb, changed, move |_emit, _cancel| work())
}

/// Runs a local file operation that reports progress and can be paused
/// or cancelled.  `work` receives a sink for [`crate::ops::OpUpdate`]
/// updates and the running job's cancel token.
pub fn local_with_progress<F, R>(
    notify: F,
    verb: &str,
    changed: Vec<PathBuf>,
    work: R,
) -> CancelToken
where
    F: Fn(JobResult) + Send + Clone + 'static,
    R: FnOnce(&mut dyn FnMut(crate::ops::OpUpdate), &CancelToken) -> Result<String, EngineError>
        + Send
        + 'static,
{
    let verb = verb.to_string();
    let token = CancelToken::new();
    let running = token.clone();
    std::thread::spawn(move || {
        let progress_notify = notify.clone();
        let mut emit = move |update: crate::ops::OpUpdate| match update {
            crate::ops::OpUpdate::Total(bytes) => {
                progress_notify(JobResult::Total { bytes });
            }
            crate::ops::OpUpdate::Progress { percent, file } => {
                progress_notify(JobResult::Progress { percent, file });
            }
        };
        let result = work(&mut emit, &running);
        notify(match result {
            Ok(message) => JobResult::Done { message, changed },
            Err(error) => JobResult::Failed {
                error,
                context: verb,
                extract: false,
            },
        });
    });
    token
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

/// `spawn` for a job whose input size can be measured.
///
/// The total is computed in the worker, before the first report, so a
/// folder walk never blocks the window.  A job that cannot measure its
/// input (an archive with an encrypted header and no password yet) just
/// reports progress without a rate.
fn spawn_measured<N, T, F>(notify: N, total: T, work: F) -> CancelToken
where
    N: Fn(JobResult) + Send + Clone + 'static,
    T: FnOnce() -> Option<u64> + Send + 'static,
    F: FnOnce(&mut dyn FnMut(Progress), &CancelToken) -> JobResult + Send + 'static,
{
    let notify_total = notify.clone();
    spawn(notify, move |progress, cancel| {
        if let Some(bytes) = total() {
            notify_total(JobResult::Total { bytes });
        }
        work(progress, cancel)
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<String> {
        vec![
            "a.txt".to_string(),
            "b.txt".to_string(),
            "c.txt".to_string(),
        ]
    }

    #[test]
    fn one_answer_keeps_one_pass() {
        let files = files();
        let overwrite = plan_extraction(
            &files,
            &[],
            &[("a.txt".to_string(), ConflictAction::Overwrite)],
            None,
        );
        assert!(!overwrite.mixed);
        assert_eq!(overwrite.overwrite, OverwriteMode::Overwrite);
        assert!(overwrite.skipped.is_empty());

        let rename = plan_extraction(
            &files,
            &[],
            &[("a.txt".to_string(), ConflictAction::Rename)],
            None,
        );
        assert!(!rename.mixed);
        assert_eq!(rename.overwrite, OverwriteMode::AutoRenameExtracting);

        let skip = plan_extraction(
            &files,
            &[],
            &[("a.txt".to_string(), ConflictAction::Skip)],
            None,
        );
        assert!(!skip.mixed);
        assert_eq!(skip.overwrite, OverwriteMode::Skip);
        assert_eq!(skip.skipped, vec!["a.txt".to_string()]);
    }

    #[test]
    fn different_answers_split_the_files_into_passes() {
        let plan = plan_extraction(
            &files(),
            &["dir".to_string()],
            &[
                ("a.txt".to_string(), ConflictAction::Rename),
                ("b.txt".to_string(), ConflictAction::Skip),
                ("c.txt".to_string(), ConflictAction::Overwrite),
            ],
            None,
        );
        assert!(plan.mixed);
        assert_eq!(plan.rename_items, vec!["a.txt".to_string()]);
        assert_eq!(plan.skipped, vec!["b.txt".to_string()]);
        assert_eq!(plan.plain_items, vec!["c.txt".to_string()]);
        assert_eq!(plan.directories, vec!["dir".to_string()]);
    }

    #[test]
    fn no_conflicts_is_the_plain_extraction() {
        let plan = plan_extraction(&files(), &[], &[], None);
        assert!(!plan.mixed);
        assert_eq!(plan.overwrite, OverwriteMode::Overwrite);
        assert!(plan.plain_items.is_empty());
        assert!(plan.skipped.is_empty());
    }

    #[test]
    fn destination_honours_the_flat_path_modes() {
        let mut request = ExtractRequest::new("a.7z", "/tmp/out");
        request.restore_paths = false;
        assert_eq!(
            destination(&request, "dir/x.txt", None),
            PathBuf::from("x.txt")
        );

        request.restore_paths = true;
        request.path_mode = PathMode::NoPaths;
        assert_eq!(
            destination(&request, "dir/x.txt", None),
            PathBuf::from("x.txt")
        );
    }

    #[test]
    fn eliminate_root_duplication_strips_the_root_folder() {
        let mut request = ExtractRequest::new("a.7z", "/tmp/mixed");
        request.eliminate_root_duplication = true;
        let entries = [ArchiveEntry {
            path: "mixed/x.txt".to_string(),
            ..ArchiveEntry::default()
        }];
        let strip = strip_root(&request, &entries);
        assert_eq!(strip.as_deref(), Some("mixed"));
        assert_eq!(
            destination(&request, "mixed/x.txt", strip.as_deref()),
            PathBuf::from("x.txt")
        );

        request.eliminate_root_duplication = false;
        assert_eq!(strip_root(&request, &entries), None);
        assert_eq!(
            destination(&request, "mixed/x.txt", None),
            PathBuf::from("mixed/x.txt")
        );
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;
    use std::fs;

    #[test]
    fn write_back_updates_the_archive_and_keeps_a_backup() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = std::env::temp_dir().join(format!("zs-edit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("one.txt"), b"old").unwrap();
        fs::write(base.join("two.txt"), b"keep").unwrap();
        let archive = base.join("a.7z");
        let mut compress = CompressRequest::new(&archive);
        compress.items = vec!["one.txt".to_string(), "two.txt".to_string()];
        compress.working_dir = Some(base.clone());
        engine
            .compress(&compress, &mut |_| {}, &CancelToken::new())
            .unwrap();

        let edit = base.join("edit");
        fs::create_dir_all(&edit).unwrap();
        fs::write(edit.join("one.txt"), b"new contents").unwrap();
        let target = EditTarget {
            archive: archive.clone(),
            entry: "one.txt".to_string(),
            temp_dir: edit,
            password: String::new(),
        };
        write_back_now(&engine, &target, &CancelToken::new()).unwrap();

        let entries = engine.list(&ListRequest::new(&archive)).unwrap();
        let one = entries
            .iter()
            .find(|entry| entry.path == "one.txt")
            .unwrap();
        assert_eq!(one.size, "new contents".len() as u64);
        assert!(base.join("a.7z.zipbox-bak").is_file());

        let _ = fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod archive_copy_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn entries_can_be_copied_between_archives() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = std::env::temp_dir().join(format!("zs-arc-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("one.txt"), b"one").unwrap();
        std::fs::write(base.join("base.txt"), b"base").unwrap();
        let source = base.join("source.7z");
        let target = base.join("target.7z");
        for (archive, item) in [(&source, "one.txt"), (&target, "base.txt")] {
            let mut request = CompressRequest::new(archive);
            request.items = vec![item.to_string()];
            request.working_dir = Some(base.clone());
            engine
                .compress(&request, &mut |_| {}, &CancelToken::new())
                .unwrap();
        }

        let (sender, receiver) = mpsc::channel();
        add_entries_to_archive(
            move |result| {
                let _ = sender.send(result);
            },
            engine.clone(),
            target.clone(),
            String::new(),
            vec![(source, vec!["one.txt".to_string()], String::new())],
            None,
        );
        let result = receiver.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(matches!(result, JobResult::Compressed { .. }), "{result:?}");

        let entries = engine.list(&ListRequest::new(&target)).unwrap();
        assert!(entries.iter().any(|entry| entry.path == "one.txt"));
        assert!(entries.iter().any(|entry| entry.path == "base.txt"));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod move_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;
    use std::time::Duration;

    fn make_archive(engine: &Engine, archive: &Path, working_dir: &Path, items: &[&str]) {
        let mut request = CompressRequest::new(archive);
        request.items = items.iter().map(|item| item.to_string()).collect();
        request.working_dir = Some(working_dir.to_path_buf());
        engine
            .compress(&request, &mut |_| {}, &CancelToken::new())
            .unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("zs-move-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    fn move_entries(
        engine: &Engine,
        target: &Path,
        sources: Vec<(PathBuf, Vec<String>, String)>,
    ) -> JobResult {
        let (sender, receiver) = mpsc::channel();
        move_entries_between_archives(
            move |result| {
                let _ = sender.send(result);
            },
            engine.clone(),
            target.to_path_buf(),
            String::new(),
            sources,
            None,
        );
        receiver.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    fn paths(engine: &Engine, archive: &Path) -> Vec<String> {
        let mut paths: Vec<String> = engine
            .list(&ListRequest::new(archive))
            .unwrap()
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn a_folder_moves_and_disappears_from_the_source() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = scratch("folder");
        std::fs::create_dir_all(base.join("src/docs")).unwrap();
        std::fs::write(base.join("src/docs/a.txt"), b"a").unwrap();
        std::fs::write(base.join("src/top.txt"), b"top").unwrap();
        std::fs::write(base.join("base.txt"), b"base").unwrap();
        let source = base.join("source.7z");
        let target = base.join("target.7z");
        make_archive(&engine, &source, &base.join("src"), &["docs", "top.txt"]);
        make_archive(&engine, &target, &base, &["base.txt"]);

        let result = move_entries(
            &engine,
            &target,
            vec![(source.clone(), vec!["docs".to_string()], String::new())],
        );
        assert!(
            matches!(result, JobResult::Moved { count: 1, .. }),
            "{result:?}"
        );

        assert_eq!(paths(&engine, &source), vec!["top.txt".to_string()]);
        assert_eq!(
            paths(&engine, &target),
            vec![
                "base.txt".to_string(),
                "docs".to_string(),
                "docs/a.txt".to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_failed_delete_takes_the_copies_back() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = scratch("rollback");
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(base.join("src/one.txt"), b"one").unwrap();
        std::fs::write(base.join("base.txt"), b"base").unwrap();
        let source = base.join("source.7z");
        let target = base.join("target.7z");
        make_archive(&engine, &source, &base.join("src"), &["one.txt"]);
        make_archive(&engine, &target, &base, &["base.txt"]);

        // A read-only source makes 7-Zip's delete fail.  Under root the
        // permission is ignored, so the test has nothing to prove there.
        let mut permissions = std::fs::metadata(&source).unwrap().permissions();
        permissions.set_mode(0o444);
        std::fs::set_permissions(&source, permissions).unwrap();
        if std::fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .is_ok()
        {
            return;
        }

        let result = move_entries(
            &engine,
            &target,
            vec![(source.clone(), vec!["one.txt".to_string()], String::new())],
        );
        assert!(matches!(result, JobResult::Failed { .. }), "{result:?}");

        assert_eq!(paths(&engine, &source), vec!["one.txt".to_string()]);
        assert_eq!(
            paths(&engine, &target),
            vec!["base.txt".to_string()],
            "the rolled-back copy is still in the target"
        );

        let mut permissions = std::fs::metadata(&source).unwrap().permissions();
        permissions.set_mode(0o644);
        std::fs::set_permissions(&source, permissions).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_archive_cannot_move_entries_into_itself() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = scratch("same");
        std::fs::write(base.join("one.txt"), b"one").unwrap();
        let archive = base.join("same.7z");
        make_archive(&engine, &archive, &base, &["one.txt"]);

        let result = move_entries(
            &engine,
            &archive,
            vec![(archive.clone(), vec!["one.txt".to_string()], String::new())],
        );
        assert!(matches!(result, JobResult::Failed { .. }), "{result:?}");
        assert_eq!(paths(&engine, &archive), vec!["one.txt".to_string()]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn selecting_a_folder_also_targets_the_files_inside_it() {
        let listing = vec![
            ArchiveEntry {
                path: "docs".to_string(),
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs/a.txt".to_string(),
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs/sub".to_string(),
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs/sub/b.txt".to_string(),
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs.txt".to_string(),
                ..ArchiveEntry::default()
            },
        ];
        assert_eq!(
            expand_entries(&["docs".to_string()], &listing),
            vec![
                "docs".to_string(),
                "docs/a.txt".to_string(),
                "docs/sub".to_string(),
                "docs/sub/b.txt".to_string()
            ]
        );
        assert_eq!(
            expand_entries(&["docs/sub/b.txt".to_string()], &listing),
            vec!["docs/sub/b.txt".to_string()]
        );
        // The source already lost the entry: nothing to delete.
        assert!(expand_entries(&["gone.txt".to_string()], &listing).is_empty());
    }
}

#[cfg(test)]
mod total_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("zs-total-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn the_extraction_total_counts_only_the_selected_files() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = scratch("extract");
        std::fs::write(base.join("a.txt"), b"abc").unwrap();
        std::fs::write(base.join("b.txt"), b"abcde").unwrap();
        std::fs::create_dir_all(base.join("dir")).unwrap();
        std::fs::write(base.join("dir/c.txt"), b"abcdefg").unwrap();
        let archive = base.join("t.7z");
        let mut request = CompressRequest::new(&archive);
        request.items = vec!["a.txt".to_string(), "b.txt".to_string(), "dir".to_string()];
        request.working_dir = Some(base.clone());
        engine
            .compress(&request, &mut |_| {}, &CancelToken::new())
            .unwrap();

        let out = base.join("out");
        let mut extract = ExtractRequest::new(&archive, &out);
        assert_eq!(extraction_total(&engine, &extract), Some(3 + 5 + 7));

        extract.items = vec!["a.txt".to_string()];
        assert_eq!(extraction_total(&engine, &extract), Some(3));
        extract.items = vec!["dir".to_string()];
        assert_eq!(extraction_total(&engine, &extract), Some(7));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_broken_archive_reports_no_total() {
        let engine = match Engine::detect() {
            Ok(engine) => engine,
            Err(_) => return,
        };
        let base = scratch("broken");
        let archive = base.join("broken.7z");
        std::fs::write(&archive, b"not an archive").unwrap();
        let request = ExtractRequest::new(&archive, base.join("out"));
        assert_eq!(extraction_total(&engine, &request), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_compression_total_walks_folders() {
        let base = scratch("compress");
        std::fs::write(base.join("one.bin"), b"abc").unwrap();
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("sub/two.bin"), b"abcde").unwrap();

        let mut request = CompressRequest::new(base.join("out.7z"));
        request.working_dir = Some(base.clone());
        request.items = vec!["one.bin".to_string(), "sub".to_string()];
        assert_eq!(compression_total(&request), Some(8));

        request.items = vec!["missing.bin".to_string()];
        assert_eq!(compression_total(&request), None);

        // An absolute item works as well: `join` keeps it as it is.
        request.items = vec![base.join("one.bin").display().to_string()];
        assert_eq!(compression_total(&request), Some(3));

        let _ = std::fs::remove_dir_all(&base);
    }
}
