//! The application component: two panels, the commands and the engine work.
//!
//! The model holds everything; `update_view` copies it into the widgets.
//! Engine calls run on worker threads and come back as [`JobResult`]s.

use std::path::{Path, PathBuf};

use gtk4::gio;
use gtk4::pango;
use gtk4::prelude::*;
use relm4::prelude::*;

use zs_engine::args::{CompressRequest, ExtractRequest, ListRequest, OverwriteMode};
use zs_engine::job::Engine;
use zs_engine::ArchiveEntry;

use crate::file_item::{format_size, FileItem};
use crate::i18n::{format as tr_format, t};
use crate::jobs::{self, JobResult, LocalEntry, Side};
use crate::password::{PasswordRequest, PasswordResponse};

/// What an operation is waiting for when a password is asked.
#[derive(Debug, Clone)]
enum Pending {
    Nothing,
    Open(Side, PathBuf),
    List {
        side: Side,
        path: PathBuf,
        request: ListRequest,
    },
    Extract {
        request: ExtractRequest,
        target: PathBuf,
    },
    Compress(CompressRequest),
    /// Archives still to extract in a batch, run one after another so a
    /// shared password is asked only once.
    ExtractBatch {
        remaining: Vec<(ExtractRequest, PathBuf)>,
    },
}

/// The state of one panel.
#[derive(Debug, Default)]
struct Panel {
    folder: PathBuf,
    archive: Option<PathBuf>,
    password: String,
    inner: String,
    selected: Vec<String>,
    rows: Vec<LocalEntry>,
}

impl Panel {
    fn is_archive(&self) -> bool {
        self.archive.is_some()
    }

    fn path_text(&self) -> String {
        match &self.archive {
            Some(archive) if self.inner.is_empty() => archive.display().to_string(),
            Some(archive) => format!("{}/{}", archive.display(), self.inner),
            None => self.folder.display().to_string(),
        }
    }
}

/// The messages the component handles.
#[derive(Debug)]
pub enum Msg {
    Navigate(Side, PathBuf),
    OpenArchive(Side, PathBuf),
    GoUp(Side),
    GoHome(Side),
    Refresh(Side),
    NavigatePathBar(Side, String),
    ActivateRow(Side, String, bool),
    SelectionChanged(Side, Vec<String>),
    SetActive(Side),

    ExtractSelected,
    /// Extract whole archives - one per selected file - into folders
    /// named after each archive.  Used when the user selects archive
    /// files in a folder rather than entries inside one archive.
    ExtractArchives(Vec<PathBuf>),
    /// The Extract dialog was accepted.
    ExtractChosen(Box<crate::extract_dialog::ExtractChoice>),
    CompressSelected,
    /// The Compress dialog was accepted.
    CompressChosen(Box<crate::compress_dialog::CompressChoice>),
    DeleteSelected,
    CreateFolder(String),
    TestArchive,

    OpenFileDialog,
    OpenSelected,
    OpenWith(PathBuf),
    AskPassword(Box<PasswordRequest>),
    PasswordAnswered(PasswordResponse),

    Job(Box<JobResult>),
    ToggleTheme,
}

// ---------------------------------------------------------------------------
// widgets
// ---------------------------------------------------------------------------

struct PanelWidgets {
    path_edit: gtk::Entry,
    store: gio::ListStore,
    container: gtk::Box,
}

pub struct AppWidgets {
    left: PanelWidgets,
    right: PanelWidgets,
    status: gtk::Label,
    progress: gtk::ProgressBar,
}

pub struct AppModel {
    left: Panel,
    right: Panel,
    active: Side,
    pending: Pending,
    engine: Option<Engine>,
    dark: bool,
    status: String,
    /// Last progress report, shown by the status bar while a job runs.
    progress: Option<(i32, String)>,
    /// A password the user asked to keep for the rest of the session.
    /// Used for the next archive that needs one, so a batch of archives
    /// with the same password asks only once.
    remembered_password: Option<String>,
}

/// Sends engine results back to the component from a worker thread.
fn notifier(sender: &ComponentSender<AppModel>) -> impl Fn(JobResult) + Send + Clone + 'static {
    let sender = sender.clone();
    move |result| sender.input(Msg::Job(Box::new(result)))
}

impl AppModel {
    fn panel_mut(&mut self, side: Side) -> &mut Panel {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }

    fn panel(&self, side: Side) -> &Panel {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }

    fn active(&self) -> &Panel {
        self.panel(self.active)
    }

    /// Starts whatever the panel is showing.
    fn reload(&mut self, side: Side, sender: &ComponentSender<Self>) {
        if let Some(archive) = self.panel(side).archive.clone() {
            let Some(engine) = self.engine.clone() else {
                self.set_status(t("7-Zip engine not found"));
                return;
            };
            let mut request = ListRequest::new(&archive);
            request.password = self.panel(side).password.clone();
            self.pending = Pending::List {
                side,
                path: archive.clone(),
                request: request.clone(),
            };
            jobs::list_archive(notifier(sender), side, engine, request, archive);
            self.set_status(t("Reading the archive..."));
            return;
        }

        let folder = self.panel(side).folder.clone();
        jobs::list_folder(notifier(sender), side, folder);
    }

    /// Starts the next archive of a batch, or stops when the queue is
    /// empty.  Called once per finished extraction so a shared password
    /// is asked only once.
    fn extract_next_in_batch(
        &mut self,
        mut queue: Vec<(ExtractRequest, PathBuf)>,
        engine: Engine,
        sender: &ComponentSender<Self>,
    ) {
        let Some((mut request, target)) = queue.first().cloned() else {
            self.pending = Pending::Nothing;
            return;
        };
        queue.remove(0);
        request.password = self.remembered_password.clone().unwrap_or_default();
        self.pending = Pending::ExtractBatch { remaining: queue };
        jobs::extract(notifier(sender), engine, request, target);
        self.set_status(t("Extracting..."));
    }

    fn set_status(&mut self, text: impl Into<String>) {
        self.status = text.into();
    }

    /// Turns an engine result into state changes.
    fn handle(&mut self, result: JobResult, sender: &ComponentSender<Self>) {
        match result {
            JobResult::Folder {
                side,
                path,
                entries,
            } => {
                let panel = self.panel_mut(side);
                panel.rows = entries;
                panel.selected.clear();
                self.set_status(format!("{}", path.display()));
            }

            JobResult::Archive {
                side,
                path,
                entries,
            } => {
                let panel = self.panel_mut(side);
                panel.archive = Some(path.clone());
                panel.rows = entries.into_iter().map(archive_entry_row).collect();
                panel.selected.clear();
                self.set_status(tr_format("Opened %1", &[&path.display().to_string()]));
            }

            JobResult::Extracted { target, count } => {
                // More archives waiting in a batch?  Run the next one.
                if let Pending::ExtractBatch { remaining } =
                    std::mem::replace(&mut self.pending, Pending::Nothing)
                {
                    if let Some(engine) = self.engine.clone() {
                        let queue = remaining;
                        self.extract_next_in_batch(queue, engine, sender);
                        return;
                    }
                }
                self.set_status(format!(
                    "Extracted {} item(s) to {}",
                    if count == 0 {
                        "all".to_string()
                    } else {
                        count.to_string()
                    },
                    target.display()
                ));
                sender.input(Msg::Refresh(self.active));
            }

            JobResult::Compressed { archive } => {
                self.set_status(tr_format("Wrote %1", &[&archive.display().to_string()]));
                sender.input(Msg::Refresh(self.active));
            }

            JobResult::Done { message } => {
                self.set_status(message);
                sender.input(Msg::Refresh(self.active));
            }

            JobResult::Progress { percent, file } => {
                self.set_status(format!("{percent}%  {file}"));
                self.progress = Some((percent, file));
            }

            JobResult::Failed { error, context } => {
                if error.is_password_related() {
                    self.set_status(t("Password required"));
                    let old_pending = std::mem::replace(&mut self.pending, Pending::Nothing);
                    let request = match old_pending {
                        Pending::Open(side, path) => PasswordRequest::Open { side, path },
                        Pending::List {
                            side,
                            path,
                            request,
                        } => PasswordRequest::List {
                            side,
                            path,
                            request,
                        },
                        Pending::Extract { request, target } => {
                            PasswordRequest::Extract { request, target }
                        }
                        Pending::Compress(request) => PasswordRequest::Compress { request },
                        Pending::ExtractBatch { remaining } => {
                            // Ask for the password of the first archive
                            // in the queue.  The queue is kept as it is:
                            // once the password is known it is reused for
                            // every archive that follows.
                            let (request, target) = match remaining.first() {
                                Some((request, target)) => (request.clone(), target.clone()),
                                None => return,
                            };
                            self.pending = Pending::ExtractBatch { remaining };
                            PasswordRequest::Extract { request, target }
                        }
                        Pending::Nothing => return,
                    };
                    sender.input(Msg::AskPassword(Box::new(request)));
                } else {
                    self.set_status(tr_format("%1: %2", &[&context, &error.to_string()]));
                }
            }
        }
    }
}

// Implemented by hand: the window is built imperatively rather than with
// the `view!` macro, which keeps the two panels symmetrical and lets the
// factories be written as small helpers.
impl Component for AppModel {
    type Input = Msg;
    type Output = ();
    type Init = Option<PathBuf>;
    type CommandOutput = ();
    type Root = gtk::ApplicationWindow;
    type Widgets = AppWidgets;

    fn init_root() -> Self::Root {
        gtk::ApplicationWindow::default()
    }

    fn init(
        initial: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let mut model = AppModel {
            left: Panel::default(),
            right: Panel::default(),
            active: Side::Left,
            pending: Pending::Nothing,
            engine: Engine::detect().ok(),
            dark: false,
            status: t("Ready"),
            progress: None,
            remembered_password: None,
        };
        model.left.folder = jobs::home();
        model.right.folder = jobs::home();

        let widgets = build(&root, &sender);
        sender.input(Msg::Refresh(Side::Left));
        sender.input(Msg::Refresh(Side::Right));

        // Open whatever the command line named.
        if let Some(path) = initial {
            if path.is_dir() {
                sender.input(Msg::Navigate(Side::Left, path));
            } else if path.exists() {
                sender.input(Msg::OpenArchive(Side::Left, path));
            }
        }

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Msg, sender: ComponentSender<Self>, root: &Self::Root) {
        match msg {
            Msg::Navigate(side, path) => {
                let panel = self.panel_mut(side);
                panel.archive = None;
                panel.password.clear();
                panel.inner.clear();
                panel.folder = path;
                self.reload(side, &sender);
            }

            Msg::OpenArchive(side, path) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                // Remember where the archive lives: it is the folder the
                // panel goes back to and the default extraction target.
                if let Some(parent) = path.parent() {
                    self.panel_mut(side).folder = parent.to_path_buf();
                }
                let mut request = ListRequest::new(&path);
                request.password = self.panel(side).password.clone();
                self.pending = Pending::List {
                    side,
                    path: path.clone(),
                    request: request.clone(),
                };
                jobs::list_archive(notifier(&sender), side, engine, request, path);
                self.set_status(t("Reading the archive..."));
            }

            Msg::GoUp(side) => {
                let (folder, archive, inner) = {
                    let panel = self.panel(side);
                    (
                        panel.folder.clone(),
                        panel.archive.clone(),
                        panel.inner.clone(),
                    )
                };
                match archive {
                    Some(archive) if inner.is_empty() => {
                        let parent = archive
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(jobs::home);
                        sender.input(Msg::Navigate(side, parent));
                    }
                    Some(_) => {
                        let parent = match inner.rfind('/') {
                            Some(index) => inner[..index].to_string(),
                            None => String::new(),
                        };
                        self.panel_mut(side).inner = parent;
                        self.reload(side, &sender);
                    }
                    None => {
                        if let Some(parent) = folder.parent() {
                            sender.input(Msg::Navigate(side, parent.to_path_buf()));
                        }
                    }
                }
            }

            Msg::GoHome(side) => sender.input(Msg::Navigate(side, jobs::home())),

            Msg::Refresh(side) => self.reload(side, &sender),

            Msg::NavigatePathBar(side, text) => {
                let path = PathBuf::from(text.trim());
                if path.is_dir() {
                    sender.input(Msg::Navigate(side, path));
                } else if path.exists() {
                    sender.input(Msg::OpenArchive(side, path));
                } else {
                    self.set_status(t("No such folder"));
                }
            }

            Msg::ActivateRow(side, name, is_dir) => {
                if name == ".." {
                    sender.input(Msg::GoUp(side));
                    return;
                }
                if self.panel(side).is_archive() {
                    if is_dir {
                        let inner = {
                            let panel = self.panel(side);
                            if panel.inner.is_empty() {
                                name.clone()
                            } else {
                                format!("{}/{}", panel.inner, name)
                            }
                        };
                        self.panel_mut(side).inner = inner;
                        self.reload(side, &sender);
                    } else {
                        self.set_status(tr_format("Use Extract to unpack %1", &[&name]));
                    }
                    return;
                }

                let target = self.panel(side).folder.join(&name);
                if is_dir {
                    sender.input(Msg::Navigate(side, target));
                } else if is_archive_name(&name) {
                    sender.input(Msg::OpenArchive(side, target));
                } else {
                    self.set_status(t("Double click a folder or an archive"));
                }
            }

            Msg::SelectionChanged(side, names) => {
                self.panel_mut(side).selected = names;
            }

            Msg::SetActive(side) => self.active = side,

            Msg::ExtractSelected => {
                let Some(_engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                // In a folder, with archive files selected: extract each
                // one into a folder of its own, sharing one password.
                if panel.archive.is_none() {
                    let archives: Vec<PathBuf> = panel
                        .selected
                        .iter()
                        .filter(|name| is_archive_name(name))
                        .map(|name| panel.folder.join(name))
                        .filter(|path| path.is_file())
                        .collect();
                    if !archives.is_empty() {
                        sender.input(Msg::ExtractArchives(archives));
                        return;
                    }
                    self.set_status(t("Select something to extract"));
                    return;
                }
                let Some(archive) = panel.archive.clone() else {
                    self.set_status(t("Open an archive first"));
                    return;
                };
                let target = archive
                    .file_stem()
                    .map(|s| panel.folder.join(s.to_string_lossy().to_string()))
                    .unwrap_or_else(|| panel.folder.join("extracted"));

                let mut request = ExtractRequest::new(&archive, &target);
                request.items = panel.selected.clone();
                request.password = panel.password.clone();
                request.overwrite = OverwriteMode::AutoRenameExisting;

                crate::extract_dialog::show_extract_dialog(root, request, sender.clone());
            }

            Msg::ExtractArchives(archives) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                // Build the whole queue first, then run it one archive at
                // a time.  Running them all at once would ask for the
                // password once per archive: the first request is still
                // waiting for one when the rest go out.
                let mut queue: Vec<(ExtractRequest, PathBuf)> = Vec::new();
                for archive in &archives {
                    let target = archive
                        .file_stem()
                        .map(|s| {
                            archive
                                .parent()
                                .unwrap_or(std::path::Path::new("."))
                                .join(s.to_string_lossy().to_string())
                        })
                        .unwrap_or_else(|| archive.with_extension(""));
                    let mut request = ExtractRequest::new(archive, &target);
                    request.restore_paths = true;
                    request.overwrite = OverwriteMode::AutoRenameExisting;
                    request.password = self.remembered_password.clone().unwrap_or_default();
                    queue.push((request, target));
                }
                self.extract_next_in_batch(queue, engine, &sender);
            }

            Msg::ExtractChosen(choice) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let request = choice.request.clone();
                let target = request.output_dir.clone();
                self.pending = Pending::Extract {
                    request: request.clone(),
                    target: target.clone(),
                };
                jobs::extract(notifier(&sender), engine, request, target);
                self.set_status(t("Extracting..."));
            }

            Msg::CompressSelected => {
                let panel = self.active();
                if panel.is_archive() {
                    self.set_status(t("Close the archive first"));
                    return;
                }
                if panel.selected.is_empty() {
                    self.set_status(t("Select something to compress"));
                    return;
                }
                let Some(_engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };

                let files: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .map(|name| panel.folder.join(name))
                    .collect();
                let base = panel.selected[0].trim_end_matches('/').to_string();
                let archive = panel.folder.join(format!("{base}.7z"));

                let folder = files
                    .first()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .unwrap_or_else(jobs::home);

                let mut request = CompressRequest::new(&archive);
                request.items = files
                    .iter()
                    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                request.working_dir = Some(folder);

                crate::compress_dialog::show_compress_dialog(root, request, sender.clone());
            }

            Msg::CompressChosen(choice) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let request = choice.request.clone();
                self.pending = Pending::Compress(request.clone());
                jobs::compress(notifier(&sender), engine, request);
                self.set_status(t("Compressing..."));
            }

            Msg::DeleteSelected => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                let Some(archive) = panel.archive.clone() else {
                    self.set_status(t("Only entries inside an archive can be deleted"));
                    return;
                };
                let request = zs_engine::SimpleRequest {
                    archive,
                    items: panel.selected.clone(),
                    password: panel.password.clone(),
                    ..Default::default()
                };
                jobs::simple(notifier(&sender), engine, request, "delete");
                self.set_status(t("Deleting..."));
            }

            Msg::CreateFolder(name) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                let Some(archive) = panel.archive.clone() else {
                    self.set_status(t("Close the archive first"));
                    return;
                };

                // 7-Zip stores a folder as an empty directory entry.
                let staging =
                    std::env::temp_dir().join(format!("7zipshell-{}-folder", std::process::id()));
                let _ = std::fs::remove_dir_all(&staging);
                if std::fs::create_dir_all(staging.join(&name)).is_err() {
                    self.set_status(t("Cannot create a temporary folder"));
                    return;
                }

                let mut request = CompressRequest::new(&archive);
                request.append = true;
                request.items = vec![name];
                request.working_dir = Some(staging);
                request.level = 0;
                request.password = panel.password.clone();
                self.pending = Pending::Compress(request.clone());
                jobs::compress(notifier(&sender), engine, request);
                self.set_status(t("Creating a folder..."));
            }

            Msg::TestArchive => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                let Some(archive) = panel.archive.clone() else {
                    self.set_status(t("Open an archive first"));
                    return;
                };
                let request = zs_engine::SimpleRequest {
                    archive,
                    password: panel.password.clone(),
                    ..Default::default()
                };
                jobs::simple(notifier(&sender), engine, request, "test");
                self.set_status(t("Testing the archive..."));
            }

            Msg::OpenSelected => {
                if let Some(panel) = match self.active {
                    Side::Left => Some(&self.left),
                    Side::Right => Some(&self.right),
                } {
                    if let Some(entry) = panel
                        .selected
                        .first()
                        .and_then(|name| panel.rows.iter().find(|r| r.name == *name))
                    {
                        let (name, is_dir) = (entry.name.clone(), entry.is_dir);
                        sender.input(Msg::ActivateRow(self.active, name, is_dir));
                    }
                }
            }

            Msg::OpenFileDialog => {
                let sender = sender.clone();
                let dialog = gtk::FileDialog::new();
                dialog.set_title(&t("Open archive"));
                dialog.open(Some(root), None::<&gtk::gio::Cancellable>, move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            sender.input(Msg::OpenWith(path));
                        }
                    }
                });
            }

            Msg::OpenWith(path) => {
                if path.is_dir() {
                    sender.input(Msg::Navigate(Side::Left, path));
                } else if path.exists() {
                    sender.input(Msg::OpenArchive(Side::Left, path));
                } else {
                    self.set_status(t("No such folder"));
                }
            }

            Msg::AskPassword(request) => {
                let request = *request;
                let pending = match &request {
                    PasswordRequest::Open { side, path } => Pending::Open(*side, path.clone()),
                    PasswordRequest::List {
                        side,
                        path,
                        request,
                    } => Pending::List {
                        side: *side,
                        path: path.clone(),
                        request: request.clone(),
                    },
                    PasswordRequest::Extract { request, target } => Pending::Extract {
                        request: request.clone(),
                        target: target.clone(),
                    },
                    PasswordRequest::Compress { request } => Pending::Compress(request.clone()),
                };
                // A password the user asked to keep is reused without
                // asking again, so a batch of archives with the same
                // password asks only once.
                if let Some(password) = self.remembered_password.clone() {
                    self.pending = pending;
                    sender.input(Msg::PasswordAnswered(PasswordResponse {
                        password,
                        accepted: true,
                        remember: true,
                    }));
                    return;
                }
                self.pending = pending;
                show_password_dialog(root, request, sender.clone());
            }

            Msg::PasswordAnswered(response) => {
                if !response.accepted {
                    self.pending = Pending::Nothing;
                    self.set_status(t("Cancelled"));
                    return;
                }
                let password = response.password;
                if response.remember {
                    self.remembered_password = Some(password.clone());
                }
                match std::mem::replace(&mut self.pending, Pending::Nothing) {
                    Pending::Open(side, path) => {
                        self.panel_mut(side).password = password;
                        sender.input(Msg::OpenArchive(side, path));
                    }
                    Pending::List {
                        side,
                        path,
                        mut request,
                    } => {
                        request.password = password.clone();
                        self.panel_mut(side).password = password;
                        self.pending = Pending::List {
                            side,
                            path: path.clone(),
                            request: request.clone(),
                        };
                        if let Some(engine) = self.engine.clone() {
                            jobs::list_archive(notifier(&sender), side, engine, request, path);
                        }
                    }
                    Pending::Extract {
                        mut request,
                        target,
                    } => {
                        request.password = password;
                        self.pending = Pending::Extract {
                            request: request.clone(),
                            target: target.clone(),
                        };
                        if let Some(engine) = self.engine.clone() {
                            jobs::extract(notifier(&sender), engine, request, target);
                        }
                    }
                    Pending::ExtractBatch { mut remaining } => {
                        // The password applies to every archive in the
                        // queue: they were selected together and the user
                        // gave one password for all of them.
                        self.remembered_password = Some(password.clone());
                        for (request, _) in &mut remaining {
                            request.password = password.clone();
                        }
                        if let Some(engine) = self.engine.clone() {
                            self.extract_next_in_batch(remaining, engine, &sender);
                        }
                    }
                    Pending::Compress(mut request) => {
                        request.password = password;
                        self.pending = Pending::Compress(request.clone());
                        if let Some(engine) = self.engine.clone() {
                            jobs::compress(notifier(&sender), engine, request);
                        }
                    }
                    Pending::Nothing => {}
                }
            }

            Msg::Job(result) => self.handle(*result, &sender),

            Msg::ToggleTheme => {
                self.dark = !self.dark;
                if let Some(settings) = gtk4::Settings::default() {
                    settings.set_gtk_application_prefer_dark_theme(self.dark);
                }
            }
        }
    }

    fn update_view(&self, widgets: &mut Self::Widgets, _sender: ComponentSender<Self>) {
        fill_panel(&self.left, &widgets.left);
        fill_panel(&self.right, &widgets.right);
        widgets.status.set_text(&self.status);
        match &self.progress {
            Some((percent, _)) => {
                widgets.progress.set_visible(true);
                widgets
                    .progress
                    .set_fraction((*percent).clamp(0, 100) as f64 / 100.0);
            }
            None => widgets.progress.set_visible(false),
        }
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// The path bar and the store of one panel.
fn fill_panel(panel: &Panel, widgets: &PanelWidgets) {
    let text = panel.path_text();
    if widgets.path_edit.text() != text {
        widgets.path_edit.set_text(&text);
    }

    // Rebuilding is cheap next to the listing itself and keeps the store
    // and the state from drifting apart.
    widgets.store.remove_all();
    widgets.store.append(&FileItem::parent_row());
    for entry in &panel.rows {
        widgets.store.append(&entry.to_item());
    }
}

fn archive_entry_row(entry: ArchiveEntry) -> LocalEntry {
    LocalEntry {
        // Show the full path inside the archive so nested items are
        // distinguishable in a flat list.
        name: entry.path.clone(),
        path: PathBuf::from(&entry.path),
        size: entry.size,
        is_dir: entry.is_dir,
        is_parent: false,
        kind: if entry.is_dir {
            t("Folder")
        } else if entry.is_sym_link {
            t("Link")
        } else {
            entry
                .path
                .rsplit_once('.')
                .map(|(_, e)| tr_format("%1 file", &[&e.to_uppercase()]))
                .unwrap_or_else(|| t("File"))
        },
        modified: entry
            .modified
            .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default(),
    }
}

fn is_archive_name(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "7z" | "zip" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" | "wim" | "001"
    )
}

fn describe(what: &PasswordRequest) -> String {
    match what {
        PasswordRequest::Open { path, .. } | PasswordRequest::List { path, .. } => {
            tr_format("Enter the password for %1", &[&path.display().to_string()])
        }
        PasswordRequest::Extract { target, .. } => tr_format(
            "Enter the password to extract to %1",
            &[&target.display().to_string()],
        ),
        PasswordRequest::Compress { .. } => t("Enter the password"),
    }
}

/// The password prompt; the answer is sent back as [`Msg::PasswordAnswered`].
fn show_password_dialog(
    parent: &gtk::ApplicationWindow,
    what: PasswordRequest,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Password required"))
        .default_width(380)
        .build();

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let label = gtk::Label::new(Some(&describe(&what)));
    label.set_xalign(0.0);
    label.set_wrap(true);
    outer.append(&label);

    let entry = gtk::PasswordEntry::new();
    entry.set_hexpand(true);
    entry.set_show_peek_icon(true);
    // Enter presses the default button (OK).
    entry.set_activates_default(true);
    outer.append(&entry);

    // Reuse this password for the rest of the session, so a batch of
    // archives with the same password asks only once.
    let remember = gtk::CheckButton::with_label(&t("Remember this password"));
    remember.set_active(true);
    outer.append(&remember);

    let buttons = gtk::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk::Button::with_label(&t("Cancel"));
    let ok = gtk::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let entry = entry.clone();
        let remember = remember.clone();
        ok.connect_clicked(move |_| {
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: entry.text().to_string(),
                accepted: true,
                remember: remember.is_active(),
            }));
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        cancel.connect_clicked(move |_| {
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: String::new(),
                accepted: false,
                remember: false,
            }));
            dialog.close();
        });
    }

    // One handler for both keys: Enter submits (like clicking OK),
    // Escape cancels.  The handler sits on the window, so it works no
    // matter which widget has focus - the entry, a button, or nothing.
    {
        let dialog_for_cb = dialog.clone();
        let sender = sender.clone();
        let entry_for_cb = entry.clone();
        let remember_for_cb = remember.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _code, _state| match key {
            gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                sender.input(Msg::PasswordAnswered(PasswordResponse {
                    password: entry_for_cb.text().to_string(),
                    accepted: true,
                    remember: remember_for_cb.is_active(),
                }));
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            gtk4::gdk::Key::Escape => {
                sender.input(Msg::PasswordAnswered(PasswordResponse {
                    password: String::new(),
                    accepted: false,
                    remember: false,
                }));
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            _ => gtk4::glib::Propagation::Proceed,
        });
        dialog.add_controller(keys);
    }

    // Enter in the entry also submits, for typing without any key
    // controller on the entry itself.
    {
        let dialog_for_cb = dialog.clone();
        let sender = sender.clone();
        let entry_for_cb = entry.clone();
        let remember_for_cb = remember.clone();
        entry.connect_activate(move |_| {
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: entry_for_cb.text().to_string(),
                accepted: true,
                remember: remember_for_cb.is_active(),
            }));
            dialog_for_cb.close();
        });
    }

    // Enter on a focused button presses OK.
    dialog.set_default_widget(Some(&ok));

    entry.grab_focus();
    dialog.present();
}

// ---------------------------------------------------------------------------
// window construction
// ---------------------------------------------------------------------------

fn build(root: &gtk::ApplicationWindow, sender: &ComponentSender<AppModel>) -> AppWidgets {
    root.set_title(Some("7zipShell"));
    root.set_default_size(1180, 720);

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 0);

    // ---- header bar ----------------------------------------------------
    let header = gtk::HeaderBar::new();
    root.set_titlebar(Some(&header));

    let up = gtk::Button::with_label(&t("Up"));
    let home = gtk::Button::with_label(&t("Home"));
    let refresh = gtk::Button::with_label(&t("Refresh"));
    let extract = gtk::Button::with_label(&t("Extract"));
    let compress = gtk::Button::with_label(&t("Compress"));
    let del = gtk::Button::with_label(&t("Delete"));
    let test = gtk::Button::with_label(&t("Test"));
    for button in [&up, &home, &refresh, &extract, &compress, &del, &test] {
        header.pack_start(button);
    }

    let open = gtk::Button::with_label(&t("Open..."));
    header.pack_end(&open);

    let open_item = gtk::Button::with_label(&t("Open"));
    header.pack_start(&open_item);

    let theme = gtk::Button::with_label(&t("Theme"));
    header.pack_end(&theme);

    // A menu with everything, so the actions work whether or not the
    // keyboard shortcuts do.
    {
        use gtk4::gio;
        let menu = gio::Menu::new();
        menu.append(Some(&t("Extract")), Some("win.extract"));
        menu.append(Some(&t("Compress")), Some("win.compress"));
        menu.append(Some(&t("New Folder")), Some("win.new-folder"));
        menu.append(Some(&t("Delete")), Some("win.delete"));
        menu.append(Some(&t("Test")), Some("win.test"));
        menu.append(Some(&t("Refresh")), Some("win.refresh"));
        menu.append(Some(&t("Theme")), Some("win.theme"));

        let menu_button = gtk4::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_menu_model(Some(&menu));
        menu_button.set_tooltip_text(Some(&t("Menu")));
        header.pack_end(&menu_button);

        let window = root.clone();

        let s_extract = sender.clone();
        let action = gio::SimpleAction::new("extract", None);
        action.connect_activate(move |_, _| s_extract.input(Msg::ExtractSelected));
        window.add_action(&action);

        let s_compress = sender.clone();
        let action = gio::SimpleAction::new("compress", None);
        action.connect_activate(move |_, _| s_compress.input(Msg::CompressSelected));
        window.add_action(&action);

        let s_new_folder = sender.clone();
        let action = gio::SimpleAction::new("new-folder", None);
        action.connect_activate(move |_, _| {
            s_new_folder.input(Msg::CreateFolder("New Folder".to_string()))
        });
        window.add_action(&action);

        let s_delete = sender.clone();
        let action = gio::SimpleAction::new("delete", None);
        action.connect_activate(move |_, _| s_delete.input(Msg::DeleteSelected));
        window.add_action(&action);

        let s_test = sender.clone();
        let action = gio::SimpleAction::new("test", None);
        action.connect_activate(move |_, _| s_test.input(Msg::TestArchive));
        window.add_action(&action);

        let s_refresh = sender.clone();
        let action = gio::SimpleAction::new("refresh", None);
        action.connect_activate(move |_, _| s_refresh.input(Msg::Refresh(Side::Left)));
        window.add_action(&action);

        let s_theme = sender.clone();
        let action = gio::SimpleAction::new("theme", None);
        action.connect_activate(move |_, _| s_theme.input(Msg::ToggleTheme));
        window.add_action(&action);

        // Keyboard shortcuts, bound through the application so they work
        // even where GTK has its own binding for the same key - F6 is
        // GTK's "cycle focus" key.
        // The window is not yet in an application at this point, so the
        // accelerators are bound the first time the window is mapped.
        let window_for_accels = root.clone();
        root.connect_map(move |window| {
            if let Some(app) = window.application() {
                app.set_accels_for_action("win.extract", &["F5"]);
                app.set_accels_for_action("win.compress", &["F6"]);
                app.set_accels_for_action("win.new-folder", &["F7"]);
                app.set_accels_for_action("win.delete", &["Delete"]);
                app.set_accels_for_action("win.test", &["F8"]);
                app.set_accels_for_action("win.refresh", &["F2"]);
                let _ = &window_for_accels;
            }
        });
    }

    // ---- two panels ----------------------------------------------------
    let split = gtk::Paned::new(gtk4::Orientation::Horizontal);
    split.set_vexpand(true);

    let left = build_panel(sender, Side::Left);
    let right = build_panel(sender, Side::Right);
    split.set_start_child(Some(&left.container));
    split.set_end_child(Some(&right.container));
    split.set_position(580);
    outer.append(&split);

    // ---- status --------------------------------------------------------
    let status_box = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    status_box.set_margin_start(8);
    status_box.set_margin_end(8);
    status_box.set_margin_top(4);
    status_box.set_margin_bottom(4);

    let status = gtk::Label::new(Some("Ready"));
    status.set_xalign(0.0);
    status.set_hexpand(true);
    status.set_ellipsize(pango::EllipsizeMode::End);

    let progress = gtk::ProgressBar::new();
    progress.set_show_text(true);
    progress.set_hexpand(true);
    progress.set_visible(false);

    status_box.append(&status);
    status_box.append(&progress);
    outer.append(&status_box);

    root.set_child(Some(&outer));

    // ---- wiring --------------------------------------------------------
    macro_rules! on_click {
        ($button:expr, $msg:expr) => {{
            let sender = sender.clone();
            $button.connect_clicked(move |_| sender.input($msg));
        }};
    }
    on_click!(up, Msg::GoUp(Side::Left));
    on_click!(home, Msg::GoHome(Side::Left));
    on_click!(refresh, Msg::Refresh(Side::Left));
    on_click!(extract, Msg::ExtractSelected);
    on_click!(compress, Msg::CompressSelected);
    on_click!(del, Msg::DeleteSelected);
    on_click!(test, Msg::TestArchive);
    on_click!(theme, Msg::ToggleTheme);
    on_click!(open, Msg::OpenFileDialog);
    on_click!(open_item, Msg::OpenSelected);

    // Keyboard shortcuts are bound through the application, above.

    // ---- two panels ----------------------------------------------------
    let split = gtk::Paned::new(gtk4::Orientation::Horizontal);
    split.set_vexpand(true);

    let left = build_panel(sender, Side::Left);
    let right = build_panel(sender, Side::Right);
    split.set_start_child(Some(&left.container));
    split.set_end_child(Some(&right.container));
    split.set_position(580);
    outer.append(&split);

    // ---- status --------------------------------------------------------
    let status_box = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    status_box.set_margin_start(8);
    status_box.set_margin_end(8);
    status_box.set_margin_top(4);
    status_box.set_margin_bottom(4);

    let status = gtk::Label::new(Some("Ready"));
    status.set_xalign(0.0);
    status.set_hexpand(true);
    status.set_ellipsize(pango::EllipsizeMode::End);

    let progress = gtk::ProgressBar::new();
    progress.set_show_text(true);
    progress.set_hexpand(true);
    progress.set_visible(false);

    status_box.append(&status);
    status_box.append(&progress);
    outer.append(&status_box);

    root.set_child(Some(&outer));

    // ---- wiring --------------------------------------------------------
    macro_rules! on_click {
        ($button:expr, $msg:expr) => {{
            let sender = sender.clone();
            $button.connect_clicked(move |_| sender.input($msg));
        }};
    }
    on_click!(up, Msg::GoUp(Side::Left));
    on_click!(home, Msg::GoHome(Side::Left));
    on_click!(refresh, Msg::Refresh(Side::Left));
    on_click!(extract, Msg::ExtractSelected);
    on_click!(compress, Msg::CompressSelected);
    on_click!(del, Msg::DeleteSelected);
    on_click!(test, Msg::TestArchive);
    on_click!(theme, Msg::ToggleTheme);
    on_click!(open, Msg::OpenFileDialog);
    on_click!(open_item, Msg::OpenSelected);

    // Keyboard shortcuts are bound through the application, above.

    AppWidgets {
        left,
        right,
        status,
        progress,
    }
}

fn build_panel(sender: &ComponentSender<AppModel>, side: Side) -> PanelWidgets {
    let container = gtk::Box::new(gtk4::Orientation::Vertical, 4);
    container.set_margin_top(4);
    container.set_margin_bottom(4);
    container.set_margin_start(4);
    container.set_margin_end(4);

    let path_edit = gtk::Entry::new();
    path_edit.set_hexpand(true);
    container.append(&path_edit);

    let store = gio::ListStore::new::<FileItem>();
    let selection = gtk::SingleSelection::new(Some(store.clone()));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);

    let view = gtk::ColumnView::new(Some(selection.clone()));
    view.set_hexpand(true);
    view.set_vexpand(true);

    view.append_column(&text_column(&t("Name"), 0.0, |item: &FileItem| {
        let mut name = item.name();
        if item.is_dir() && name != ".." {
            name.push('/');
        }
        name
    }));
    view.append_column(&text_column(&t("Size"), 1.0, |item: &FileItem| {
        if item.is_dir() {
            String::new()
        } else {
            format_size(item.size())
        }
    }));
    view.append_column(&text_column(&t("Type"), 0.0, |item: &FileItem| item.kind()));
    view.append_column(&text_column(&t("Modified"), 0.0, |item: &FileItem| {
        item.modified()
    }));

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&view));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    container.append(&scroll);

    // ---- signals -------------------------------------------------------
    {
        let sender = sender.clone();
        path_edit.connect_activate(move |entry| {
            sender.input(Msg::NavigatePathBar(side, entry.text().to_string()));
        });
    }
    {
        // Double click opens a row.
        //
        // The row is remembered as the selection changes: the second
        // press of a double click clears the selection before the click is
        // delivered.  The double click itself is recognised from the two
        // release times and positions, which is more dependable than
        // relying on the gesture's press counter.
        let current = std::rc::Rc::new(std::cell::RefCell::new(None::<(String, bool)>));
        {
            let current = current.clone();
            let sender = sender.clone();
            selection.connect_selection_changed(move |selection, _, _| {
                let mut names = Vec::new();
                for index in 0..selection.n_items() {
                    if let Some(item) = selection.item(index).and_downcast::<FileItem>() {
                        if !item.is_parent() {
                            names.push(item.name());
                        }
                    }
                }
                *current.borrow_mut() = selection
                    .selected_item()
                    .and_downcast::<FileItem>()
                    .map(|item| (item.name(), item.is_dir()));
                sender.input(Msg::SelectionChanged(side, names));
            });
        }

        // The view's own activation: this is what GTK fires on a double
        // click or Enter, and it gives the position of the row.
        {
            let sender = sender.clone();
            let store = store.clone();
            view.connect_activate(move |_, position| {
                if let Some(item) = store.item(position).and_downcast::<FileItem>() {
                    sender.input(Msg::ActivateRow(side, item.name(), item.is_dir()));
                }
            });
        }

        let last_click = std::rc::Rc::new(std::cell::RefCell::new(
            Option::<(std::time::Instant, f64, f64)>::None,
        ));
        let sender = sender.clone();
        let click = gtk::GestureClick::new();
        click.set_button(1);
        click.connect_released(move |_, _presses, x, y| {
            const DOUBLE_CLICK_MS: u128 = 500;
            const DOUBLE_CLICK_DISTANCE: f64 = 6.0;

            let now = std::time::Instant::now();
            let mut previous = last_click.borrow_mut();
            let is_double = previous
                .as_ref()
                .map(|(when, px, py)| {
                    now.duration_since(*when).as_millis() < DOUBLE_CLICK_MS
                        && (x - *px).hypot(y - *py) < DOUBLE_CLICK_DISTANCE
                })
                .unwrap_or(false);
            *previous = Some((now, x, y));

            if is_double {
                if let Some((name, is_dir)) = current.borrow().clone() {
                    sender.input(Msg::ActivateRow(side, name, is_dir));
                }
            }
        });
        view.add_controller(click);
    }
    {
        // Enter opens the selected row.
        let sender = sender.clone();
        let selection = selection.clone();
        let key = gtk::EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            use gtk4::gdk::Key;
            if keyval == Key::Return || keyval == Key::KP_Enter {
                if let Some(item) = selection.selected_item().and_downcast::<FileItem>() {
                    sender.input(Msg::ActivateRow(side, item.name(), item.is_dir()));
                    return gtk4::glib::Propagation::Stop;
                }
            }
            gtk4::glib::Propagation::Proceed
        });
        view.add_controller(key);
    }
    {
        // Track which panel the user is working in.
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        path_edit.add_controller(focus);
    }
    {
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        view.add_controller(focus);
    }

    PanelWidgets {
        path_edit,
        store,
        container,
    }
}

/// A column that renders one property of the row as text.
fn text_column(
    title: &str,
    xalign: f32,
    text: impl Fn(&FileItem) -> String + 'static,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let label = gtk::Label::new(None);
        label.set_xalign(xalign);
        label.set_ellipsize(pango::EllipsizeMode::End);
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&label));
        }
    });
    let text = std::rc::Rc::new(text);
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(label)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Label>(),
        ) else {
            return;
        };
        label.set_text(&text(&entry));
    });
    gtk::ColumnViewColumn::new(Some(title), Some(factory))
}
