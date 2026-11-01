//! Running the blocking engine calls away from the UI thread.
//!
//! Every 7-Zip invocation blocks; doing it on the main thread would freeze
//! the window.  The helpers here move the work to a worker thread and
//! deliver the outcome back to the component.

use std::path::PathBuf;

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
    /// Extraction finished.
    Extracted { target: PathBuf, count: usize },
    /// Compression finished.
    Compressed { archive: PathBuf },
    /// A test / delete / rename finished.
    Done { message: String },
    /// The file viewer finished reading a file.
    Viewed { title: String, content: String },
    /// Progress of the running command.
    Progress { percent: i32, file: String },
    /// Something failed; the caller decides whether to ask for a password.
    Failed { error: EngineError, context: String },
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
    pub modified: String,
}

/// Lists a local folder.
pub fn list_folder<F>(notify: F, side: Side, path: PathBuf)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress| {
        let mut entries = Vec::new();
        let dir = std::fs::read_dir(&path);

        match dir {
            Ok(reader) => {
                for item in reader.flatten() {
                    let metadata = match item.metadata() {
                        Ok(metadata) => metadata,
                        Err(_) => continue,
                    };
                    let name = item.file_name().to_string_lossy().into_owned();
                    entries.push(LocalEntry {
                        name: name.clone(),
                        path: item.path(),
                        size: metadata.len(),
                        is_dir: metadata.is_dir(),
                        is_parent: false,
                        kind: kind_name(&name, metadata.is_dir()),
                        modified: format_time(metadata.modified().ok()),
                    });
                }
            }
            Err(error) => {
                return JobResult::Failed {
                    error: EngineError::Other(error.to_string()),
                    context: format!("cannot read {}", path.display()),
                };
            }
        }

        entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        });

        JobResult::Folder {
            side,
            path,
            entries,
        }
    });
}

/// Lists an archive, reporting `PasswordRequired` when it is encrypted.
pub fn list_archive<F>(notify: F, side: Side, engine: Engine, request: ListRequest, path: PathBuf)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |_progress| match engine.list(&request) {
        Ok(entries) => JobResult::Archive {
            side,
            path,
            entries,
        },
        Err(error) => JobResult::Failed {
            error,
            context: format!("cannot open {}", path.display()),
        },
    });
}

/// Extracts an archive to `target`.
pub fn extract<F>(notify: F, engine: Engine, request: ExtractRequest, target: PathBuf)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    spawn(notify, move |progress| {
        let mut count = 0usize;
        let result = engine.extract(
            &request,
            &mut |update| {
                progress(update.clone());
                count += 1;
            },
            &CancelToken::new(),
        );
        match result {
            Ok(_) => JobResult::Extracted { target, count },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot extract to {}", target.display()),
            },
        }
    });
}

/// Compresses into an archive.
pub fn compress<F>(notify: F, engine: Engine, request: CompressRequest)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let archive = request.archive.clone();
    spawn(notify, move |progress| {
        let result = engine.compress(
            &request,
            &mut |update| {
                progress(update.clone());
            },
            &CancelToken::new(),
        );
        match result {
            Ok(_) => JobResult::Compressed { archive },
            Err(error) => JobResult::Failed {
                error,
                context: format!("cannot write {}", archive.display()),
            },
        }
    });
}

/// Runs a test / delete / rename.
pub fn simple<F>(notify: F, engine: Engine, request: SimpleRequest, verb: &str)
where
    F: Fn(JobResult) + Send + Clone + 'static,
{
    let verb = verb.to_string();
    spawn(notify, move |_progress| {
        let result = match verb.as_str() {
            "test" => engine.test(&request),
            "delete" => engine.delete(&request),
            _ => engine.rename(&request),
        }
        .map(|_| ());
        match result {
            Ok(_) => JobResult::Done {
                message: format!("{verb} finished"),
            },
            Err(error) => JobResult::Failed {
                error,
                context: format!("{verb} failed"),
            },
        }
    });
}

/// Runs a local file operation on a worker thread and delivers the
/// outcome as a [`JobResult`].  `verb` names the operation in the error
/// message when it fails.
pub fn local<F, R>(notify: F, verb: &str, work: R)
where
    F: Fn(JobResult) + Send + Clone + 'static,
    R: FnOnce() -> Result<String, EngineError> + Send + 'static,
{
    let verb = verb.to_string();
    spawn(notify, move |_progress| match work() {
        Ok(message) => JobResult::Done { message },
        Err(error) => JobResult::Failed {
            error,
            context: verb,
        },
    });
}

/// Like [`run`], but the closure only needs the progress callback.
/// Runs `work` on a worker thread and delivers its result through
/// `notify`.  Progress updates go the same way while it runs.
pub fn spawn<F, N>(notify: N, work: F)
where
    F: FnOnce(&mut dyn FnMut(Progress)) -> JobResult + Send + 'static,
    N: Fn(JobResult) + Send + Clone + 'static,
{
    std::thread::spawn(move || {
        let progress_notify = notify.clone();
        let result = work(&mut move |update| {
            progress_notify(JobResult::Progress {
                percent: update.percent,
                file: update.file.clone(),
            });
        });
        notify(result);
    });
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

pub fn format_time(time: Option<std::time::SystemTime>) -> String {
    use std::time::UNIX_EPOCH;

    let Some(time) = time else {
        return String::new();
    };
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    // A small, dependency-free formatter good enough for the list.
    let days = seconds / 86_400;
    let time_of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    let hour = time_of_day / 3_600;
    let minute = (time_of_day % 3_600) / 60;

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// Howard Hinnant's days-to-civil conversion.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Convenience for the components: the current folder of a panel.
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

impl LocalEntry {
    /// Wraps the entry as the GObject the list store holds.
    pub fn to_item(&self) -> crate::file_item::FileItem {
        crate::file_item::FileItem::new(
            &self.name,
            &self.path.to_string_lossy(),
            self.size,
            &self.kind,
            &self.modified,
            self.is_dir,
            self.is_parent,
        )
    }
}
