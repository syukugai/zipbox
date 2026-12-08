//! The application component: two panels, the commands and the engine work.
//!
//! The model holds everything; `update_view` copies it into the widgets.
//! Engine calls run on worker threads and come back as [`JobResult`]s.

use std::path::{Path, PathBuf};

use gtk4::gio;
use gtk4::pango;
use gtk4::prelude::*;
use relm4::prelude::*;

use zs_engine::args::{CompressRequest, ExtractRequest, ListRequest, OverwriteMode, SimpleRequest};
use zs_engine::job::Engine;
use zs_engine::ArchiveEntry;

use crate::dialogs;
use crate::file_item::{format_size, natural_cmp, FileItem};
use crate::i18n::{format as tr_format, t};
use crate::jobs::{self, JobResult, LocalEntry, Side};
use crate::menu::{self, Command};
use crate::ops;
use crate::password::{PasswordRequest, PasswordResponse};

/// The selection commands of the Edit menu.  They run against the list
/// store of the active panel in `update_view`, which is the one place
/// that can reach the widgets.
#[derive(Debug, Clone)]
pub enum SelectOp {
    All,
    None,
    Invert,
    /// A wildcard mask: `true` adds the matches, `false` removes them.
    Mask(String, bool),
    /// The extension of the focused item; `true` adds, `false` removes.
    ByType(bool),
}

/// The row a right-click landed on: the cells remember it for the menu
/// gesture on the view.  `None` when the last click was not on a row.
type RowHit = std::rc::Rc<std::cell::Cell<Option<u32>>>;

/// What a cell needs to start a drag: the row it shows, the selection
/// and the archive the panel has open, if any.
#[derive(Clone)]
struct RowDrag {
    hit: RowHit,
    selection: gtk::MultiSelection,
    origin: std::rc::Rc<std::cell::RefCell<Option<PathBuf>>>,
    /// The password of the open archive, for staging its entries when
    /// they are dragged to another program.
    password: std::rc::Rc<std::cell::RefCell<String>>,
    engine: Option<Engine>,
}

/// One dragged row: a real file, or an entry of an open archive.
#[derive(Debug, Clone)]
pub enum DropItem {
    File(PathBuf),
    /// An entry at `entry` (its path inside the archive) of `archive`.
    Entry {
        archive: PathBuf,
        entry: String,
    },
}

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
        plan: jobs::ExtractPlan,
    },
    /// The archive is being read to find target files that already exist.
    /// `ask` is true when the conflict dialog should appear; the Skip
    /// mode of the Extract dialog only needs the names for the report.
    ExtractCheck {
        request: ExtractRequest,
        target: PathBuf,
        ask: bool,
    },
    Compress(CompressRequest),
    /// Archives still to extract in a batch, run one after another so a
    /// shared password is asked only once.  The one running (or waiting
    /// for its password) stays at the front, so a failed attempt is
    /// retried instead of being dropped.
    ExtractBatch {
        current: (ExtractRequest, PathBuf),
        remaining: Vec<(ExtractRequest, PathBuf)>,
    },
    /// Archives still to test: the one running and those after it.
    TestBatch {
        current: PathBuf,
        remaining: Vec<PathBuf>,
    },
}

/// What an operation wants the listing that follows it to select.
#[derive(Debug, Clone)]
enum Reveal {
    /// Select these paths; rows that are gone are skipped.
    Names(Vec<PathBuf>),
    /// Select every row that was not there when the operation started.
    Added,
}

/// The wish above with the old rows filled in, ready for the listing.
#[derive(Debug, Clone)]
enum SelectRows {
    Names(Vec<PathBuf>),
    Added(std::collections::HashSet<String>),
}

/// Aggregate progress of a batch of archives extraction runs one after
/// another.  Each 7-Zip process reports 0..100 for its own archive; the
/// bar has to show the whole batch instead of restarting per archive.
#[derive(Debug, Clone, Copy, Default)]
struct BatchProgress {
    /// Combined size of the archives in the batch, in bytes.
    total: u64,
    /// Size of the archives that already finished.
    done: u64,
    /// Size of the archive running now.
    current: u64,
}

impl BatchProgress {
    /// The overall percentage when `percent` of the running archive is
    /// done.  The archive sizes are the weights; a decompressed size is
    /// not known before 7-Zip has read the archive.
    fn overall(&self, percent: i32) -> i32 {
        if self.total == 0 {
            return percent.clamp(0, 100);
        }
        let part = self.current.saturating_mul(percent.clamp(0, 100) as u64) / 100;
        let done = self.done.saturating_add(part).min(self.total);
        (done.saturating_mul(100) / self.total).min(100) as i32
    }
}

/// Size of one archive, used to weigh it inside a batch.  A missing
/// size still moves the bar: it counts as one byte.
fn archive_weight(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|meta| meta.len().max(1))
        .unwrap_or(1)
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// Keeps the selected names that still have a row.
fn retained_selection(rows: &[LocalEntry], names: &[String]) -> Vec<String> {
    let have: std::collections::HashSet<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    names
        .iter()
        .filter(|name| have.contains(name.as_str()))
        .cloned()
        .collect()
}

/// Keeps the selected paths that still have a row.  Paths, unlike
/// names, are unambiguous in the flat view, where a row's name is its
/// path below the panel's folder.
fn retained_paths(rows: &[LocalEntry], paths: &[PathBuf]) -> Vec<String> {
    let wanted: std::collections::HashSet<&Path> =
        paths.iter().map(|path| path.as_path()).collect();
    rows.iter()
        .filter(|row| wanted.contains(row.path.as_path()))
        .map(|row| row.name.clone())
        .collect()
}

/// Picks the rows the rebuilt list has to select.  A refresh of the
/// same view keeps the selection and applies what an operation asked
/// for; a different folder or archive starts with nothing selected.
fn select_after_listing(panel: &mut Panel, same: bool, reveal: Option<SelectRows>) {
    if !same {
        panel.selected.clear();
        panel.focused = None;
        return;
    }
    panel.selected = match reveal {
        Some(SelectRows::Names(paths)) => retained_paths(&panel.rows, &paths),
        Some(SelectRows::Added(old)) => panel
            .rows
            .iter()
            .filter(|row| !old.contains(&row.name))
            .map(|row| row.name.clone())
            .collect(),
        None => {
            let old = std::mem::take(&mut panel.selected);
            retained_selection(&panel.rows, &old)
        }
    };
    if let Some(focused) = panel.focused.clone() {
        if !panel.rows.iter().any(|row| row.name == focused) {
            panel.focused = None;
        }
    }
}

/// The state of one panel.
#[derive(Debug, Default)]
struct Panel {
    /// The folder shown when no archive is open.
    folder: PathBuf,
    archive: Option<PathBuf>,
    password: String,
    inner: String,
    selected: Vec<String>,
    focused: Option<String>,
    rows: Vec<LocalEntry>,
    /// Bumped whenever `rows` is replaced, so the view can tell whether
    /// it has to rebuild its store: rebuilding moves the cursor back to
    /// the first row.
    version: u64,
    /// The listing that is running and the folder it walks: a change
    /// folds into it instead of starting a second walk of the tree.
    listing: Option<zs_engine::job::CancelToken>,
    listing_folder: Option<PathBuf>,
    /// A change came while the listing was running: list again after it.
    stale: bool,
    /// Whether this panel shows its hidden files - the button of the
    /// toolbar speaks for the panel in use.
    show_hidden: bool,
    /// Sort key: 0 name, 1 type, 2 date, 3 size, 4 unsorted.
    sort_key: u8,
    sort_ascending: bool,
    /// View mode: 0 large icons, 1 small icons, 2 list, 3 details.
    view_mode: u8,
    /// Folder monitor behind View ▸ Auto Refresh; None when it is off.
    monitor: Option<gtk4::gio::FileMonitor>,
    /// The folder or archive the rows were listed from.  A refresh of
    /// the same view keeps what is selected; moving elsewhere drops it.
    listed: Option<PathBuf>,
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

/// Where the keyboard should go after the view is rebuilt.
#[derive(Debug, Clone, Copy)]
enum FocusTarget {
    Path(Side),
    List(Side),
}

/// The messages the component handles.
#[derive(Debug)]
pub enum Msg {
    Navigate(Side, PathBuf),
    OpenArchive(Side, PathBuf),
    GoUp(Side),
    Refresh(Side),
    NavigatePathBar(Side, String),
    ActivateRow(Side, String, bool),
    SelectionChanged(Side, Vec<String>, Option<String>),
    SetActive(Side),

    /// A menu, toolbar or shortcut command.
    Command(Command),
    SetTwoPanels(bool),
    SetToolbarArchive(bool),
    SetToolbarStandard(bool),
    SetToolbarLarge(bool),
    SetToolbarButtonsText(bool),
    /// View ▸ Path Bar.
    SetPathBar(bool),
    /// Sort by a menu/keyboard key (4 = unsorted).
    SortMenu(u8),
    /// View ▸ the icon modes: 0 large, 1 small, 2 list, 3 details.
    SetViewMode(u8),
    /// The view switch over one panel's list: 0 large icons, 3 details.
    PanelViewMode(Side, u8),
    /// The user clicked a column header: the new key and direction.
    ColumnSorted(u8, bool),
    /// One of the Edit menu selection commands.
    SelectOp(SelectOp),
    /// View ▸ Flat View.
    SetFlat(bool),
    SetShowHidden(bool),
    /// View ▸ Auto Refresh.
    SetAutoRefresh(bool),
    /// View ▸ the date submenu: precision 0..4 and the UTC switch.
    SetTimestampLevel(u8),
    SetTimestampUtc(bool),
    FocusPath(Side),
    FocusList(Side),

    ExtractSelected,
    /// The quick extract of the shell extension: unpack here, or into a
    /// folder named after the archive, without a dialog.
    ExtractQuick {
        into_own_folder: bool,
    },
    /// The quick add of the shell extension: pack the selection into
    /// "<name>.7z" or "<name>.zip" without a dialog.
    AddQuick {
        zip: bool,
    },
    /// Extract whole archives - one per selected file - into folders
    /// named after each archive.  Used when the user selects archive
    /// files in a folder rather than entries inside one archive.
    ExtractArchives(Vec<PathBuf>),
    /// The Extract dialog was accepted.
    ExtractChosen(Box<crate::extract_dialog::ExtractChoice>),
    /// The conflict dialog was accepted: what to do with each existing
    /// file.  `files` and `dirs` are the archive entries the check found.
    ExtractPlan {
        request: ExtractRequest,
        target: PathBuf,
        files: Vec<String>,
        dirs: Vec<String>,
        actions: Vec<(String, jobs::ConflictAction)>,
        strip_root: Option<String>,
    },
    /// The conflict dialog was closed without an answer.
    ExtractCancelled,
    CompressSelected,
    /// The Compress dialog was accepted.
    CompressChosen(Box<crate::compress_dialog::CompressChoice>),
    DeleteSelected(bool),
    /// A permanent deletion the user confirmed.  The selection is the one
    /// the confirmation dialog was opened for.
    DeleteConfirmed {
        archive: Option<PathBuf>,
        items: Vec<String>,
        folder: PathBuf,
        password: String,
    },
    CreateFolder(String),
    TestArchive,
    RenameTo(String),
    CopyTo(PathBuf),
    MoveTo(PathBuf),
    CreateFile(String),
    MakeLink {
        name: String,
        target: String,
        hard: bool,
    },
    SplitFile(u64),
    CombineTo(PathBuf),
    ShowProperties,
    ViewItem,
    EditItem,
    /// The worker finished reading a file for the viewer.
    Viewed {
        title: String,
        content: String,
    },
    /// The Options dialog was applied (OK or Apply): the whole settings
    /// draft arrives at once.
    OptionsApplied(Box<dialogs::OptionsState>),
    /// Rows dropped onto a panel.
    Dropped {
        side: Side,
        items: Vec<DropItem>,
    },
    /// The progress window's Cancel button.
    CancelJob,
    /// Write the settings file.
    SaveConfig,
    /// Tools ▸ Delete Temporary Files: the user confirmed.
    DeleteTemporaryFiles,
    /// A chunk of the benchmark report: append `text` and move the
    /// progress bar to `percent`.
    BenchmarkChunk {
        text: String,
        percent: i32,
    },
    /// The Stop button of the benchmark window.
    BenchmarkStop,
    /// The benchmark window was closed (running or not).
    BenchmarkWindowClosed,

    OpenSelected,
    AskPassword(Box<PasswordRequest>),
    PasswordAnswered(PasswordResponse),
    Job(Box<JobResult>),
    ToggleTheme,
}

// ---------------------------------------------------------------------------
// widgets
// ---------------------------------------------------------------------------

struct PanelWidgets {
    container: gtk::Box,
    /// The address row: up button, path bar, history menu.
    path_bar: gtk::Box,
    path_edit: gtk::Entry,
    history_list: gtk::ListBox,
    /// The archive the panel shows, or None - what a drag from it means.
    drag_origin: std::rc::Rc<std::cell::RefCell<Option<PathBuf>>>,
    /// Details and list modes; the icon modes live in `grid`.
    view: gtk::ColumnView,
    grid: gtk::GridView,
    /// Switches between the list and the icon views.
    stack: gtk::Stack,
    /// The small view switch floating over the lower right corner.
    view_large: gtk::ToggleButton,
    view_small: gtk::ToggleButton,
    view_list: gtk::ToggleButton,
    view_details: gtk::ToggleButton,
    store: gio::ListStore,
    selection: gtk::MultiSelection,
    name_column: gtk::ColumnViewColumn,
    extension_column: gtk::ColumnViewColumn,
    size_column: gtk::ColumnViewColumn,
    time_column: gtk::ColumnViewColumn,
    /// The sort the view shows, so the model only re-sorts on a change.
    applied_sort: std::cell::Cell<(u8, bool)>,
    /// The view mode the grid was built for, so the factory is not
    /// rebuilt on every message.
    applied_view: std::cell::Cell<u8>,
    /// The drag wiring of the cells.
    drag: RowDrag,
    count: gtk::Label,
    selected_size: gtk::Label,
    item_size: gtk::Label,
    item_time: gtk::Label,
    /// True while the user is typing in the path bar; a listing that
    /// arrives meanwhile must not overwrite what they are typing.
    editing: std::rc::Rc<std::cell::Cell<bool>>,
    /// True while the program itself writes the path bar, so the change
    /// signal is not mistaken for user input.
    writing: std::rc::Rc<std::cell::Cell<bool>>,
    /// The panel version this store was built from.
    shown: std::cell::Cell<u64>,
}

struct ToolbarButton {
    action: &'static str,
    button: gtk::Button,
    image: gtk::Image,
    label: gtk::Label,
}

pub struct AppWidgets {
    left: PanelWidgets,
    right: PanelWidgets,
    archive_group: gtk::Box,
    file_group: gtk::Box,
    view_group: gtk::Box,
    toolbar_separator: gtk::Separator,
    file_view_separator: gtk::Separator,
    toolbar: gtk::Box,
    toolbar_buttons: Vec<ToolbarButton>,
    actions: Vec<(&'static str, gio::SimpleAction)>,
    /// The Favorites slot section and the paths it was last filled with.
    favorites: gio::Menu,
    favorites_rendered: String,
    /// The date submenu of the View menu, rebuilt when it opens.
    dates: gio::Menu,
    date_group: gio::Menu,
    date_position: i32,
    date_utc: bool,
    status: gtk::Label,
    progress: gtk::ProgressBar,
    /// The independent progress window of 7zFM: the operation, the file
    /// it is working on, the bar and a Cancel button.
    progress_window: gtk::Window,
    progress_op: gtk::Label,
    progress_file: gtk::Label,
    progress_bar: gtk::ProgressBar,
    progress_time: gtk::Label,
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
    /// Two panels or one (View ▸ 2 Panels, F9).
    two_panels: bool,
    show_archive_toolbar: bool,
    show_standard_toolbar: bool,
    large_buttons: bool,
    show_button_text: bool,
    /// View ▸ Path Bar: the address row above each panel.
    show_path_bar: bool,
    /// View ▸ Flat View: list the subfolders in one long list.
    flat: bool,
    /// View ▸ Auto Refresh: reload when the folder changes on disk.
    auto_refresh: bool,
    /// A selection command waiting for `update_view` to run it.
    pending_select: std::cell::RefCell<Option<SelectOp>>,
    /// Stops the running engine command (the progress window's Cancel).
    cancel: Option<zs_engine::job::CancelToken>,
    /// The live benchmark window, while it is open.
    benchmark: Option<dialogs::BenchmarkView>,
    /// When the running command started, for the progress window.
    started: Option<std::time::Instant>,
    /// The editor F4 opens files with; empty = the default application.
    editor: String,
    /// Where 7-Zip keeps the temporary files of an update.
    work_dir: String,
    /// The interface language of the settings; applied at the next start.
    language: String,
    /// Help ▸ Check for Updates: ask once a day on start-up.
    check_updates: bool,
    /// Seconds since the epoch of the last automatic check.
    last_update_check: u64,
    /// Options ▸ Settings ▸ Show ".." in the lists.
    show_parent: bool,
    /// Options ▸ Settings ▸ warn when files were skipped because they
    /// already exist in the target folder.
    warn_skipped: bool,
    /// Files skipped in the extraction run in progress, shown in one
    /// report when the whole operation has finished.
    skipped_files: Vec<PathBuf>,
    /// Recent folders, newest first, shared by both panels.
    history: Vec<String>,
    /// The ten Favorites slots (Alt+0..9), in `favorites`.
    bookmarks: Vec<Option<String>>,
    /// Consumed by `update_view`, which cannot take `&mut self`.
    focus_request: std::cell::RefCell<Option<FocusTarget>>,
    /// Extraction failures of the run in progress.  A batch keeps them
    /// until its last archive is done, so the report covers the whole
    /// operation instead of one dialog per archive.
    extract_failures: Vec<String>,
    /// The report waiting for `update_view`: the dialog is shown once
    /// the progress window is out of the way.
    error_dialog: std::cell::RefCell<Option<String>>,
    /// What the listing that follows a finished operation should select.
    reveal: [Option<SelectRows>; 2],
    /// Rows the active panel showed when an extraction started: the
    /// rows added since then are the files the operation produced.
    extract_baseline: Option<std::collections::HashSet<String>>,
    /// Overall progress while a batch of archives is extracted.
    extract_batch: Option<BatchProgress>,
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
            request.work_dir = self.work_dir_path();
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
        // One walk of the tree at a time.  A change that comes while the
        // panel is being listed folds into the listing that is running;
        // walking another folder cancels the old walk right away - a
        // flat view of a big tree is long, and piling walks up behind
        // each other is what once froze the machine.
        {
            let panel = self.panel_mut(side);
            if panel.listing.is_some() {
                if panel.listing_folder.as_deref() == Some(folder.as_path()) {
                    panel.stale = true;
                    return;
                }
                if let Some(token) = panel.listing.take() {
                    token.cancel();
                }
                panel.listing_folder = None;
            }
        }
        let show_hidden = self.panel(side).show_hidden;
        let token = if self.flat {
            jobs::list_folder_flat(notifier(sender), side, folder.clone(), show_hidden)
        } else {
            jobs::list_folder(notifier(sender), side, folder.clone(), show_hidden)
        };
        {
            let panel = self.panel_mut(side);
            panel.listing = Some(token);
            panel.listing_folder = Some(folder.clone());
        }
        self.attach_monitor(side, folder, sender);
    }

    /// Relists every panel whose view one of the changed paths belongs
    /// to.  A folder panel follows its own folder, a flat view follows
    /// anything below it and an archive panel follows the archive file
    /// itself, so an operation in the window shows its result at once
    /// without touching a panel the operation did not affect.
    ///
    /// `reveal` says what the active panel should select once its new
    /// listing arrives: the archive compression wrote, or the rows an
    /// extraction added.
    fn refresh_changed(
        &mut self,
        changed: &[PathBuf],
        reveal: Option<Reveal>,
        sender: &ComponentSender<Self>,
    ) {
        let active = self.active;
        for side in [Side::Left, Side::Right] {
            let affected = {
                let panel = self.panel(side);
                match &panel.archive {
                    Some(archive) => changed.iter().any(|path| path == archive),
                    None => changed.iter().any(|path| {
                        path == &panel.folder
                            || (self.flat
                                && (path.starts_with(&panel.folder)
                                    || panel.folder.starts_with(path)))
                    }),
                }
            };
            if !affected {
                continue;
            }
            // A folder panel can show the files the operation wrote;
            // an archive panel lists entries, not the folder's rows.
            if self.panel(side).archive.is_none() {
                if let Some(kind) = reveal.clone() {
                    let index = side_index(side);
                    let prepared = match kind {
                        Reveal::Added => {
                            // The rows added since the extraction began.
                            // A batch refreshes between archives, so the
                            // baseline cannot be the rows of right now.
                            let baseline = if side == active {
                                self.extract_baseline.clone()
                            } else {
                                None
                            };
                            let old = baseline.unwrap_or_else(|| {
                                self.panel(side)
                                    .rows
                                    .iter()
                                    .map(|row| row.name.clone())
                                    .collect()
                            });
                            SelectRows::Added(old)
                        }
                        Reveal::Names(paths) => SelectRows::Names(paths),
                    };
                    self.reveal[index] = Some(prepared);
                }
            }
            sender.input(Msg::Refresh(side));
        }
    }

    /// Watches the panel's folder when View ▸ Auto Refresh is on, so a
    /// change made outside the window shows up without a manual reload.
    fn attach_monitor(&mut self, side: Side, folder: PathBuf, sender: &ComponentSender<Self>) {
        let auto = self.auto_refresh;
        let panel = self.panel_mut(side);
        panel.monitor = None;
        if !auto {
            return;
        }
        let Ok(monitor) = gtk4::gio::File::for_path(&folder).monitor_directory(
            gtk4::gio::FileMonitorFlags::WATCH_MOVES,
            None::<&gtk4::gio::Cancellable>,
        ) else {
            return;
        };
        let sender = sender.clone();
        let pending = std::rc::Rc::new(std::cell::RefCell::new(None::<gtk4::glib::SourceId>));
        monitor.connect_changed(move |_, _, _, event| {
            if matches!(
                event,
                gtk4::gio::FileMonitorEvent::ChangesDoneHint
                    | gtk4::gio::FileMonitorEvent::Created
                    | gtk4::gio::FileMonitorEvent::Deleted
                    | gtk4::gio::FileMonitorEvent::Renamed
                    | gtk4::gio::FileMonitorEvent::MovedIn
                    | gtk4::gio::FileMonitorEvent::MovedOut
            ) {
                // A folder can change many times a second and a listing
                // walks the whole tree: the panel reloads after two
                // quiet seconds, not on every change.
                let sender = sender.clone();
                let pending = pending.clone();
                {
                    let mut slot = pending.borrow_mut();
                    if let Some(id) = slot.take() {
                        id.remove();
                    }
                }
                let armed = pending.clone();
                *pending.borrow_mut() = Some(gtk4::glib::timeout_add_local(
                    std::time::Duration::from_secs(2),
                    move || {
                        sender.input(Msg::Refresh(side));
                        *armed.borrow_mut() = None;
                        gtk4::glib::ControlFlow::Break
                    },
                ));
            }
        });
        self.panel_mut(side).monitor = Some(monitor);
    }

    /// Turns the failures of the finished extraction into one message
    /// for the modal dialog `update_view` will show.  Leftovers from an
    /// earlier run are drained here too, so nothing can pile up.
    fn report_extraction_errors(&mut self) {
        if self.extract_failures.is_empty() {
            return;
        }
        let mut message = t("The extraction finished with errors");
        for failure in self.extract_failures.drain(..) {
            message.push_str("\n\n");
            message.push_str(&failure);
        }
        *self.error_dialog.borrow_mut() = Some(message);
    }

    /// Remembers the rows the active panel shows before an extraction,
    /// so the rows the operation adds can be selected when it ends.
    fn begin_extraction_baseline(&mut self) {
        let panel = self.active();
        self.extract_baseline = if panel.archive.is_none() {
            Some(panel.rows.iter().map(|row| row.name.clone()).collect())
        } else {
            None
        };
        self.extract_batch = None;
        self.skipped_files.clear();
    }

    /// Runs an extraction with the plan the conflict dialog produced.
    fn start_planned_extraction(
        &mut self,
        request: ExtractRequest,
        target: PathBuf,
        plan: jobs::ExtractPlan,
        engine: Engine,
        sender: &ComponentSender<Self>,
    ) {
        self.pending = Pending::Extract {
            request: request.clone(),
            target: target.clone(),
            plan: plan.clone(),
        };
        self.cancel = Some(jobs::extract_with_plan(
            notifier(sender),
            engine,
            request,
            target,
            plan,
        ));
        self.set_status(t("Extracting..."));
    }

    /// Starts the next archive of a batch, or stops when the queue is
    /// empty.  Called once per finished extraction so a shared password
    /// is asked only once.
    fn extract_next_in_batch(
        &mut self,
        queue: Vec<(ExtractRequest, PathBuf)>,
        engine: Engine,
        sender: &ComponentSender<Self>,
    ) {
        self.start_extraction(queue, engine, sender, false);
    }

    /// Runs the archive that stopped for its password again.  Its weight
    /// is already counted in the batch bar, so the counters stay put.
    fn restart_extraction(
        &mut self,
        queue: Vec<(ExtractRequest, PathBuf)>,
        engine: Engine,
        sender: &ComponentSender<Self>,
    ) {
        self.start_extraction(queue, engine, sender, true);
    }

    fn start_extraction(
        &mut self,
        mut queue: Vec<(ExtractRequest, PathBuf)>,
        engine: Engine,
        sender: &ComponentSender<Self>,
        restart: bool,
    ) {
        let Some((mut request, target)) = queue.first().cloned() else {
            self.pending = Pending::Nothing;
            self.extract_batch = None;
            return;
        };
        queue.remove(0);
        // The request may already carry the password of the archive the
        // rows came from; only what a drop assembled without one falls
        // back to what the user chose to remember.
        if request.password.is_empty() {
            request.password = self.remembered_password.clone().unwrap_or_default();
        }
        // Weigh this archive inside the batch: each 7-Zip run reports
        // 0..100 for itself, and the bar must not restart for every one.
        let weight = archive_weight(&request.archive);
        if !(restart && self.extract_batch.is_some()) {
            match &mut self.extract_batch {
                Some(batch) => {
                    batch.done = batch.done.saturating_add(batch.current);
                    batch.current = weight;
                }
                None => {
                    let rest: u64 = queue
                        .iter()
                        .map(|(request, _)| archive_weight(&request.archive))
                        .sum();
                    self.extract_batch = Some(BatchProgress {
                        total: weight.saturating_add(rest),
                        done: 0,
                        current: weight,
                    });
                }
            }
        }
        // Give the bar a starting point even for an archive so small
        // that 7-Zip prints no progress at all.
        if let Some(batch) = &self.extract_batch {
            let name = target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.progress = Some((batch.overall(0), name));
        }
        self.pending = Pending::ExtractBatch {
            current: (request.clone(), target.clone()),
            remaining: queue,
        };
        self.cancel = Some(jobs::extract(notifier(sender), engine, request, target));
        self.set_status(t("Extracting..."));
    }

    /// Starts the next archive of a test run, or stops when the queue is
    /// empty.
    fn test_next(
        &mut self,
        mut queue: Vec<PathBuf>,
        engine: Engine,
        sender: &ComponentSender<Self>,
    ) {
        let Some(archive) = queue.first().cloned() else {
            self.pending = Pending::Nothing;
            return;
        };
        queue.remove(0);
        self.pending = Pending::TestBatch {
            current: archive.clone(),
            remaining: queue,
        };
        let request = SimpleRequest {
            archive,
            work_dir: self.work_dir_path(),
            ..Default::default()
        };
        self.cancel = Some(jobs::simple(notifier(sender), engine, request, "test"));
        self.set_status(t("Testing the archive..."));
    }

    fn set_status(&mut self, text: impl Into<String>) {
        self.status = text.into();
    }

    /// Remembers a folder for the address bar history, newest first.
    fn remember_folder(&mut self, path: &Path) {
        let text = path.display().to_string();
        if text.is_empty() {
            return;
        }
        self.history.retain(|entry| entry != &text);
        self.history.insert(0, text);
        self.history.truncate(20);
    }

    /// Writes the settings file: everything the window remembers.
    fn save_config(&self) {
        let folder = |panel: &Panel| match &panel.archive {
            Some(archive) => archive.display().to_string(),
            None => panel.folder.display().to_string(),
        };
        crate::config::Config {
            left_folder: folder(&self.left),
            right_folder: folder(&self.right),
            active: match self.active {
                Side::Left => 0,
                Side::Right => 1,
            },
            two_panels: self.two_panels,
            toolbar_archive: self.show_archive_toolbar,
            toolbar_standard: self.show_standard_toolbar,
            toolbar_large: self.large_buttons,
            toolbar_text: self.show_button_text,
            show_path_bar: self.show_path_bar,
            view_mode_left: self.left.view_mode,
            view_mode_right: self.right.view_mode,
            sort_left: self.left.sort_key,
            sort_right: self.right.sort_key,
            sort_asc_left: self.left.sort_ascending,
            sort_asc_right: self.right.sort_ascending,
            timestamp_level: crate::file_item::timestamp_level(),
            timestamp_utc: crate::file_item::timestamp_utc(),
            auto_refresh: self.auto_refresh,
            flat: self.flat,
            show_hidden: self.active().show_hidden,
            show_parent: self.show_parent,
            warn_skipped: self.warn_skipped,
            editor: self.editor.clone(),
            work_dir: self.work_dir.clone(),
            language: self.language.clone(),
            check_updates: self.check_updates,
            last_update_check: self.last_update_check,
        }
        .save();
    }

    /// The Work folder of the Options, as the engine wants it: an empty
    /// setting means "let 7-Zip use the system temporary folder".
    fn work_dir_path(&self) -> Option<PathBuf> {
        let value = self.work_dir.trim();
        if value.is_empty() {
            None
        } else {
            Some(PathBuf::from(value))
        }
    }

    /// Whether the active panel can go to its parent.
    fn can_go_up(&self) -> bool {
        let panel = self.active();
        match &panel.archive {
            Some(_) => true,
            None => panel.folder.parent().is_some(),
        }
    }

    /// Copy To / Move To (F5 / F6).  In a folder the files move or copy
    /// on disk; in an archive the entries are extracted to the target,
    /// and a move removes them afterwards.
    fn copy_or_move(&mut self, target: PathBuf, moving: bool, sender: &ComponentSender<Self>) {
        let panel = self.active();
        let names = panel.selected.clone();
        if names.is_empty() {
            if let Some(name) = panel.focused.clone() {
                self.panel_mut(self.active).selected = vec![name];
            }
        }
        let panel = self.active();
        let names = panel.selected.clone();
        if names.is_empty() {
            self.set_status(t("Select something to copy"));
            return;
        }
        match panel.archive.clone() {
            Some(archive) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let password = panel.password.clone();
                let work_dir = self.work_dir_path();
                let delete_work_dir = work_dir.clone();
                self.cancel = Some(jobs::spawn(notifier(sender), move |_progress, cancel| {
                    let request = zs_engine::ExtractRequest {
                        archive: archive.clone(),
                        items: names.clone(),
                        output_dir: target.clone(),
                        overwrite: zs_engine::OverwriteMode::AutoRenameExtracting,
                        restore_paths: true,
                        password: password.clone(),
                        work_dir: work_dir.clone(),
                        ..Default::default()
                    };
                    if let Err(error) = engine.extract(&request, &mut |_| {}, cancel) {
                        return JobResult::Failed {
                            error,
                            context: t("Copy"),
                            extract: false,
                        };
                    }
                    let mut changed = vec![target.clone()];
                    if moving {
                        changed.extend(crate::jobs::archive_changed(&archive));
                        let request = zs_engine::SimpleRequest {
                            archive,
                            items: names.clone(),
                            password,
                            work_dir: delete_work_dir,
                            ..Default::default()
                        };
                        if let Err(error) = engine.delete(&request) {
                            return JobResult::Failed {
                                error,
                                context: t("Move"),
                                extract: false,
                            };
                        }
                    }
                    JobResult::Done {
                        message: tr_format(
                            "Extracted %1 item(s) to %2",
                            &[&names.len().to_string(), &target.display().to_string()],
                        ),
                        changed,
                    }
                }));
                self.set_status(if moving {
                    t("Moving...")
                } else {
                    t("Copying...")
                });
            }
            None => {
                let folder = panel.folder.clone();
                let paths: Vec<PathBuf> = names.iter().map(|name| folder.join(name)).collect();
                let verb = if moving { t("Move") } else { t("Copy") };
                // A move empties rows of the source folder as well.
                let changed = if moving {
                    vec![target.clone(), folder.clone()]
                } else {
                    vec![target.clone()]
                };
                jobs::local(notifier(sender), &verb, changed, move || {
                    if moving {
                        ops::move_items(&paths, &target)
                    } else {
                        ops::copy_items(&paths, &target)
                    }
                });
                self.set_status(if moving {
                    t("Moving...")
                } else {
                    t("Copying...")
                });
            }
        }
    }

    /// The rows of the Properties dialog for the focused item.
    fn property_rows(&self) -> Vec<crate::dialogs::PropertyRow> {
        use crate::dialogs::PropertyRow;

        let panel = self.active();
        let mut rows: Vec<PropertyRow> = Vec::new();
        let Some(name) = panel.focused.clone() else {
            rows.push((t("Path"), panel.path_text()));
            rows.push((
                t("Size"),
                format_size(panel.rows.iter().map(|row| row.size).sum()),
            ));
            return rows;
        };
        rows.push((t("Name"), name.clone()));
        match panel.archive.clone() {
            Some(archive) => {
                rows.push((t("Path"), format!("{}/{}", archive.display(), name)));
                if let Some(row) = panel.rows.iter().find(|row| row.name == name) {
                    rows.push((t("Type"), row.kind.clone()));
                    rows.push((t("Size"), format_size(row.size)));
                    rows.push((
                        t("Modified"),
                        crate::file_item::format_timestamp(row.modified_raw),
                    ));
                }
            }
            None => {
                let path = panel.folder.join(&name);
                rows.push((t("Path"), path.display().to_string()));
                let meta = std::fs::metadata(&path).ok();
                let is_dir = meta.as_ref().map(|meta| meta.is_dir()).unwrap_or(false);
                rows.push((t("Type"), if is_dir { t("Folder") } else { t("File") }));
                if let Some(meta) = &meta {
                    if !is_dir {
                        rows.push((t("Size"), format_size(meta.len())));
                    }
                    rows.push((
                        t("Modified"),
                        crate::file_item::format_timestamp(jobs::time_nanos(meta.modified().ok())),
                    ));
                    rows.push((
                        t("Created"),
                        crate::file_item::format_timestamp(jobs::time_nanos(meta.created().ok())),
                    ));
                    rows.push((
                        t("Read-only"),
                        if meta.permissions().readonly() {
                            t("Yes")
                        } else {
                            t("No")
                        },
                    ));
                }
            }
        }
        rows
    }

    /// Turns an engine result into state changes.
    fn handle(
        &mut self,
        result: JobResult,
        sender: &ComponentSender<Self>,
        root: &gtk::ApplicationWindow,
    ) {
        let finished = !matches!(result, JobResult::Progress { .. });
        self.handle_inner(result, sender, root);
        // A batch of archives is one operation: while the next archive
        // starts, the bar and the clock stay instead of disappearing
        // and jumping back to 0%.
        if finished && self.extract_batch.is_none() {
            self.progress = None;
            self.started = None;
            self.cancel = None;
        }
    }

    fn handle_inner(
        &mut self,
        result: JobResult,
        sender: &ComponentSender<Self>,
        root: &gtk::ApplicationWindow,
    ) {
        match result {
            JobResult::Folder {
                side,
                path,
                entries,
            } => {
                let stale = {
                    let panel = self.panel_mut(side);
                    panel.listing = None;
                    panel.listing_folder = None;
                    std::mem::take(&mut panel.stale)
                };
                // A listing that arrived after the panel moved on.
                if self.panel(side).archive.is_some() || self.panel(side).folder != path {
                    return;
                }
                let reveal = self.reveal[side_index(side)].take();
                let capped = {
                    let panel = self.panel_mut(side);
                    let same = panel.listed.as_deref() == Some(path.as_path());
                    let capped = entries.len() >= crate::jobs::FLAT_ROW_LIMIT;
                    panel.rows = entries;
                    panel.version += 1;
                    panel.listed = Some(path.clone());
                    select_after_listing(panel, same, reveal);
                    capped
                };
                if capped {
                    self.set_status(tr_format(
                        "The flat view stops at %1 rows",
                        &[&crate::jobs::FLAT_ROW_LIMIT.to_string()],
                    ));
                }
                if stale {
                    sender.input(Msg::Refresh(side));
                }
            }

            JobResult::Archive {
                side,
                path,
                entries,
            } => {
                let show_hidden = self.panel(side).show_hidden;
                let same = self.panel(side).listed.as_deref() == Some(path.as_path());
                let panel = self.panel_mut(side);
                // A listing that arrived after the panel moved on.
                let expected = panel.archive.as_ref() == Some(&path)
                    || (panel.archive.is_none()
                        && panel.folder == path.parent().unwrap_or(Path::new("")));
                if !expected {
                    return;
                }
                panel.archive = Some(path.clone());
                panel.rows = entries
                    .into_iter()
                    .filter(|entry| show_hidden || !jobs::hidden_path(&entry.path))
                    .map(archive_entry_row)
                    .collect();
                panel.version += 1;
                panel.listed = Some(path.clone());
                select_after_listing(panel, same, None);
                self.set_status(tr_format("Opened %1", &[&path.display().to_string()]));
            }

            JobResult::CheckedExtract {
                request,
                target,
                files,
                dirs,
                conflicts,
                strip_root,
            } => {
                let ask = match std::mem::replace(&mut self.pending, Pending::Nothing) {
                    Pending::ExtractCheck { ask, .. } => ask,
                    _ => false,
                };
                if conflicts.is_empty() {
                    // Nothing is in the way: the request's own mode can
                    // run as it is (Skip is harmless with no conflicts).
                    let plan = jobs::ExtractPlan {
                        overwrite: request.overwrite,
                        strip_root,
                        ..jobs::ExtractPlan::default()
                    };
                    if let Some(engine) = self.engine.clone() {
                        self.start_planned_extraction(*request, target, plan, engine, sender);
                    }
                    return;
                }
                if ask {
                    dialogs::show_conflict_dialog(
                        root,
                        *request,
                        target,
                        files,
                        dirs,
                        conflicts,
                        strip_root,
                        sender.clone(),
                    );
                    return;
                }
                // The Extract dialog asked for Skip explicitly; there is
                // nothing to confirm, only the names to report at the end.
                let plan = jobs::ExtractPlan {
                    overwrite: OverwriteMode::Skip,
                    skipped: conflicts,
                    strip_root,
                    ..jobs::ExtractPlan::default()
                };
                if let Some(engine) = self.engine.clone() {
                    self.start_planned_extraction(*request, target, plan, engine, sender);
                }
            }

            JobResult::Extracted {
                target,
                count,
                skipped,
            } => {
                let mut changed = vec![target.clone()];
                // The folder above may have gained the target.  When an
                // archive needs a password, the attempt that stopped for
                // it has already created the output folder, so the retry
                // cannot tell that the folder is new; refreshing the
                // parent keeps it visible either way.
                if let Some(parent) = target.parent() {
                    changed.push(parent.to_path_buf());
                }
                // More archives waiting in a batch?  Show what this one
                // wrote, then run the next one.  The last one falls
                // through to the final listing and message.
                if let Pending::ExtractBatch { remaining, .. } =
                    std::mem::replace(&mut self.pending, Pending::Nothing)
                {
                    if !remaining.is_empty() {
                        self.refresh_changed(&changed, Some(Reveal::Added), sender);
                        if let Some(engine) = self.engine.clone() {
                            self.extract_next_in_batch(remaining, engine, sender);
                            return;
                        }
                    }
                }
                // The last archive of a batch is done: a failure seen
                // along the way is reported now that no work is left.
                self.skipped_files.extend(skipped);
                let failed = !self.extract_failures.is_empty();
                self.report_extraction_errors();
                self.set_status(tr_format(
                    "Extracted %1 item(s) to %2",
                    &[
                        &if count == 0 {
                            t("all")
                        } else {
                            count.to_string()
                        },
                        &target.display().to_string(),
                    ],
                ));
                self.refresh_changed(&changed, Some(Reveal::Added), sender);
                self.extract_baseline = None;
                self.extract_batch = None;
                // A successful run lists the files the answer left
                // behind; failures already have their own dialog, so the
                // list joins that report instead of a second window.
                if self.warn_skipped && !self.skipped_files.is_empty() {
                    let list = self
                        .skipped_files
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if failed {
                        let mut report = self.error_dialog.borrow_mut().take().unwrap_or_default();
                        report.push_str("\n\n");
                        report.push_str(&t(
                            "These files were not extracted because they already exist in the target folder:",
                        ));
                        report.push('\n');
                        report.push_str(&list);
                        *self.error_dialog.borrow_mut() = Some(report);
                    } else {
                        dialogs::show_skipped_files_dialog(root, &self.skipped_files);
                    }
                }
                self.skipped_files.clear();
            }

            JobResult::Compressed { archive } => {
                self.pending = Pending::Nothing;
                self.set_status(tr_format("Wrote %1", &[&archive.display().to_string()]));
                self.refresh_changed(
                    &crate::jobs::archive_changed(&archive),
                    Some(Reveal::Names(vec![archive.clone()])),
                    sender,
                );
            }

            JobResult::Done { message, changed } => {
                if let Pending::TestBatch { remaining, .. } =
                    std::mem::replace(&mut self.pending, Pending::Nothing)
                {
                    if !remaining.is_empty() {
                        if let Some(engine) = self.engine.clone() {
                            self.test_next(remaining, engine, sender);
                            return;
                        }
                    }
                    self.set_status(t("The archive was tested"));
                    return;
                }
                self.set_status(message);
                self.refresh_changed(&changed, None, sender);
            }

            JobResult::Viewed { title, content } => {
                self.set_status(t("Ready"));
                sender.input(Msg::Viewed { title, content });
            }

            JobResult::BenchmarkDone { cancelled } => {
                if let Some(view) = &self.benchmark {
                    view.finish(cancelled);
                }
                self.set_status(t("Ready"));
            }

            JobResult::Progress { percent, file } => {
                // One archive of a batch reports its own 0..100; the bar
                // shows where the whole batch stands.
                let percent = match &self.extract_batch {
                    Some(batch) => batch.overall(percent),
                    None => percent,
                };
                self.set_status(format!("{percent}%  {file}"));
                if self.started.is_none() {
                    self.started = Some(std::time::Instant::now());
                }
                self.progress = Some((percent, file));
            }

            JobResult::Failed {
                error,
                context,
                extract,
            } => {
                // Whether this failure belongs to an extraction: those
                // are reported in a modal dialog once the work stops, a
                // status bar line is too easy to miss.
                let extraction = extract;
                if matches!(error, zs_engine::EngineError::Cancelled) {
                    // A walk that a newer listing replaced, or work the
                    // user stopped: nothing to report - unless it was an
                    // extraction ended by its Cancel button and earlier
                    // archives had failed.
                    if extraction {
                        self.pending = Pending::Nothing;
                        self.extract_baseline = None;
                        self.extract_batch = None;
                        self.report_extraction_errors();
                    }
                    return;
                }
                // A listing that failed is over as well.
                for side in [Side::Left, Side::Right] {
                    let panel = self.panel_mut(side);
                    if panel.listing.is_some() {
                        panel.listing = None;
                        panel.listing_folder = None;
                        if std::mem::take(&mut panel.stale) {
                            sender.input(Msg::Refresh(side));
                        }
                    }
                }
                if error.is_password_related() {
                    self.set_status(t("Password required"));
                    // The password that was just tried did not open this
                    // archive.  Keeping it for the session would retry it
                    // silently on every attempt: the prompt would never
                    // come back.
                    self.remembered_password = None;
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
                        Pending::Extract {
                            request,
                            target,
                            plan,
                        } => {
                            self.pending = Pending::Extract {
                                request: request.clone(),
                                target: target.clone(),
                                plan,
                            };
                            PasswordRequest::Extract { request, target }
                        }
                        Pending::ExtractCheck {
                            request,
                            target,
                            ask,
                        } => {
                            self.pending = Pending::ExtractCheck {
                                request: request.clone(),
                                target: target.clone(),
                                ask,
                            };
                            PasswordRequest::Extract { request, target }
                        }
                        Pending::Compress(request) => PasswordRequest::Compress { request },
                        Pending::ExtractBatch { current, remaining } => {
                            // The archive that stopped is the one to try
                            // again, and it stays at the front; once the
                            // password is known it is reused for every
                            // archive that follows.
                            let (request, target) = current;
                            self.pending = Pending::ExtractBatch {
                                current: (request.clone(), target.clone()),
                                remaining,
                            };
                            PasswordRequest::Extract { request, target }
                        }
                        Pending::TestBatch {
                            current, remaining, ..
                        } => {
                            // Test the archive again once the password is
                            // known; the rest of the queue waits.
                            self.pending = Pending::TestBatch {
                                current: current.clone(),
                                remaining,
                            };
                            PasswordRequest::Test { path: current }
                        }
                        Pending::Nothing => return,
                    };
                    // The engine has stopped and the answer is the
                    // user's: the progress window (and its Cancel) must
                    // not stay behind the prompt.
                    self.progress = None;
                    self.started = None;
                    self.cancel = None;
                    sender.input(Msg::AskPassword(Box::new(request)));
                } else {
                    let message = tr_format("%1: %2", &[&context, &error.summary()]);
                    self.set_status(&message);
                    if extraction {
                        self.extract_failures.push(message);
                        // Take the failed extraction off the slot: what
                        // is left to do is the rest of the batch, and
                        // the report comes when the queue is empty.
                        let (remaining, target) =
                            match std::mem::replace(&mut self.pending, Pending::Nothing) {
                                Pending::Extract { target, .. } => (Vec::new(), Some(target)),
                                Pending::ExtractBatch { remaining, .. } => (remaining, None),
                                _ => (Vec::new(), None),
                            };
                        if !remaining.is_empty() {
                            if let Some(engine) = self.engine.clone() {
                                self.extract_next_in_batch(remaining, engine, sender);
                                return;
                            }
                        }
                        if let Some(target) = target {
                            // Files written before the error are on
                            // disk: let the panel that shows the target
                            // list them and select what was written.
                            let mut changed = vec![target.clone()];
                            if let Some(parent) = target.parent() {
                                changed.push(parent.to_path_buf());
                            }
                            self.refresh_changed(&changed, Some(Reveal::Added), sender);
                        }
                        self.extract_baseline = None;
                        self.extract_batch = None;
                        self.report_extraction_errors();
                    }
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
        // A drag of archive entries unpacks them for the drop target;
        // what a run which ended abruptly left behind is removed here.
        clean_stale_drags();
        let engine = Engine::detect().ok();
        let mut model = AppModel {
            left: Panel::default(),
            right: Panel::default(),
            active: Side::Left,
            pending: Pending::Nothing,
            engine: engine.clone(),
            dark: false,
            status: t("Ready"),
            progress: None,
            remembered_password: None,
            two_panels: true,
            show_archive_toolbar: true,
            show_standard_toolbar: true,
            large_buttons: false,
            show_button_text: false,
            show_path_bar: true,
            flat: false,
            auto_refresh: false,
            pending_select: std::cell::RefCell::new(None),
            cancel: None,
            benchmark: None,
            started: None,
            editor: String::new(),
            work_dir: String::new(),
            language: String::new(),
            check_updates: true,
            last_update_check: 0,
            show_parent: true,
            warn_skipped: true,
            skipped_files: Vec::new(),
            history: Vec::new(),
            bookmarks: load_bookmarks(),
            focus_request: std::cell::RefCell::new(None),
            extract_failures: Vec::new(),
            error_dialog: std::cell::RefCell::new(None),
            reveal: [None, None],
            extract_baseline: None,
            extract_batch: None,
        };
        // The settings win over the environment and the built-in
        // defaults; the panels start where they were left.
        let config = crate::config::Config::load();
        if !config.language.is_empty() {
            crate::i18n::set_language(&config.language);
        }
        model.left.folder = if config.left_folder.is_empty() {
            jobs::home()
        } else {
            PathBuf::from(&config.left_folder)
        };
        model.right.folder = if config.right_folder.is_empty() {
            jobs::home()
        } else {
            PathBuf::from(&config.right_folder)
        };
        model.active = if config.active == 1 {
            Side::Right
        } else {
            Side::Left
        };
        model.two_panels = config.two_panels;
        model.show_archive_toolbar = config.toolbar_archive;
        model.show_standard_toolbar = config.toolbar_standard;
        model.large_buttons = config.toolbar_large;
        model.show_button_text = config.toolbar_text;
        model.show_path_bar = config.show_path_bar;
        model.flat = config.flat;
        model.left.show_hidden = config.show_hidden;
        model.right.show_hidden = config.show_hidden;
        model.auto_refresh = config.auto_refresh;
        model.editor = config.editor.clone();
        model.work_dir = config.work_dir.clone();
        model.language = config.language.clone();
        model.check_updates = config.check_updates;
        model.last_update_check = config.last_update_check;
        model.show_parent = config.show_parent;
        model.warn_skipped = config.warn_skipped;
        // The default sort is the name, ascending, in the details view
        // (7zFM starts that way).
        model.left.sort_key = config.sort_left;
        model.right.sort_key = config.sort_right;
        model.left.sort_ascending = config.sort_asc_left;
        model.right.sort_ascending = config.sort_asc_right;
        model.left.view_mode = config.view_mode_left;
        model.right.view_mode = config.view_mode_right;
        crate::file_item::set_timestamp_level(config.timestamp_level);
        crate::file_item::set_timestamp_utc(config.timestamp_utc);

        let widgets = build(&root, &sender, engine);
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

        // A start-up check, at most once a day: only a newer release
        // shows a window, so a normal start stays silent.
        if model.check_updates && crate::update::due(model.last_update_check) {
            model.last_update_check = crate::update::now();
            model.save_config();
            let window = root.clone();
            gtk4::glib::timeout_add_seconds_local_once(4, move || {
                crate::update::check_in_background(&window);
            });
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
                panel.folder = path.clone();
                self.remember_folder(&path);
                self.active = side;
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
                self.remember_folder(&path);
                self.active = side;
                let mut request = ListRequest::new(&path);
                request.password = self.panel(side).password.clone();
                request.work_dir = self.work_dir_path();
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

            Msg::SelectionChanged(side, names, focused) => {
                let panel = self.panel_mut(side);
                panel.selected = names;
                panel.focused = focused;
            }

            Msg::SetActive(side) => self.active = side,

            Msg::SetTwoPanels(two_panels) => {
                self.two_panels = two_panels;
                if !two_panels {
                    // The hidden panel keeps its folder, so turning the
                    // second panel back on shows it where it was.
                    self.set_status(t("Single panel"));
                } else {
                    self.set_status(t("Two panels"));
                }
            }

            Msg::SetToolbarArchive(show) => self.show_archive_toolbar = show,
            Msg::SetToolbarStandard(show) => self.show_standard_toolbar = show,
            Msg::SetToolbarLarge(large) => self.large_buttons = large,
            Msg::SetToolbarButtonsText(show) => self.show_button_text = show,
            Msg::SetPathBar(show) => self.show_path_bar = show,

            Msg::SortMenu(key) => {
                let panel = self.panel_mut(self.active);
                panel.sort_key = key;
                panel.sort_ascending = true;
            }

            Msg::SetViewMode(mode) => {
                self.panel_mut(self.active).view_mode = mode;
            }

            Msg::PanelViewMode(side, mode) => {
                // The button belongs to one panel: that panel both
                // switches and becomes the active one, the way a press
                // inside the other panel's list would.  The keyboard
                // follows, so the arrows walk the list right away.
                self.active = side;
                self.panel_mut(side).view_mode = mode;
                *self.focus_request.borrow_mut() = Some(FocusTarget::List(side));
            }

            Msg::ColumnSorted(key, ascending) => {
                let panel = self.panel_mut(self.active);
                panel.sort_key = key;
                panel.sort_ascending = ascending;
            }

            Msg::SelectOp(op) => *self.pending_select.borrow_mut() = Some(op),

            Msg::SetFlat(flat) => {
                // The mode is one for the window: both panels list the
                // same way, so both are listed again.
                self.flat = flat;
                self.reload(Side::Left, &sender);
                self.reload(Side::Right, &sender);
            }

            Msg::SetShowHidden(show) => {
                // The button speaks for the panel in use: the other one
                // keeps what it shows.
                let side = self.active;
                self.panel_mut(side).show_hidden = show;
                self.reload(side, &sender);
            }

            Msg::SetAutoRefresh(auto) => {
                self.auto_refresh = auto;
                self.reload(self.active, &sender);
            }

            Msg::SetTimestampLevel(level) => {
                crate::file_item::set_timestamp_level(level);
                // The rows hold the text; a rebuild reformats them.
                self.left.version += 1;
                self.right.version += 1;
            }

            Msg::SetTimestampUtc(utc) => {
                crate::file_item::set_timestamp_utc(utc);
                self.left.version += 1;
                self.right.version += 1;
            }

            Msg::FocusPath(side) => {
                self.active = side;
                *self.focus_request.borrow_mut() = Some(FocusTarget::Path(side));
            }

            Msg::FocusList(side) => {
                self.active = side;
                *self.focus_request.borrow_mut() = Some(FocusTarget::List(side));
            }

            Msg::Command(command) => match command {
                Command::Open => sender.input(Msg::OpenSelected),
                Command::OpenInside => {
                    let panel = self.active();
                    if panel.is_archive() {
                        self.set_status(t("Already inside an archive"));
                    } else if let Some(name) = panel.focused.clone() {
                        sender.input(Msg::OpenArchive(self.active, panel.folder.join(name)));
                    }
                }
                Command::Up => sender.input(Msg::GoUp(self.active)),
                Command::Refresh => sender.input(Msg::Refresh(self.active)),
                Command::OpenRoot => sender.input(Msg::Navigate(self.active, PathBuf::from("/"))),
                Command::CreateFolder => {
                    show_create_folder_dialog(root, &t("New Folder"), sender.clone());
                }
                Command::CreateFile => {
                    dialogs::show_create_file_dialog(root, sender.clone());
                }
                Command::Rename => {
                    let panel = self.active();
                    if let Some(name) = panel.focused.clone() {
                        dialogs::show_rename_dialog(root, &name, sender.clone());
                    }
                }
                Command::CopyTo => {
                    let target = self.panel(other(self.active)).folder.clone();
                    dialogs::show_copy_dialog(
                        root,
                        false,
                        &target.display().to_string(),
                        sender.clone(),
                    );
                }
                Command::MoveTo => {
                    let target = self.panel(other(self.active)).folder.clone();
                    dialogs::show_copy_dialog(
                        root,
                        true,
                        &target.display().to_string(),
                        sender.clone(),
                    );
                }
                Command::Split => {
                    let panel = self.active();
                    if let Some(name) = panel.focused.clone() {
                        dialogs::show_split_dialog(root, &name, sender.clone());
                    }
                }
                Command::Combine => {
                    let panel = self.active();
                    let default = panel
                        .focused
                        .clone()
                        .map(|name| {
                            panel
                                .folder
                                .join(name)
                                .with_extension("")
                                .display()
                                .to_string()
                        })
                        .unwrap_or_default();
                    dialogs::show_combine_dialog(root, &default, sender.clone());
                }
                Command::Link => {
                    let panel = self.active();
                    let default = panel.focused.clone().unwrap_or_default();
                    dialogs::show_link_dialog(root, &default, sender.clone());
                }
                Command::Properties => sender.input(Msg::ShowProperties),
                Command::View => sender.input(Msg::ViewItem),
                Command::Edit => sender.input(Msg::EditItem),
                Command::Options => {
                    let (engine_path, engine_version) = match &self.engine {
                        Some(engine) => (
                            engine.path().display().to_string(),
                            engine.version().unwrap_or_else(|_| t("unknown")),
                        ),
                        None => (String::new(), String::new()),
                    };
                    let state = dialogs::OptionsState {
                        editor: self.editor.clone(),
                        work_dir: self.work_dir.clone(),
                        language: self.language.clone(),
                        show_parent: self.show_parent,
                        auto_refresh: self.auto_refresh,
                        check_updates: self.check_updates,
                        warn_skipped: self.warn_skipped,
                        engine_path,
                        engine_version,
                    };
                    dialogs::show_options(root, state, sender.clone());
                }
                // Reached only when a command carries no modifier of its
                // own; the action activation takes Shift into account
                // before it sends the message.
                Command::Delete => sender.input(Msg::DeleteSelected(false)),
                Command::Add => sender.input(Msg::CompressSelected),
                Command::Extract => sender.input(Msg::ExtractSelected),
                Command::Test => sender.input(Msg::TestArchive),
                Command::AddSevenZip => sender.input(Msg::AddQuick { zip: false }),
                Command::AddZip => sender.input(Msg::AddQuick { zip: true }),
                Command::ExtractHere => sender.input(Msg::ExtractQuick {
                    into_own_folder: false,
                }),
                Command::ExtractToName => sender.input(Msg::ExtractQuick {
                    into_own_folder: true,
                }),
                Command::Quit => root.close(),
                Command::Theme => sender.input(Msg::ToggleTheme),
                Command::Help => crate::help::show_help(root),
                Command::CheckUpdates => crate::update::check(root),
                Command::About => crate::help::show_about(root),
                Command::History => {
                    let entries = self.history.clone();
                    dialogs::show_history_dialog(root, self.active, &entries, sender.clone());
                }
                Command::Benchmark => {
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    if self.cancel.is_some()
                        || self
                            .benchmark
                            .as_ref()
                            .is_some_and(|view| view.running.get())
                    {
                        self.set_status(t("Wait for the current operation to finish"));
                        return;
                    }
                    // The window is on screen before the first measurement
                    // starts.  The report is fed to it line by line; the
                    // four dict rows move the bar in quarters.
                    match &self.benchmark {
                        Some(view) => view.reset(),
                        None => {
                            self.benchmark = Some(dialogs::show_benchmark(root, sender.clone()))
                        }
                    }
                    let ui = sender.clone();
                    self.set_status(t("Running benchmark..."));
                    self.cancel = Some(jobs::spawn(notifier(&sender), move |_progress, cancel| {
                        let mut pending = String::new();
                        let mut seen = [false; 4];
                        let mut percent = 0;
                        let mut on_output = |chunk: &[u8]| {
                            let piece = String::from_utf8_lossy(chunk).into_owned();
                            pending.push_str(&piece);
                            while let Some(end) = pending.find('\n') {
                                let line: String = pending[..end].to_string();
                                pending.drain(..=end);
                                for (index, prefix) in
                                    ["22:", "23:", "24:", "25:"].iter().enumerate()
                                {
                                    if line.trim_start().starts_with(prefix) {
                                        seen[index] = true;
                                    }
                                }
                            }
                            let done = seen.iter().filter(|seen| **seen).count() as i32;
                            percent = done * 100 / 4;
                            ui.input(Msg::BenchmarkChunk {
                                text: piece,
                                percent,
                            });
                        };
                        match engine.benchmark(cancel, &mut on_output) {
                            Ok(_) => JobResult::BenchmarkDone { cancelled: false },
                            Err(zs_engine::EngineError::Cancelled) => {
                                JobResult::BenchmarkDone { cancelled: true }
                            }
                            Err(error) => {
                                ui.input(Msg::BenchmarkChunk {
                                    text: format!("\n{error}\n"),
                                    percent,
                                });
                                JobResult::BenchmarkDone { cancelled: false }
                            }
                        }
                    }));
                }
                Command::TempDir => {
                    if self.cancel.is_some() {
                        self.set_status(t("Wait for the current operation to finish"));
                        return;
                    }
                    let sender = sender.clone();
                    dialogs::show_confirm_dialog(
                        root,
                        &t("Delete Temporary Files..."),
                        &t("Delete the temporary files left by zipbox?"),
                        &t("Delete"),
                        move || sender.input(Msg::DeleteTemporaryFiles),
                    );
                }
                Command::TwoPanels => sender.input(Msg::SetTwoPanels(!self.two_panels)),
                Command::Sort(key) => sender.input(Msg::SortMenu(key)),
                Command::ViewMode(mode) => sender.input(Msg::SetViewMode(mode)),
                Command::Flat => sender.input(Msg::SetFlat(!self.flat)),
                Command::ShowHidden => sender.input(Msg::SetShowHidden(!self.active().show_hidden)),
                Command::AutoRefresh => sender.input(Msg::SetAutoRefresh(!self.auto_refresh)),
                Command::Timestamp(level) => sender.input(Msg::SetTimestampLevel(level)),
                Command::TimestampUtc => {
                    sender.input(Msg::SetTimestampUtc(!crate::file_item::timestamp_utc()))
                }
                Command::SelectAll => sender.input(Msg::SelectOp(SelectOp::All)),
                Command::SelectNone => sender.input(Msg::SelectOp(SelectOp::None)),
                Command::Invert => sender.input(Msg::SelectOp(SelectOp::Invert)),
                Command::SelectByType => sender.input(Msg::SelectOp(SelectOp::ByType(true))),
                Command::DeselectByType => sender.input(Msg::SelectOp(SelectOp::ByType(false))),
                Command::SelectMask => dialogs::show_mask_dialog(root, true, sender.clone()),
                Command::DeselectMask => dialogs::show_mask_dialog(root, false, sender.clone()),
                Command::ToolbarArchive => {
                    sender.input(Msg::SetToolbarArchive(!self.show_archive_toolbar))
                }
                Command::ToolbarStandard => {
                    sender.input(Msg::SetToolbarStandard(!self.show_standard_toolbar))
                }
                Command::ToolbarLarge => sender.input(Msg::SetToolbarLarge(!self.large_buttons)),
                Command::ToolbarButtonsText => {
                    sender.input(Msg::SetToolbarButtonsText(!self.show_button_text))
                }
                Command::PathBar => sender.input(Msg::SetPathBar(!self.show_path_bar)),
                Command::FocusPath(left) => {
                    sender.input(Msg::FocusPath(if left { Side::Left } else { Side::Right }))
                }
                // Ctrl+L: the bar the directory is typed into.
                Command::FocusActivePath => sender.input(Msg::FocusPath(self.active)),
                Command::FocusList(left) => {
                    sender.input(Msg::FocusList(if left { Side::Left } else { Side::Right }))
                }
                // Alt+Up: the other panel shows this panel's folder.
                Command::SyncSameFolder => {
                    let panel = self.active();
                    let target = panel
                        .archive
                        .clone()
                        .unwrap_or_else(|| panel.folder.clone());
                    let side = other(self.active);
                    if target.is_dir() {
                        sender.input(Msg::Navigate(side, target));
                    } else {
                        sender.input(Msg::OpenArchive(side, target));
                    }
                }
                // Alt+Left / Alt+Right: the other panel enters the focused
                // item, folder or archive alike.
                Command::SyncSubFolder => {
                    let (folder, focused, in_archive) = {
                        let panel = self.active();
                        (
                            panel.folder.clone(),
                            panel.focused.clone(),
                            panel.is_archive(),
                        )
                    };
                    if in_archive {
                        self.set_status(t("Already inside an archive"));
                        return;
                    }
                    let side = other(self.active);
                    match focused.map(|name| folder.join(name)) {
                        Some(path) if path.is_dir() => sender.input(Msg::Navigate(side, path)),
                        Some(path) if path.is_file() => sender.input(Msg::OpenArchive(side, path)),
                        _ => {}
                    }
                }
                Command::Bookmark(slot) => {
                    let slot = slot as usize;
                    match self.bookmarks.get(slot).cloned().flatten() {
                        Some(path) => {
                            let path = PathBuf::from(path);
                            if path.is_dir() {
                                sender.input(Msg::Navigate(self.active, path));
                            } else if path.is_file() {
                                sender.input(Msg::OpenArchive(self.active, path));
                            } else {
                                self.set_status(t("No such folder"));
                            }
                        }
                        None => {
                            self.set_status(tr_format("Bookmark %1 is empty", &[&slot.to_string()]))
                        }
                    }
                }
                Command::SetBookmark(slot) => {
                    let panel = self.active();
                    if panel.is_archive() {
                        self.set_status(t("Close the archive first"));
                        return;
                    }
                    let slot = slot as usize;
                    let path = panel.path_text();
                    if slot < self.bookmarks.len() {
                        self.bookmarks[slot] = Some(path.clone());
                        save_bookmarks(&self.bookmarks);
                        self.set_status(tr_format("Bookmark %1: %2", &[&slot.to_string(), &path]));
                    }
                }
                other => self.set_status(tr_format("%1 is not implemented yet", &[other.name()])),
            },

            Msg::ExtractSelected => {
                let Some(_engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                // In a folder, with archive files selected: the dialog
                // opens for one archive; a batch of them extracts into a
                // folder of its own each, sharing one password.
                if panel.archive.is_none() {
                    let archives: Vec<PathBuf> = panel
                        .selected
                        .iter()
                        .filter(|name| is_archive_name(name))
                        .map(|name| panel.folder.join(name))
                        .filter(|path| path.is_file())
                        .collect();
                    match archives.len() {
                        0 => {
                            self.set_status(t("Select something to extract"));
                            return;
                        }
                        1 => {
                            let archive = archives[0].clone();
                            let target = archive
                                .file_stem()
                                .map(|s| panel.folder.join(s.to_string_lossy().to_string()))
                                .unwrap_or_else(|| panel.folder.join("extracted"));
                            let mut request = ExtractRequest::new(&archive, &target);
                            request.password = panel.password.clone();
                            request.work_dir = self.work_dir_path();
                            crate::extract_dialog::show_extract_dialog(
                                root,
                                request,
                                sender.clone(),
                            );
                            return;
                        }
                        _ => {
                            sender.input(Msg::ExtractArchives(archives));
                            return;
                        }
                    }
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
                request.work_dir = self.work_dir_path();

                crate::extract_dialog::show_extract_dialog(root, request, sender.clone());
            }

            Msg::ExtractQuick { into_own_folder } => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                // Inside an open archive the selection says which entries
                // to unpack; in a folder the selection names the archives.
                let (archives, items) = match &panel.archive {
                    Some(archive) => (vec![archive.clone()], panel.selected.clone()),
                    None => (
                        panel
                            .selected
                            .iter()
                            .filter(|name| is_archive_name(name))
                            .map(|name| panel.folder.join(name))
                            .filter(|path| path.is_file())
                            .collect::<Vec<_>>(),
                        Vec::new(),
                    ),
                };
                if archives.is_empty() {
                    self.set_status(t("Select something to extract"));
                    return;
                }
                if !panel.password.is_empty() {
                    self.remembered_password = Some(panel.password.clone());
                }
                let work_dir = self.work_dir_path();
                let queue: Vec<(ExtractRequest, PathBuf)> = archives
                    .iter()
                    .map(|archive| {
                        let parent = archive
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| PathBuf::from("."));
                        let target = if into_own_folder {
                            archive
                                .file_stem()
                                .map(|stem| parent.join(stem.to_string_lossy().to_string()))
                                .unwrap_or_else(|| parent.clone())
                        } else {
                            parent
                        };
                        let mut request = ExtractRequest::new(archive, &target);
                        request.items = items.clone();
                        request.restore_paths = true;
                        request.overwrite = OverwriteMode::Overwrite;
                        request.work_dir = work_dir.clone();
                        (request, target)
                    })
                    .collect();
                if queue.len() == 1 {
                    // One archive: the folder may already hold some of
                    // its files, so ask before overwriting them.
                    let (mut request, target) = queue.into_iter().next().unwrap();
                    request.overwrite = OverwriteMode::Overwrite;
                    self.pending = Pending::ExtractCheck {
                        request: request.clone(),
                        target: target.clone(),
                        ask: true,
                    };
                    self.cancel = Some(jobs::check_extract(
                        notifier(&sender),
                        engine,
                        request,
                        target,
                    ));
                    self.set_status(t("Checking the target folder..."));
                    return;
                }
                self.extract_next_in_batch(queue, engine, &sender);
            }

            Msg::AddQuick { zip } => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                if panel.is_archive() {
                    self.set_status(t("Close the archive first"));
                    return;
                }
                if panel.selected.is_empty() {
                    self.set_status(t("Select something to compress"));
                    return;
                }
                let files: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .map(|name| panel.folder.join(name))
                    .collect();
                // The name of the archive comes from the first item
                // without its extension, like the shell extension names it.
                let base = Path::new(panel.selected[0].trim_end_matches('/'))
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| panel.selected[0].clone());
                let extension = if zip { "zip" } else { "7z" };
                let archive = panel.folder.join(format!("{base}.{extension}"));
                let folder = files
                    .first()
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                    .unwrap_or_else(jobs::home);

                let mut request = CompressRequest::new(&archive);
                request.format = extension.to_string();
                request.items = files
                    .iter()
                    .filter_map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                request.working_dir = Some(folder);
                request.work_dir = self.work_dir_path();
                request.password = self.remembered_password.clone().unwrap_or_default();

                self.pending = Pending::Compress(request.clone());
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Compressing..."));
            }

            Msg::ExtractArchives(archives) => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                // Build the whole queue first, then run it one archive at
                // a time.  Running them all at once would ask for the
                // password once per archive: the first request is still
                // waiting for one when the rest go out.
                let work_dir = self.work_dir_path();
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
                    // Keep what a previous extraction left in the folder
                    // and rename the incoming file.
                    request.overwrite = OverwriteMode::AutoRenameExtracting;
                    request.password = self.remembered_password.clone().unwrap_or_default();
                    request.work_dir = work_dir.clone();
                    queue.push((request, target));
                }
                self.extract_next_in_batch(queue, engine, &sender);
            }

            Msg::ExtractChosen(choice) => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let mut request = choice.request.clone();
                let target = request.output_dir.clone();
                // "Ask before overwrite" and the explicit Skip mode both
                // need the list of entries: the first to ask per file,
                // the second to name what it leaves behind.
                if choice.ask || request.overwrite == OverwriteMode::Skip {
                    if choice.ask {
                        // The dialog has already offered the overwrite
                        // modes; "ask" is the friendly default.
                        request.overwrite = OverwriteMode::Overwrite;
                    }
                    self.pending = Pending::ExtractCheck {
                        request: request.clone(),
                        target: target.clone(),
                        ask: choice.ask,
                    };
                    self.cancel = Some(jobs::check_extract(
                        notifier(&sender),
                        engine,
                        request,
                        target,
                    ));
                    self.set_status(t("Checking the target folder..."));
                    return;
                }
                let plan = jobs::ExtractPlan {
                    overwrite: request.overwrite,
                    ..jobs::ExtractPlan::default()
                };
                self.start_planned_extraction(request, target, plan, engine, &sender);
            }

            Msg::ExtractPlan {
                request,
                target,
                files,
                dirs,
                actions,
                strip_root,
            } => {
                let plan = jobs::plan_extraction(&files, &dirs, &actions, strip_root);
                if let Some(engine) = self.engine.clone() {
                    self.start_planned_extraction(request, target, plan, engine, &sender);
                }
            }

            Msg::ExtractCancelled => {
                self.pending = Pending::Nothing;
                self.extract_baseline = None;
                self.extract_batch = None;
                self.progress = None;
                self.started = None;
                self.cancel = None;
                self.skipped_files.clear();
                self.set_status(t("Cancelled"));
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
                // The name the Windows shell menu picks: the stem of
                // the first selected row, without its extension.
                let base = std::path::Path::new(&panel.selected[0])
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| panel.selected[0].trim_end_matches('/').to_string());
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
                request.work_dir = self.work_dir_path();

                let sender = sender.clone();
                crate::compress_dialog::show_compress_dialog(
                    Some(root.upcast_ref()),
                    request,
                    std::rc::Rc::new(move |request| {
                        sender.input(Msg::CompressChosen(Box::new(
                            crate::compress_dialog::CompressChoice { request },
                        )));
                    }),
                );
            }

            Msg::CompressChosen(choice) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let request = choice.request.clone();
                self.pending = Pending::Compress(request.clone());
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Compressing..."));
            }

            Msg::DeleteSelected(permanent) => {
                let panel = self.active();
                if panel.archive.is_some() {
                    // Removing an entry rewrites the archive; it is gone
                    // for good, so ask before the engine touches it.
                    if panel.selected.is_empty() {
                        self.set_status(t("Select something to delete"));
                        return;
                    }
                    let archive = panel.archive.clone();
                    let items = panel.selected.clone();
                    let folder = panel.folder.clone();
                    let password = panel.password.clone();
                    let count = items.len().to_string();
                    let sender = sender.clone();
                    dialogs::show_confirm_dialog(
                        root,
                        &t("Delete"),
                        &tr_format("Delete %1 item(s) from the archive?", &[&count]),
                        &t("Delete"),
                        move || {
                            sender.input(Msg::DeleteConfirmed {
                                archive: archive.clone(),
                                items: items.clone(),
                                folder: folder.clone(),
                                password: password.clone(),
                            })
                        },
                    );
                    return;
                }
                let folder = panel.folder.clone();
                let items = panel.selected.clone();
                if items.is_empty() {
                    self.set_status(t("Select something to delete"));
                    return;
                }
                if !permanent {
                    // To the trash can: recoverable, so no question.
                    let paths: Vec<PathBuf> = items.iter().map(|name| folder.join(name)).collect();
                    let verb = t("Delete");
                    jobs::local(notifier(&sender), &verb, vec![folder], move || {
                        ops::remove_items(&paths, false)
                    });
                    self.set_status(t("Deleting..."));
                    return;
                }
                // Shift+Delete removes the files from the disk itself.
                let count = items.len().to_string();
                let sender = sender.clone();
                dialogs::show_confirm_dialog(
                    root,
                    &t("Delete"),
                    &tr_format("Permanently delete %1 item(s)?", &[&count]),
                    &t("Delete"),
                    move || {
                        sender.input(Msg::DeleteConfirmed {
                            archive: None,
                            items: items.clone(),
                            folder: folder.clone(),
                            password: String::new(),
                        })
                    },
                );
            }

            Msg::DeleteConfirmed {
                archive,
                items,
                folder,
                password,
            } => {
                match archive {
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let request = zs_engine::SimpleRequest {
                            archive,
                            items,
                            password,
                            work_dir: self.work_dir_path(),
                            ..Default::default()
                        };
                        jobs::simple(notifier(&sender), engine, request, "delete");
                    }
                    None => {
                        let paths: Vec<PathBuf> =
                            items.iter().map(|name| folder.join(name)).collect();
                        let verb = t("Delete");
                        jobs::local(notifier(&sender), &verb, vec![folder], move || {
                            ops::remove_items(&paths, true)
                        });
                    }
                }
                self.set_status(t("Deleting..."));
            }

            Msg::RenameTo(new_name) => {
                let panel = self.active();
                let Some(old) = panel.focused.clone() else {
                    return;
                };
                match panel.archive.clone() {
                    // Inside an archive the engine renames the entry.
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        // The rows are full paths inside the archive; the
                        // new name replaces the last component.
                        let new_item = match old.rfind('/') {
                            Some(index) => {
                                format!(
                                    "{}/{}",
                                    &old[..index],
                                    new_name.trim().trim_start_matches('/')
                                )
                            }
                            None => new_name.trim().to_string(),
                        };
                        let request = zs_engine::SimpleRequest {
                            archive,
                            items: vec![old],
                            renames: vec![new_item],
                            password: panel.password.clone(),
                            work_dir: self.work_dir_path(),
                            ..Default::default()
                        };
                        jobs::simple(notifier(&sender), engine, request, "rename");
                    }
                    None => {
                        let folder = panel.folder.clone();
                        let verb = t("Rename");
                        jobs::local(notifier(&sender), &verb, vec![folder.clone()], move || {
                            ops::rename(&folder, &old, &new_name)
                        });
                    }
                }
                self.set_status(t("Renaming..."));
            }

            Msg::CopyTo(target) => self.copy_or_move(target, false, &sender),
            Msg::MoveTo(target) => self.copy_or_move(target, true, &sender),

            Msg::CreateFile(name) => {
                let panel = self.active();
                let folder = panel.folder.clone();
                let verb = t("Create File");
                jobs::local(notifier(&sender), &verb, vec![folder.clone()], move || {
                    ops::create_file(&folder, &name)
                });
                self.set_status(t("Creating a file..."));
            }

            Msg::MakeLink { name, target, hard } => {
                let panel = self.active();
                let folder = panel.folder.clone();
                let link = folder.join(name.trim());
                let verb = t("Link...");
                jobs::local(notifier(&sender), &verb, vec![folder], move || {
                    ops::create_link(&link, &target, hard)
                });
                self.set_status(t("Creating a link..."));
            }

            Msg::SplitFile(volume_size) => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                let folder = panel.folder.clone();
                let path = folder.join(name);
                let verb = t("Split file...");
                jobs::local(notifier(&sender), &verb, vec![folder], move || {
                    ops::split_file(&path, volume_size)
                });
                self.set_status(t("Splitting..."));
            }

            Msg::CombineTo(output) => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                let folder = panel.folder.clone();
                let first = folder.join(name);
                let verb = t("Combine files...");
                // The joined file may be written to another folder.
                let mut changed = vec![folder];
                if let Some(parent) = output.parent() {
                    changed.push(parent.to_path_buf());
                }
                jobs::local(notifier(&sender), &verb, changed, move || {
                    ops::combine(&first, &output)
                });
                self.set_status(t("Combining..."));
            }

            Msg::ShowProperties => {
                dialogs::show_properties(root, &self.property_rows());
            }

            Msg::ViewItem => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                match panel.archive.clone() {
                    // A file inside an archive is unpacked to a temporary
                    // folder first, then shown from there.
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let password = panel.password.clone();
                        let work_dir = self.work_dir_path();
                        self.cancel =
                            Some(jobs::spawn(notifier(&sender), move |_progress, cancel| {
                                let temp = match std::env::temp_dir()
                                    .join(format!("zipbox-view-{}", std::process::id()))
                                {
                                    path if std::fs::create_dir_all(&path).is_ok() => path,
                                    _ => {
                                        return JobResult::Failed {
                                            error: zs_engine::EngineError::Other(t(
                                                "Cannot create a temporary folder",
                                            )),
                                            context: t("View"),
                                            extract: false,
                                        }
                                    }
                                };
                                let request = zs_engine::ExtractRequest {
                                    archive,
                                    items: vec![name.clone()],
                                    output_dir: temp.clone(),
                                    overwrite: zs_engine::OverwriteMode::AutoRenameExtracting,
                                    restore_paths: true,
                                    password,
                                    work_dir,
                                    ..Default::default()
                                };
                                if let Err(error) = engine.extract(&request, &mut |_| {}, cancel) {
                                    return JobResult::Failed {
                                        error,
                                        context: t("View"),
                                        extract: false,
                                    };
                                }
                                let path = temp.join(&name);
                                match std::fs::read(&path) {
                                    Ok(bytes) => JobResult::Viewed {
                                        title: name,
                                        content: preview_text(&bytes),
                                    },
                                    Err(error) => JobResult::Failed {
                                        error: zs_engine::EngineError::Other(error.to_string()),
                                        context: t("View"),
                                        extract: false,
                                    },
                                }
                            }));
                        self.set_status(t("Opening..."));
                    }
                    None => {
                        let path = panel.folder.join(name.clone());
                        jobs::spawn(
                            notifier(&sender),
                            move |_progress, _cancel| match std::fs::read(&path) {
                                Ok(bytes) => JobResult::Viewed {
                                    title: name,
                                    content: preview_text(&bytes),
                                },
                                Err(error) => JobResult::Failed {
                                    error: zs_engine::EngineError::Other(error.to_string()),
                                    context: t("View"),
                                    extract: false,
                                },
                            },
                        );
                        self.set_status(t("Opening..."));
                    }
                }
            }

            Msg::EditItem => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                if panel.is_archive() {
                    self.set_status(t(
                        "Editing files inside an archive is not supported yet.\nExtract the file first.",
                    ));
                    return;
                }
                let path = panel.folder.join(name);
                // The editor of the settings wins; without one the file
                // goes to the default application.
                if !self.editor.trim().is_empty() && std::env::var_os("SNAP").is_none() {
                    match std::process::Command::new(self.editor.trim())
                        .arg(&path)
                        .spawn()
                    {
                        Ok(_) => self.set_status(t("Opened in the editor")),
                        Err(error) => self.set_status(error.to_string()),
                    }
                    return;
                }
                if !self.editor.trim().is_empty() {
                    // A snap can only run programs of its own package, so
                    // an editor of the machine cannot be started; the
                    // default application still can, through the portal.
                    self.set_status(t(
                        "A snap cannot start other programs; opened in the default application instead.",
                    ));
                }
                let uri = gtk4::gio::File::for_path(path).uri();
                match gtk4::gio::AppInfo::launch_default_for_uri(
                    &uri,
                    None::<&gtk4::gio::AppLaunchContext>,
                ) {
                    Ok(()) => self.set_status(t("Opened in the default application")),
                    Err(error) => self.set_status(error.to_string()),
                }
            }

            Msg::Viewed { title, content } => {
                dialogs::show_viewer(root, &title, &content);
            }

            Msg::OptionsApplied(state) => {
                let state = *state;
                let auto_changed = self.auto_refresh != state.auto_refresh;
                let language_changed =
                    !crate::i18n::same_language(&state.language, crate::i18n::language());
                self.editor = state.editor;
                self.work_dir = state.work_dir;
                self.language = state.language;
                if self.show_parent != state.show_parent {
                    self.show_parent = state.show_parent;
                    self.left.version += 1;
                    self.right.version += 1;
                }
                self.auto_refresh = state.auto_refresh;
                self.check_updates = state.check_updates;
                self.warn_skipped = state.warn_skipped;
                // Down on disk at once: Apply must survive even if the
                // program never reaches its quit handler.
                self.save_config();
                if auto_changed {
                    // Reloading is also what attaches or drops the
                    // folder monitors of View ▸ Auto Refresh.
                    self.reload(Side::Left, &sender);
                    self.reload(Side::Right, &sender);
                }
                if language_changed {
                    // The language is baked into every window as it is
                    // built: a different one means new windows.  A run
                    // of 7-Zip keeps going - its own windows are
                    // untouched - so the restart waits for it.
                    if self.cancel.is_some() {
                        self.set_status(t("The language changes when the program restarts"));
                    } else {
                        relaunch();
                    }
                } else {
                    self.set_status(t("Settings applied"));
                }
            }

            Msg::Dropped { side, items } => {
                // Real files join the folder or the archive the panel
                // shows; entries of an open archive are extracted into
                // the folder it shows.
                let mut files = Vec::new();
                let mut entries: Vec<(PathBuf, Vec<String>)> = Vec::new();
                for item in items {
                    match item {
                        DropItem::File(path) => files.push(path),
                        DropItem::Entry { archive, entry } => {
                            match entries.iter_mut().find(|(open, _)| *open == archive) {
                                Some((_, list)) => list.push(entry),
                                None => entries.push((archive, vec![entry])),
                            }
                        }
                    }
                }

                if let Some(archive) = self.panel(side).archive.clone() {
                    if files.is_empty() {
                        self.set_status(t("Cannot add archive entries to an archive"));
                        return;
                    }
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    let Some((working_dir, names)) = stage_files(&files) else {
                        self.set_status(t("Cannot create a temporary folder"));
                        return;
                    };
                    let mut request = CompressRequest::new(&archive);
                    request.append = true;
                    request.items = names;
                    request.working_dir = Some(working_dir);
                    request.work_dir = self.work_dir_path();
                    request.password = self.panel(side).password.clone();
                    self.pending = Pending::Compress(request.clone());
                    self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                    self.set_status(t("Compressing..."));
                    return;
                }

                let folder = self.panel(side).folder.clone();
                if !files.is_empty() {
                    match ops::copy_items(&files, &folder) {
                        Ok(message) => self.set_status(message),
                        Err(error) => self.set_status(error.to_string()),
                    }
                }
                if !entries.is_empty() {
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    let work_dir = self.work_dir_path();
                    let queue = entries
                        .into_iter()
                        .map(|(archive, list)| {
                            let mut request = ExtractRequest::new(&archive, &folder);
                            request.items = list;
                            request.restore_paths = true;
                            request.overwrite = OverwriteMode::Overwrite;
                            request.work_dir = work_dir.clone();
                            // The entries come from an archive a panel is
                            // showing: unpack them with its password.
                            request.password =
                                if self.left.archive.as_deref() == Some(archive.as_path()) {
                                    self.left.password.clone()
                                } else if self.right.archive.as_deref() == Some(archive.as_path()) {
                                    self.right.password.clone()
                                } else {
                                    String::new()
                                };
                            (request, folder.clone())
                        })
                        .collect();
                    self.extract_failures.clear();
                    self.extract_next_in_batch(queue, engine, &sender);
                    return;
                }
                sender.input(Msg::Refresh(side));
            }

            Msg::SaveConfig => self.save_config(),

            Msg::DeleteTemporaryFiles => {
                if self.cancel.is_some() {
                    self.set_status(t("Wait for the current operation to finish"));
                    return;
                }
                let verb = t("Delete Temporary Files...");
                self.set_status(t("Deleting..."));
                self.cancel = Some(jobs::local(
                    notifier(&sender),
                    &verb,
                    Vec::new(),
                    delete_temporary_files,
                ));
            }

            Msg::CancelJob => {
                if let Some(token) = self.cancel.take() {
                    token.cancel();
                    self.set_status(t("Cancelling..."));
                }
            }

            Msg::BenchmarkChunk { text, percent } => {
                if let Some(view) = &self.benchmark {
                    view.append(&text);
                    view.set_percent(percent);
                }
            }
            Msg::BenchmarkStop => {
                if let Some(view) = &self.benchmark {
                    if view.running.get() {
                        view.stop.set_sensitive(false);
                        // Keep the token: the window stays busy until the
                        // worker reports that the process is gone, so a
                        // second benchmark cannot overlap it.
                        if let Some(token) = &self.cancel {
                            token.cancel();
                        }
                        self.set_status(t("Cancelling..."));
                    }
                }
            }
            Msg::BenchmarkWindowClosed => {
                let running = self
                    .benchmark
                    .as_ref()
                    .is_some_and(|view| view.running.get());
                if running {
                    if let Some(token) = &self.cancel {
                        token.cancel();
                    }
                    self.set_status(t("Cancelling..."));
                }
                self.benchmark = None;
            }

            Msg::CreateFolder(name) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                let Some(archive) = panel.archive.clone() else {
                    // A plain folder: just make the directory.
                    let path = panel.folder.join(name.trim());
                    match std::fs::create_dir(&path) {
                        Ok(()) => {
                            self.set_status(tr_format(
                                "Created %1",
                                &[&path.display().to_string()],
                            ));
                            sender.input(Msg::Refresh(self.active));
                        }
                        Err(error) => {
                            self.set_status(tr_format(
                                "%1: %2",
                                &[&path.display().to_string(), &error.to_string()],
                            ));
                        }
                    }
                    return;
                };

                // 7-Zip stores a folder as an empty directory entry.
                let staging =
                    std::env::temp_dir().join(format!("zipbox-{}-folder", std::process::id()));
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
                request.work_dir = self.work_dir_path();
                self.pending = Pending::Compress(request.clone());
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Creating a folder..."));
            }

            Msg::TestArchive => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                if let Some(archive) = panel.archive.clone() {
                    let request = SimpleRequest {
                        archive,
                        password: panel.password.clone(),
                        work_dir: self.work_dir_path(),
                        ..Default::default()
                    };
                    jobs::simple(notifier(&sender), engine, request, "test");
                    self.set_status(t("Testing the archive..."));
                    return;
                }
                // A folder: the selected archives are tested, one after
                // another, the way the shell extension does it.
                let queue: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .filter(|name| is_archive_name(name))
                    .map(|name| panel.folder.join(name))
                    .filter(|path| path.is_file())
                    .collect();
                if queue.is_empty() {
                    self.set_status(t("Select something to test"));
                    return;
                }
                self.test_next(queue, engine, &sender);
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
                    PasswordRequest::Extract { request, target } => {
                        // An extraction that stopped for the password
                        // keeps what it was doing: a batch keeps its
                        // queue, a checked plan keeps its choices, and a
                        // single extraction waits for its answer.
                        match std::mem::replace(&mut self.pending, Pending::Nothing) {
                            pending @ Pending::ExtractCheck { .. } => pending,
                            pending @ Pending::Extract { .. } => pending,
                            queue @ Pending::ExtractBatch { .. } => queue,
                            _ => Pending::Extract {
                                request: request.clone(),
                                target: target.clone(),
                                plan: jobs::ExtractPlan::default(),
                            },
                        }
                    }
                    PasswordRequest::Compress { request } => Pending::Compress(request.clone()),
                    PasswordRequest::Test { path } => {
                        // A test run that stopped for the password keeps
                        // its queue; a prompt from anywhere else starts a
                        // single test.
                        match std::mem::replace(&mut self.pending, Pending::Nothing) {
                            queue @ Pending::TestBatch { .. } => queue,
                            _ => Pending::TestBatch {
                                current: path.clone(),
                                remaining: Vec::new(),
                            },
                        }
                    }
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
                    self.extract_baseline = None;
                    self.extract_batch = None;
                    self.progress = None;
                    self.started = None;
                    self.cancel = None;
                    self.set_status(t("Cancelled"));
                    self.report_extraction_errors();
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
                    Pending::ExtractCheck {
                        mut request,
                        target,
                        ask,
                    } => {
                        request.password = password;
                        self.pending = Pending::ExtractCheck {
                            request: request.clone(),
                            target: target.clone(),
                            ask,
                        };
                        if let Some(engine) = self.engine.clone() {
                            self.cancel = Some(jobs::check_extract(
                                notifier(&sender),
                                engine,
                                request,
                                target,
                            ));
                        }
                    }
                    Pending::Extract {
                        mut request,
                        target,
                        plan,
                    } => {
                        request.password = password;
                        if let Some(engine) = self.engine.clone() {
                            self.start_planned_extraction(request, target, plan, engine, &sender);
                        }
                    }
                    Pending::ExtractBatch {
                        mut current,
                        mut remaining,
                    } => {
                        // The password applies to the archive that
                        // stopped and to every archive in the queue:
                        // they were selected together and the user gave
                        // one password for all of them.
                        self.remembered_password = Some(password.clone());
                        current.0.password = password.clone();
                        for (request, _) in &mut remaining {
                            request.password = password.clone();
                        }
                        let mut queue = vec![current];
                        queue.extend(remaining);
                        if let Some(engine) = self.engine.clone() {
                            self.restart_extraction(queue, engine, &sender);
                        }
                    }
                    Pending::Compress(mut request) => {
                        request.password = password;
                        self.pending = Pending::Compress(request.clone());
                        if let Some(engine) = self.engine.clone() {
                            self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                        }
                    }
                    Pending::TestBatch { current, remaining } => {
                        self.pending = Pending::TestBatch {
                            current: current.clone(),
                            remaining,
                        };
                        if let Some(engine) = self.engine.clone() {
                            let request = SimpleRequest {
                                archive: current,
                                password,
                                work_dir: self.work_dir_path(),
                                ..Default::default()
                            };
                            self.cancel =
                                Some(jobs::simple(notifier(&sender), engine, request, "test"));
                            self.set_status(t("Testing the archive..."));
                        }
                    }
                    Pending::Nothing => {}
                }
            }

            Msg::Job(result) => self.handle(*result, &sender, root),

            Msg::ToggleTheme => {
                self.dark = !self.dark;
                if let Some(settings) = gtk4::Settings::default() {
                    settings.set_gtk_application_prefer_dark_theme(self.dark);
                }
            }
        }
    }

    fn update_view(&self, widgets: &mut Self::Widgets, _sender: ComponentSender<Self>) {
        {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static N: AtomicUsize = AtomicUsize::new(0);
            N.fetch_add(1, Ordering::Relaxed);
        }
        fill_panel(&self.left, &self.history, &widgets.left, self.show_parent);
        fill_panel(&self.right, &self.history, &widgets.right, self.show_parent);

        // Each panel keeps its own sort and view mode; the model is
        // applied here so a menu command and a column click end up in the
        // same state.
        apply_view_mode(&widgets.left, self.left.view_mode);
        apply_view_mode(&widgets.right, self.right.view_mode);
        // The floating switch shows the mode of its own panel.
        widgets.left.view_large.set_active(self.left.view_mode == 0);
        widgets.left.view_small.set_active(self.left.view_mode == 1);
        widgets.left.view_list.set_active(self.left.view_mode == 2);
        widgets
            .left
            .view_details
            .set_active(self.left.view_mode == 3);
        widgets
            .right
            .view_large
            .set_active(self.right.view_mode == 0);
        widgets
            .right
            .view_small
            .set_active(self.right.view_mode == 1);
        widgets
            .right
            .view_list
            .set_active(self.right.view_mode == 2);
        widgets
            .right
            .view_details
            .set_active(self.right.view_mode == 3);
        apply_sort(&widgets.left, self.left.sort_key, self.left.sort_ascending);
        apply_sort(
            &widgets.right,
            self.right.sort_key,
            self.right.sort_ascending,
        );

        // A selection command runs here: this is the only place that can
        // reach the selection model of the lists.
        if let Some(op) = self.pending_select.borrow_mut().take() {
            let focused_extension = self
                .active()
                .focused
                .as_deref()
                .map(crate::file_item::extension_of)
                .unwrap_or_default();
            apply_select_op(panel_widgets(widgets, self.active), &op, &focused_extension);
        }

        // A single-panel window keeps the other panel's state, it only
        // hides it, so F9 brings it back where it was.
        widgets
            .left
            .container
            .set_visible(self.two_panels || self.active == Side::Left);
        widgets
            .right
            .container
            .set_visible(self.two_panels || self.active == Side::Right);

        // View ▸ Path Bar hides the address row of both panels.
        widgets.left.path_bar.set_visible(self.show_path_bar);
        widgets.right.path_bar.set_visible(self.show_path_bar);

        widgets.archive_group.set_visible(self.show_archive_toolbar);
        widgets.file_group.set_visible(self.show_standard_toolbar);
        widgets.view_group.set_visible(self.show_standard_toolbar);
        widgets
            .toolbar_separator
            .set_visible(self.show_archive_toolbar && self.show_standard_toolbar);
        widgets
            .file_view_separator
            .set_visible(self.show_standard_toolbar);
        widgets
            .toolbar
            .set_visible(self.show_archive_toolbar || self.show_standard_toolbar);
        for button in &widgets.toolbar_buttons {
            button.label.set_visible(self.show_button_text);
            // The toggles show the state the model holds.
            if let Some(toggle) = button.button.downcast_ref::<gtk::ToggleButton>() {
                toggle.set_active(match button.action {
                    "two-panels" => self.two_panels,
                    "show-hidden" => self.active().show_hidden,
                    _ => false,
                });
            }
            button
                .image
                .set_pixel_size(if self.large_buttons { 32 } else { 24 });
            button
                .button
                .set_height_request(if self.large_buttons { 48 } else { -1 });
        }

        // The Favorites menu shows the stored paths; rebuild it only when
        // one of the slots changed.
        let signature = self
            .bookmarks
            .iter()
            .map(|slot| slot.as_deref().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\u{1f}");
        if widgets.favorites_rendered != signature {
            widgets.favorites_rendered = signature;
            menu::fill_favorites(&widgets.favorites, &self.bookmarks);
        }
        // The timestamp samples follow the UTC switch immediately; the
        // View menu refreshes them again whenever it opens.
        let utc = crate::file_item::timestamp_utc();
        if widgets.date_utc != utc {
            widgets.date_utc = utc;
            menu::refresh_dates(&widgets.date_group, widgets.date_position, &widgets.dates);
        }

        update_actions(self, widgets);

        widgets.status.set_text(&self.status);
        match &self.progress {
            Some((percent, file)) => {
                widgets.progress.set_visible(true);
                widgets
                    .progress
                    .set_fraction((*percent).clamp(0, 100) as f64 / 100.0);

                // The progress window follows the same report: the bar,
                // the file, and how long it has been running with an
                // estimate of what is left.
                let fraction = (*percent).clamp(0, 100) as f64 / 100.0;
                widgets.progress_window.set_visible(true);
                widgets.progress_op.set_text(&self.status);
                widgets.progress_file.set_text(file);
                widgets.progress_bar.set_fraction(fraction);
                let elapsed = self
                    .started
                    .map(|start| start.elapsed().as_secs())
                    .unwrap_or(0);
                let estimate = if *percent > 0 {
                    let total = elapsed.saturating_mul(100) / *percent as u64;
                    Some(total.saturating_sub(elapsed))
                } else {
                    None
                };
                widgets.progress_time.set_text(&match estimate {
                    Some(left) => tr_format(
                        "%1 elapsed, about %2 left",
                        &[&clock_text(elapsed), &clock_text(left)],
                    ),
                    None => tr_format("%1 elapsed", &[&clock_text(elapsed)]),
                });
            }
            None => {
                widgets.progress.set_visible(false);
                widgets.progress_window.set_visible(false);
            }
        }

        // A failed extraction reports after its work has stopped: the
        // progress window is gone by now, so the modal dialog stands
        // alone over the panel and cannot be missed.
        let report = self.error_dialog.borrow().clone();
        if let Some(report) = report {
            if let Some(window) = widgets
                .status
                .root()
                .and_downcast::<gtk::ApplicationWindow>()
            {
                *self.error_dialog.borrow_mut() = None;
                dialogs::show_error_dialog(&window, &report);
            }
        }

        if let Some(target) = self.focus_request.borrow_mut().take() {
            match target {
                FocusTarget::Path(side) => {
                    // A hidden path bar cannot take the keyboard.
                    if self.show_path_bar {
                        panel_widgets(widgets, side).path_edit.grab_focus();
                    }
                }
                FocusTarget::List(side) => {
                    let panel = panel_widgets(widgets, side);
                    if panel.stack.visible_child_name().as_deref() == Some("icons") {
                        panel.grid.grab_focus();
                    } else {
                        panel.view.grab_focus();
                    }
                }
            }
        }
    }
}

fn panel_widgets(widgets: &AppWidgets, side: Side) -> &PanelWidgets {
    match side {
        Side::Left => &widgets.left,
        Side::Right => &widgets.right,
    }
}

/// Greys out the commands that cannot run right now, the way 7zFM does
/// when its File menu is rebuilt, and copies the state of the check
/// commands out of the model.
fn update_actions(model: &AppModel, widgets: &AppWidgets) {
    use gtk4::glib::variant::ToVariant;

    for (name, action) in &widgets.actions {
        let Some(command) = Command::from_name(name) else {
            continue;
        };
        let enabled = command.implemented() && model.command_enabled(command);
        action.set_enabled(enabled);
        if action.state().is_none() {
            continue;
        }
        // The model is the truth for the check marks: a radio group
        // shows the entry whose target equals the state.
        let state = match command {
            Command::TwoPanels => Some(model.two_panels.to_variant()),
            Command::ToolbarArchive => Some(model.show_archive_toolbar.to_variant()),
            Command::ToolbarStandard => Some(model.show_standard_toolbar.to_variant()),
            Command::ToolbarLarge => Some(model.large_buttons.to_variant()),
            Command::ToolbarButtonsText => Some(model.show_button_text.to_variant()),
            Command::PathBar => Some(model.show_path_bar.to_variant()),
            Command::Flat => Some(model.flat.to_variant()),
            Command::ShowHidden => Some(model.active().show_hidden.to_variant()),
            Command::AutoRefresh => Some(model.auto_refresh.to_variant()),
            Command::Sort(_) => Some(model.active().sort_key.to_variant()),
            Command::ViewMode(_) => Some(model.active().view_mode.to_variant()),
            Command::Timestamp(_) => Some(crate::file_item::timestamp_level().to_variant()),
            Command::TimestampUtc => Some(crate::file_item::timestamp_utc().to_variant()),
            _ => None,
        };
        if let Some(state) = state {
            action.set_state(&state);
        }
    }
}

impl AppModel {
    fn command_enabled(&self, command: Command) -> bool {
        let panel = self.active();
        // The focused row, looked up in the real entries: the ".." row is
        // a navigation shortcut, not a file, and may never be renamed,
        // copied or moved.
        let focused = panel
            .focused
            .as_deref()
            .and_then(|name| panel.rows.iter().find(|row| row.name == name));
        // Exactly one selected entry, and a file: Split / Combine / Link.
        let single_file = {
            let selected: Vec<&LocalEntry> = panel
                .rows
                .iter()
                .filter(|row| panel.selected.iter().any(|name| name == &row.name))
                .collect();
            selected.len() == 1 && !selected[0].is_dir
        };
        match command {
            Command::Add | Command::AddSevenZip | Command::AddZip => {
                !panel.is_archive() && !panel.selected.is_empty()
            }
            Command::Extract | Command::ExtractHere | Command::ExtractToName => {
                panel.is_archive() || panel.selected.iter().any(|name| is_archive_name(name))
            }
            Command::Test => {
                panel.is_archive() || panel.selected.iter().any(|name| is_archive_name(name))
            }
            Command::Delete => !panel.selected.is_empty(),
            Command::Rename | Command::Properties => focused.is_some(),
            // A directory has nothing to show in the viewer or the editor.
            Command::View | Command::Edit => focused.is_some_and(|row| !row.is_dir),
            Command::CopyTo | Command::MoveTo => !panel.selected.is_empty() || focused.is_some(),
            Command::Split | Command::Combine => !panel.is_archive() && single_file,
            Command::CreateFile => !panel.is_archive(),
            Command::Link => !panel.is_archive() && single_file,
            // A slot stores a filesystem path; an archive's inner path
            // would not be usable again.
            Command::SetBookmark(_) => !panel.is_archive(),
            Command::Up => self.can_go_up(),
            _ => true,
        }
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// One cell of the icon views: the icon with the name under it when the
/// buttons are large, beside it when they are small.
/// The right-click menu and the drag of one row.  `target` is the cell
/// widget of the row: the child inside hugs its words, the cell covers
/// the column, and a press beside the words must grab the row too - so
/// the row under the pointer is dragged even before the list has
/// selected it.
fn wire_row(item: &gtk::ListItem, target: &gtk::Widget, drag: &RowDrag) {
    let row = item.clone();
    let hit = drag.hit.clone();
    let click = gtk::GestureClick::new();
    click.set_button(3);
    click.connect_pressed(move |_, _, _, _| {
        let position = row.position();
        hit.set(if position == u32::MAX {
            None
        } else {
            Some(position)
        });
    });
    target.add_controller(click);

    let row = item.clone();
    let selection = drag.selection.clone();
    let origin = drag.origin.clone();
    let password = drag.password.clone();
    let engine = drag.engine.clone();
    let source = gtk::DragSource::new();
    source.set_actions(gtk4::gdk::DragAction::COPY);
    source.connect_prepare(move |_, _, _| {
        let position = row.position();
        let known = (position != u32::MAX).then_some(position);
        if let Some(position) = known {
            // A drag of one row that is not part of the selection acts
            // on that row.
            if !selection.is_selected(position) {
                // The row under the pointer becomes the selection: the
                // rows selected before are not dragged along.
                selection.unselect_all();
                selection.select_item(position, false);
            }
        }
        drag_payload(
            &selection,
            &origin.borrow(),
            known,
            engine.as_ref(),
            &password.borrow(),
        )
    });

    // Without an icon of its own a drag is only a bare cursor: the
    // snapshot GTK falls back on is a tiny unreadable cell.  This one
    // shows what is being dragged - the name, or the number of rows.
    let row = item.clone();
    let selection = drag.selection.clone();
    source.connect_drag_begin(move |_, drag_object| {
        let position = row.position();
        let mut positions: Vec<u32> = Vec::new();
        let bitset = selection.selection();
        if let Some((mut iter, first)) = gtk::BitsetIter::init_first(&bitset) {
            positions.push(first);
            positions.extend(iter.by_ref());
        }
        if positions.is_empty() && position != u32::MAX {
            positions.push(position);
        }
        let mut caption = String::new();
        let mut icon = "text-x-generic-symbolic";
        let mut count = 0usize;
        for position in positions {
            let Some(entry) = selection.item(position).and_downcast::<FileItem>() else {
                continue;
            };
            if entry.is_parent() {
                continue;
            }
            count += 1;
            if count == 1 {
                caption = entry.name();
                if let Some(name) = crate::file_item::icon_name(&caption, entry.is_dir(), false) {
                    icon = name;
                }
            }
        }
        if count == 0 {
            return;
        }
        if count > 1 {
            caption = tr_format("%1 item(s)", &[&count.to_string()]);
        }

        let content = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
        content.set_margin_top(4);
        content.set_margin_bottom(4);
        content.set_margin_start(8);
        content.set_margin_end(8);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(32);
        let label = gtk::Label::new(Some(&caption));
        content.append(&image);
        content.append(&label);
        gtk::DragIcon::for_drag(drag_object).set_child(Some(&content));
    });

    target.add_controller(source);
}

/// Notes the row under the pointer and wires its cell (see
/// [`wire_row`]).  The cell widget around the child exists only once
/// the list has placed it, which is at the first map.
fn remember_row(item: &gtk::ListItem, widget: &impl IsA<gtk::Widget>, drag: &RowDrag) {
    let child = widget.upcast_ref::<gtk::Widget>().clone();
    let wired = std::rc::Rc::new(std::cell::Cell::new(false));
    let item = item.clone();
    let drag = drag.clone();
    child.connect_map(move |child| {
        if wired.get() {
            return;
        }
        // The cell around the child covers the whole column; the child
        // alone is only as wide as its content.
        let target = child.parent().unwrap_or_else(|| child.clone());
        wired.set(true);
        wire_row(&item, &target, &drag);
    });
}

fn grid_factory(large: bool, drag: &RowDrag) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let drag = drag.clone();
    factory.connect_setup(move |_, item| {
        let image = gtk::Image::new();
        image.set_pixel_size(if large { 48 } else { 24 });

        // The ".." row is a folder that walks up: the same folder icon
        // with a small upward badge says where it goes.
        let badge = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
        badge.add_css_class("parent-badge");
        badge.set_halign(gtk::Align::End);
        badge.set_valign(gtk::Align::End);
        badge.set_margin_end(if large { 4 } else { 1 });
        badge.set_margin_bottom(if large { 3 } else { 1 });
        badge.set_visible(false);
        let arrow = gtk::Image::from_icon_name("go-up-symbolic");
        arrow.set_pixel_size(if large { 12 } else { 8 });
        badge.append(&arrow);
        let icon = gtk::Overlay::new();
        icon.set_child(Some(&image));
        icon.add_overlay(&badge);

        let label = gtk::Label::new(None);
        label.set_ellipsize(pango::EllipsizeMode::End);
        if large {
            label.set_lines(2);
            label.set_wrap(true);
            label.set_xalign(0.5);
        } else {
            // Small icons put the name beside the icon: start it right
            // after the icon instead of centring short names in the
            // fixed-width label.
            label.set_xalign(0.0);
        }
        // The cells of a grid share one size, the largest of them all:
        // a name that asks for more would widen every cell.  A fixed
        // width in characters keeps the grid packed and the names
        // inside their cell, readable instead of cut to "a...".
        label.set_width_chars(if large { 9 } else { 13 });
        label.set_max_width_chars(if large { 9 } else { 13 });

        let inner = gtk::Box::new(
            if large {
                gtk4::Orientation::Vertical
            } else {
                gtk4::Orientation::Horizontal
            },
            if large { 4 } else { 6 },
        );
        if large {
            inner.set_halign(gtk4::Align::Center);
        }
        inner.set_margin_top(6);
        inner.set_margin_bottom(6);
        inner.set_margin_start(6);
        inner.set_margin_end(6);
        inner.append(&icon);
        inner.append(&label);

        // The cell itself has no margins and fills the grid cell, so a
        // drag starts anywhere in the cell and not only on the icon or
        // the name.
        let cell = gtk::Box::new(gtk4::Orientation::Vertical, 0);
        cell.append(&inner);
        cell.add_css_class("file-cell");
        if !large {
            // One row of the small-icon grid: the icon and the name
            // beside it.  The grid fills the panel with as many of
            // these as fit.
            inner.set_valign(gtk4::Align::Center);
        }

        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&cell));
            remember_row(item, &cell, &drag);
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(cell)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let Some(inner) = cell.first_child().and_downcast::<gtk::Box>() else {
            return;
        };
        let (Some(icon), Some(label)) = (
            inner.first_child().and_downcast::<gtk::Overlay>(),
            inner.last_child().and_downcast::<gtk::Label>(),
        ) else {
            return;
        };
        let Some(image) = icon.child().and_downcast::<gtk::Image>() else {
            return;
        };
        let badge = {
            let children = icon.observe_children();
            (0..children.n_items())
                .filter_map(|index| children.item(index).and_downcast::<gtk::Widget>())
                .find(|widget| widget.has_css_class("parent-badge"))
        };
        image.set_icon_name(crate::file_item::icon_name(
            &entry.name(),
            entry.is_dir(),
            entry.is_parent(),
        ));
        if let Some(badge) = badge {
            badge.set_visible(entry.is_parent());
        }
        label.set_text(&entry.name());
        // A truncated name is still readable on hover.  The grid's
        // pick lands on the cell wrapper, so the wrapper gets the text
        // as well as the label.
        label.set_tooltip_text(Some(&entry.name()));
    });
    factory
}

/// The sort of one column: folders first, then the key, and the name as
/// the tie-breaker of every key - the order 7zFM keeps.
fn column_sorter(key: u8) -> gtk::CustomSorter {
    use std::cmp::Ordering;

    gtk::CustomSorter::new(move |a, b| {
        let (Some(a), Some(b)) = (a.downcast_ref::<FileItem>(), b.downcast_ref::<FileItem>())
        else {
            return gtk4::Ordering::Equal;
        };
        if a.is_parent() || b.is_parent() {
            return match (a.is_parent(), b.is_parent()) {
                (true, true) => gtk4::Ordering::Equal,
                (true, false) => gtk4::Ordering::Smaller,
                _ => gtk4::Ordering::Larger,
            };
        }
        let names = || natural_cmp(&a.name().to_lowercase(), &b.name().to_lowercase());
        let order = match (a.is_dir(), b.is_dir()) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => match key {
                0 => names(),
                1 => natural_cmp(&a.extension(), &b.extension()).then_with(names),
                2 => a.modified_raw().cmp(&b.modified_raw()).then_with(names),
                _ => a.size().cmp(&b.size()).then_with(names),
            },
        };
        match order {
            Ordering::Less => gtk4::Ordering::Smaller,
            Ordering::Equal => gtk4::Ordering::Equal,
            Ordering::Greater => gtk4::Ordering::Larger,
        }
    })
}

/// Switches between the list and the icon views.  The list mode shows
/// only the name column; the icon modes swap the factory to change the
/// icon size.
fn apply_view_mode(widgets: &PanelWidgets, mode: u8) {
    if widgets.applied_view.get() == mode {
        return;
    }
    widgets.applied_view.set(mode);
    let icons = mode < 2;
    let visible = if icons { "icons" } else { "details" };
    if widgets.stack.visible_child_name().as_deref() != Some(visible) {
        widgets.stack.set_visible_child_name(visible);
    }
    if icons {
        // The factory owns the cell layout; a new one is cheap and keeps
        // the size decision in one place.
        widgets
            .grid
            .set_factory(Some(&grid_factory(mode == 0, &widgets.drag)));
    }
    widgets.name_column.set_visible(true);
    widgets.size_column.set_visible(!icons && mode == 3);
    widgets.extension_column.set_visible(!icons && mode == 3);
    widgets.time_column.set_visible(!icons && mode == 3);
}

/// Applies the sort of the model to the view once.
fn apply_sort(widgets: &PanelWidgets, key: u8, ascending: bool) {
    if widgets.applied_sort.get() == (key, ascending) {
        return;
    }
    widgets.applied_sort.set((key, ascending));
    let direction = if ascending {
        gtk::SortType::Ascending
    } else {
        gtk::SortType::Descending
    };
    let column = match key {
        0 => Some(&widgets.name_column),
        1 => Some(&widgets.extension_column),
        2 => Some(&widgets.time_column),
        3 => Some(&widgets.size_column),
        _ => None,
    };
    widgets.view.sort_by_column(column, direction);
}

/// Runs one Edit menu selection command against the list.
fn apply_select_op(widgets: &PanelWidgets, op: &SelectOp, focused_extension: &str) {
    let items = widgets.store.n_items();
    let row = |position: u32| widgets.store.item(position).and_downcast::<FileItem>();
    let set = |position: u32, select: bool| {
        if select {
            widgets.selection.select_item(position, false);
        } else {
            widgets.selection.unselect_item(position);
        }
    };

    match op {
        SelectOp::All => {
            widgets.selection.select_all();
        }
        SelectOp::None => {
            widgets.selection.unselect_all();
        }
        SelectOp::Invert => {
            for position in 0..items {
                let selected = widgets.selection.is_selected(position);
                set(position, !selected);
            }
        }
        SelectOp::Mask(pattern, add) => {
            for position in 0..items {
                if let Some(item) = row(position) {
                    if !item.is_parent() && wildcard_match(pattern, &item.name()) {
                        set(position, *add);
                    }
                }
            }
        }
        SelectOp::ByType(add) => {
            for position in 0..items {
                if let Some(item) = row(position) {
                    if !item.is_parent() && item.extension() == focused_extension {
                        set(position, *add);
                    }
                }
            }
        }
    }
}

/// The DOS mask of Select / Deselect: `*` runs, `?` single characters,
/// case-insensitive.  `*.*` is the classic "everything".
fn wildcard_match(pattern: &str, text: &str) -> bool {
    fn matches(pattern: &[u8], text: &[u8]) -> bool {
        match pattern.first() {
            None => text.is_empty(),
            Some(b'*') => (0..=text.len()).any(|skip| matches(&pattern[1..], &text[skip..])),
            Some(b'?') => !text.is_empty() && matches(&pattern[1..], &text[1..]),
            Some(first) => {
                !text.is_empty() && *first == text[0] && matches(&pattern[1..], &text[1..])
            }
        }
    }

    if pattern == "*.*" {
        return true;
    }
    matches(
        pattern.to_ascii_lowercase().as_bytes(),
        text.to_ascii_lowercase().as_bytes(),
    )
}

/// Fills one panel: the path bar, the history popover, the list and the
/// four status fields.
fn fill_panel(panel: &Panel, history: &[String], widgets: &PanelWidgets, show_parent: bool) {
    // A drag from this panel carries entries of this archive, unpacked
    // with the password it was opened with.
    *widgets.drag_origin.borrow_mut() = panel.archive.clone();
    *widgets.drag.password.borrow_mut() = panel.password.clone();

    let text = panel.path_text();
    if !widgets.editing.get() && widgets.path_edit.text() != text {
        widgets.writing.set(true);
        widgets.path_edit.set_text(&text);
        widgets.writing.set(false);
    }

    // History, newest first.
    while let Some(row) = widgets.history_list.row_at_index(0) {
        widgets.history_list.remove(&row);
    }
    for entry in history.iter().take(15) {
        let label = gtk::Label::new(Some(entry));
        label.set_xalign(0.0);
        label.set_ellipsize(pango::EllipsizeMode::Middle);
        label.set_margin_top(4);
        label.set_margin_bottom(4);
        label.set_margin_start(8);
        label.set_margin_end(8);
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&label));
        widgets.history_list.append(&row);
    }

    // Rebuild the store only when the rows changed: rebuilding moves the
    // list cursor back to the first row, which would make Enter open the
    // wrong item after every message.
    if widgets.shown.get() != panel.version {
        widgets.shown.set(panel.version);
        // One splice, not one append per row: every append announces a
        // change to the sorting and selection models behind the view,
        // and a flat view has a hundred thousand rows to announce.
        let mut rows: Vec<FileItem> = Vec::with_capacity(panel.rows.len() + 1);
        if show_parent {
            rows.push(FileItem::parent_row());
        }
        rows.extend(panel.rows.iter().map(|entry| entry.to_item()));
        widgets.store.splice(0, widgets.store.n_items(), &rows);

        // The splice drops what was selected: put the rows the panel
        // still has selected back, by name.  One `set_selection` call
        // keeps this to a single change notification even when a big
        // extraction left thousands of rows selected.
        let wanted: std::collections::HashSet<&str> =
            panel.selected.iter().map(String::as_str).collect();
        let selected = gtk4::Bitset::new_empty();
        let n_items = widgets.selection.n_items();
        for position in 0..n_items {
            if let Some(item) = widgets.selection.item(position).and_downcast::<FileItem>() {
                if !item.is_parent() && wanted.contains(item.name().as_str()) {
                    selected.add(position);
                }
            }
        }
        widgets
            .selection
            .set_selection(&selected, &gtk4::Bitset::new_range(0, n_items));
    }

    // Status bar: selected count, selected size, focused size and time.
    widgets.count.set_text(&tr_format(
        "%1 / %2 object(s) selected",
        &[
            &panel.selected.len().to_string(),
            &panel.rows.len().to_string(),
        ],
    ));

    let selected: Vec<&LocalEntry> = {
        // A selection can be as large as the folder: look the names up
        // in a set instead of scanning the list once per row.
        let chosen: std::collections::HashSet<&str> =
            panel.selected.iter().map(String::as_str).collect();
        panel
            .rows
            .iter()
            .filter(|row| chosen.contains(row.name.as_str()))
            .collect()
    };
    widgets.selected_size.set_text(&if selected.is_empty() {
        String::new()
    } else {
        format_size(selected.iter().map(|row| row.size).sum())
    });

    match panel
        .focused
        .as_ref()
        .and_then(|name| panel.rows.iter().find(|row| &row.name == name))
    {
        Some(row) => {
            widgets.item_size.set_text(&if row.is_dir {
                String::new()
            } else {
                format_size(row.size)
            });
            widgets
                .item_time
                .set_text(&crate::file_item::format_timestamp(row.modified_raw));
        }
        None => {
            widgets.item_size.set_text("");
            widgets.item_time.set_text("");
        }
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
        modified_raw: entry.modified_nanos(),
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
        PasswordRequest::Open { path, .. }
        | PasswordRequest::List { path, .. }
        | PasswordRequest::Test { path } => {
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

/// Symbolic icon for a toolbar button.
fn toolbar_icon(action: &str) -> &'static str {
    match action {
        "add" => "document-new-symbolic",
        "extract" => "document-open-symbolic",
        "test" => "emblem-ok-symbolic",
        "refresh" => "view-refresh-symbolic",
        "copy-to" => "edit-copy-symbolic",
        "move-to" => "mail-send-symbolic",
        "delete" => "edit-delete-symbolic",
        "properties" => "dialog-information-symbolic",
        "two-panels" => "view-dual-symbolic",
        "show-hidden" => "view-reveal-symbolic",
        _ => "dialog-information-symbolic",
    }
}

fn toolbar_button(
    action: &'static str,
    label: &str,
    sender: &ComponentSender<AppModel>,
) -> ToolbarButton {
    let image = gtk::Image::from_icon_name(toolbar_icon(action));
    image.set_pixel_size(24);

    let text = gtk::Label::new(Some(label));
    text.set_visible(true);

    let content = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    content.set_margin_top(3);
    content.set_margin_bottom(3);
    content.append(&image);
    content.append(&text);

    // The panel and hidden-files switches are toggles that show their
    // state.  Their actions take a value - the state to set - so a
    // button cannot activate one by name with no value and have it mean
    // "flip": the button sends the command, and the view below keeps its
    // face in step with the model.
    let button: gtk::Button = match action {
        "two-panels" | "show-hidden" => {
            let toggle = gtk::ToggleButton::new();
            {
                let sender = sender.clone();
                let command = menu::command_of(action);
                toggle.connect_clicked(move |_| sender.input(Msg::Command(command)));
            }
            toggle.upcast()
        }
        _ => {
            let button = gtk::Button::new();
            button.set_action_name(Some(&format!("win.{action}")));
            button
        }
    };
    button.set_child(Some(&content));
    // The visible word follows 7zFM's toolbar ("Copy", "Move", "Info");
    // the tooltip names the menu entry the button runs, so the dialog
    // behind Copy/Move and the Properties window are not mistaken for
    // clipboard verbs.
    let tip = match action {
        "copy-to" => t("Copy To..."),
        "move-to" => t("Move To..."),
        "properties" => t("Properties"),
        _ => label.to_string(),
    };
    button.set_tooltip_text(Some(&tip));
    button.add_css_class("flat");
    button.add_css_class("toolbar-button");

    ToolbarButton {
        action,
        button,
        image,
        label: text,
    }
}

/// Starts the program again, with the same arguments.  The interface
/// language is baked into the windows as they are built, so a change
/// shows itself only in fresh windows - which is what this brings up.
pub(crate) fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if std::process::Command::new(exe).args(&args).spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

/// Creates one `win.<name>` action and binds it to a message.
///
/// `key_twin` makes the parameterless copy of a stateful command: the
/// menu action carries state and shows the check mark, but GTK refuses to
/// activate such an action from a keyboard shortcut, so the key is bound
/// to the twin.
fn add_action(
    window: &gtk::ApplicationWindow,
    sender: &ComponentSender<AppModel>,
    name: &'static str,
    command: Command,
    key_twin: bool,
) -> gio::SimpleAction {
    use gtk4::glib::variant::ToVariant;

    let stateful = !key_twin
        && matches!(
            command,
            Command::TwoPanels
                | Command::ToolbarArchive
                | Command::ToolbarStandard
                | Command::ToolbarLarge
                | Command::ToolbarButtonsText
                | Command::PathBar
                | Command::ViewMode(_)
                | Command::Sort(_)
                | Command::Flat
                | Command::ShowHidden
                | Command::AutoRefresh
                | Command::Timestamp(_)
                | Command::TimestampUtc
        );

    let action = if stateful {
        let initial = match command {
            Command::ViewMode(_) => 3u8.to_variant(),
            Command::Sort(_) => 0u8.to_variant(),
            Command::Timestamp(_) => 1u8.to_variant(),
            Command::Flat | Command::ShowHidden | Command::AutoRefresh | Command::TimestampUtc => {
                false.to_variant()
            }
            _ => true.to_variant(),
        };
        let kind = initial.type_();
        gio::SimpleAction::new_stateful(name, Some(kind), &initial)
    } else {
        gio::SimpleAction::new(name, None)
    };

    let sender = sender.clone();
    action.connect_activate(move |_action, _parameter| {
        // The model owns the state: a check command flips what the model
        // holds and `update_view` copies the result back onto the action,
        // so the menu check mark, the panel and the key twin all follow
        // one truth.  A menu item passes its target here and a key passes
        // nothing; either way the command just runs.
        //
        // Delete is the one command whose meaning depends on Shift, and
        // the activation is the only moment that knows: read the modifier
        // here, synchronously, before the key can be released and before
        // the queued message reaches `update`.
        if command == Command::Delete {
            sender.input(Msg::DeleteSelected(shift_held()));
        } else {
            sender.input(Msg::Command(command));
        }
    });

    action.set_enabled(command.implemented());
    window.add_action(&action);
    action
}

fn build(
    root: &gtk::ApplicationWindow,
    sender: &ComponentSender<AppModel>,
    engine: Option<Engine>,
) -> AppWidgets {
    root.set_title(Some("zipbox"));
    root.set_default_size(1180, 720);

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 0);

    // ---- title bar -----------------------------------------------------
    // The window buttons stay in a modern header bar; the menus sit below
    // it in the content area, the way the classic 7zFM window is laid out.
    let header = gtk::HeaderBar::new();
    let theme = gtk::Button::from_icon_name("weather-clear-night-symbolic");
    theme.set_action_name(Some("win.theme"));
    theme.set_tooltip_text(Some(&t("Theme")));
    header.pack_end(&theme);
    root.set_titlebar(Some(&header));

    // ---- actions -------------------------------------------------------
    let mut actions = Vec::new();
    for (name, command) in menu::ACTIONS {
        actions.push((*name, add_action(root, sender, name, *command, false)));
    }
    for (name, command) in menu::KEY_ACTIONS {
        actions.push((*name, add_action(root, sender, name, *command, true)));
    }

    // ---- bookmark keys -------------------------------------------------
    // Alt+0..9 opens a Favorites slot, Alt+Shift+0..9 sets one.  These
    // are matched on the physical key: a shortcut matches the symbol of
    // the key, and Shift+1 is '!', so no spelling of "Alt+Shift+1" works
    // on every layout.  On the X11 keymap 10..18 are the keys '1'..'9'
    // and 19 is '0', the way 7zFM sees VK_1..VK_9.
    {
        let sender = sender.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, _key, keycode, state| {
            use gtk4::gdk::ModifierType;
            use gtk4::glib::Propagation;

            let alt = state.contains(ModifierType::ALT_MASK);
            let shift = state.contains(ModifierType::SHIFT_MASK);
            if !alt || state.contains(ModifierType::CONTROL_MASK) {
                return Propagation::Proceed;
            }
            let slot = match keycode {
                10..=18 => keycode - 9,
                19 => 0,
                _ => return Propagation::Proceed,
            } as u8;
            let command = if shift {
                Command::SetBookmark(slot)
            } else {
                Command::Bookmark(slot)
            };
            sender.input(Msg::Command(command));
            Propagation::Stop
        });
        root.add_controller(keys);
    }

    // Shortcuts go to the application's accel map, which is name based
    // and may be filled in before the actions exist.  `RelmApp` keeps its
    // window in the one global `gtk::Application`.
    let application = relm4::main_application();
    for (action, keys) in menu::ACCELS {
        application.set_accels_for_action(action, keys);
    }

    // A soft highlight under the pointer: the cells of the lists are
    // plain boxes and labels, and the theme gives those no hover state
    // of their own.
    let css = gtk::CssProvider::new();
    css.load_from_string(
        ".file-cell.hovered { background-color: alpha(currentColor, 0.08); border-radius: 6px; }\n\
         .view-switch button {\n\
             min-width: 18px;\n\
             min-height: 18px;\n\
             padding: 1px;\n\
             border: none;\n\
             box-shadow: none;\n\
             background: none;\n\
             border-radius: 6px;\n\
             opacity: 0.6;\n\
         }\n\
         .view-switch button:hover { background-color: alpha(currentColor, 0.10); opacity: 1; }\n\
         .view-switch button:checked { background-color: alpha(currentColor, 0.20); opacity: 1; }\n\
         .menubar-button {\n\
             padding: 2px;\n\
             min-width: 0;\n\
             min-height: 0;\n\
             border: none;\n\
             box-shadow: none;\n\
             background: none;\n\
             border-radius: 4px;\n\
         }\n\
         .menubar-button:hover { background-color: alpha(currentColor, 0.10); }\n\
         .parent-badge {\n\
             background-color: rgba(255, 255, 255, 0.92);\n\
             border-radius: 999px;\n\
             padding: 1px;\n\
             color: #1c1c1c;\n\
             box-shadow: 0 1px 2px rgba(0, 0, 0, 0.25);\n\
         }",
    );
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // ---- menu bar ------------------------------------------------------
    // A row of menu buttons: the label carries the access key of the bar
    // ("文件(F)") and the popover holds the menu itself.  A plain row on
    // purpose - the widget of GtkPopoverMenuBar keeps its popovers to
    // itself, and Alt+letter has to open them from the keyboard.
    let menubar = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
    menubar.set_margin_top(2);
    menubar.set_margin_bottom(2);
    menubar.set_margin_start(4);
    let bars = menu::menus();
    let view_menu = menu::bar_index_of('V');
    for (index, (label, menu)) in bars.bar.iter().enumerate() {
        let text = gtk::Label::new(Some(label));
        text.set_margin_start(3);
        text.set_margin_end(3);
        let button = gtk::MenuButton::new();
        button.set_child(Some(&text));
        button.set_popover(Some(&gtk::PopoverMenu::from_model(Some(menu))));
        button.set_has_frame(false);
        button.add_css_class("flat");
        button.add_css_class("menubar-button");
        // The date submenu shows the current time: rebuild it every time
        // the View menu opens, the way 7zFM rebuilds its menu.
        if Some(index) == view_menu {
            let dates = bars.dates.clone();
            let group = bars.date_group.clone();
            let position = bars.date_position;
            button.connect_active_notify(move |button| {
                if button.is_active() {
                    menu::refresh_dates(&group, position, &dates);
                }
            });
        }
        menubar.append(&button);
    }
    outer.append(&menubar);

    // Alt+letter opens the menu whose label shows the letter - the "(F)"
    // of the bar - the way the menu bar of Windows works.
    {
        let menubar = menubar.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, state| {
            use gtk4::gdk::ModifierType;
            use gtk4::glib::Propagation;

            if !state.contains(ModifierType::ALT_MASK) || state.contains(ModifierType::CONTROL_MASK)
            {
                return Propagation::Proceed;
            }
            let Some(letter) = key.to_unicode() else {
                return Propagation::Proceed;
            };
            let Some(index) = menu::bar_index_of(letter) else {
                return Propagation::Proceed;
            };
            popup_menu(&menubar, index);
            Propagation::Stop
        });
        root.add_controller(keys);
    }

    // ---- toolbar -------------------------------------------------------
    let toolbar = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    toolbar.add_css_class("toolbar");
    toolbar.set_margin_start(6);
    toolbar.set_margin_end(6);
    toolbar.set_margin_top(2);
    toolbar.set_margin_bottom(2);

    let archive_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let file_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let view_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let mut toolbar_buttons = Vec::new();
    for (action, label) in menu::ARCHIVE_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        archive_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    for (action, label) in menu::FILE_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        file_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    for (action, label) in menu::VIEW_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        view_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    toolbar.append(&archive_group);
    // The archive, file and view groups read as separate blocks.
    let toolbar_separator = gtk::Separator::new(gtk4::Orientation::Vertical);
    toolbar.append(&toolbar_separator);
    toolbar.append(&file_group);
    let file_view_separator = gtk::Separator::new(gtk4::Orientation::Vertical);
    toolbar.append(&file_view_separator);
    toolbar.append(&view_group);
    outer.append(&toolbar);

    // A right click on the toolbar opens the switches of View > Toolbars:
    // the same menu, at the pointer.  The popover hangs on the toolbar
    // itself and the controller keeps only a weak handle on it, so the
    // window disposal does not walk in circles as it did for the panel
    // context menu.
    let toolbar_menu = gtk::PopoverMenu::from_model(Some(&menu::toolbars_menu()));
    toolbar_menu.set_has_arrow(false);
    toolbar_menu.set_parent(&toolbar);
    {
        let toolbar_menu = toolbar_menu.downgrade();
        let click = gtk::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, x, y| {
            let Some(toolbar_menu) = toolbar_menu.upgrade() else {
                return;
            };
            toolbar_menu
                .set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x as i32, y as i32, 0, 0)));
            toolbar_menu.popup();
        });
        toolbar.add_controller(click);
    }

    // ---- two panels ----------------------------------------------------
    let split = gtk::Paned::new(gtk4::Orientation::Horizontal);
    split.set_vexpand(true);

    let left = build_panel(sender, Side::Left, engine.clone());
    let right = build_panel(sender, Side::Right, engine);
    split.set_start_child(Some(&left.container));
    split.set_end_child(Some(&right.container));
    split.set_position(590);
    // `pspec` has no default for this on older GTK; keep both halves equal.
    split.set_resize_start_child(true);
    split.set_resize_end_child(true);
    outer.append(&split);

    // ---- message and progress line -------------------------------------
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
    progress.set_width_request(220);
    progress.set_visible(false);

    status_box.append(&status);
    status_box.append(&progress);
    outer.append(&status_box);

    root.set_child(Some(&outer));

    // ---- the progress window ------------------------------------------
    // 7zFM runs long operations in their own window; the bar in the main
    // window stays as a hint when this one is closed.
    let progress_window = gtk4::Window::builder()
        .transient_for(root)
        .title(t("Working..."))
        .default_width(480)
        .resizable(false)
        .build();
    let progress_outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    progress_outer.set_margin_top(12);
    progress_outer.set_margin_bottom(12);
    progress_outer.set_margin_start(12);
    progress_outer.set_margin_end(12);

    let progress_op = gtk4::Label::new(None);
    progress_op.set_xalign(0.0);
    progress_outer.append(&progress_op);

    let progress_bar = gtk4::ProgressBar::new();
    progress_bar.set_show_text(true);
    progress_outer.append(&progress_bar);

    let progress_file = gtk4::Label::new(None);
    progress_file.set_xalign(0.0);
    progress_file.set_ellipsize(pango::EllipsizeMode::Middle);
    progress_outer.append(&progress_file);

    let progress_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let progress_time = gtk4::Label::new(None);
    progress_time.set_xalign(0.0);
    progress_time.set_hexpand(true);
    let progress_cancel = gtk4::Button::with_label(&t("Cancel"));
    progress_row.append(&progress_time);
    progress_row.append(&progress_cancel);
    progress_outer.append(&progress_row);

    progress_window.set_child(Some(&progress_outer));
    progress_window.set_visible(false);
    {
        let sender = sender.clone();
        progress_cancel.connect_clicked(move |_| sender.input(Msg::CancelJob));
    }

    // The settings are written when the window goes away; the Quit
    // command closes the window, so both paths end up here.
    {
        let sender = sender.clone();
        root.connect_close_request(move |_| {
            sender.input(Msg::SaveConfig);
            gtk4::glib::Propagation::Proceed
        });
    }

    AppWidgets {
        left,
        right,
        archive_group,
        file_group,
        view_group,
        toolbar_separator,
        file_view_separator,
        toolbar,
        toolbar_buttons,
        actions,
        favorites: bars.favorites,
        favorites_rendered: String::new(),
        dates: bars.dates,
        date_group: bars.date_group,
        date_position: bars.date_position,
        date_utc: crate::file_item::timestamp_utc(),
        status,
        progress,
        progress_window,
        progress_op,
        progress_file,
        progress_bar,
        progress_time,
    }
}

fn build_panel(
    sender: &ComponentSender<AppModel>,
    side: Side,
    engine: Option<Engine>,
) -> PanelWidgets {
    let container = gtk::Box::new(gtk4::Orientation::Vertical, 0);

    // ---- path bar + history -------------------------------------------
    let header = gtk::Box::new(gtk4::Orientation::Horizontal, 4);
    header.set_margin_top(6);
    header.set_margin_bottom(4);
    header.set_margin_start(6);
    header.set_margin_end(6);

    let path_edit = gtk::Entry::new();
    path_edit.set_hexpand(true);
    path_edit.set_placeholder_text(Some(&t("Path")));

    let editing = std::rc::Rc::new(std::cell::Cell::new(false));
    let writing = std::rc::Rc::new(std::cell::Cell::new(false));

    let history_list = gtk::ListBox::new();
    history_list.set_selection_mode(gtk::SelectionMode::Single);

    let history_scroll = gtk::ScrolledWindow::new();
    history_scroll.set_child(Some(&history_list));
    history_scroll.set_min_content_width(420);
    history_scroll.set_max_content_height(360);
    history_scroll.set_propagate_natural_height(true);

    let history_popover = gtk::Popover::new();
    history_popover.set_child(Some(&history_scroll));
    history_popover.set_has_arrow(true);

    let history_button = gtk::MenuButton::new();
    {
        // The icon and its size are set like the up arrow's, so the two
        // buttons of the row read as one pair.
        let image = gtk::Image::from_icon_name("pan-down-symbolic");
        image.set_pixel_size(16);
        history_button.set_child(Some(&image));
    }
    history_button.set_popover(Some(&history_popover));
    history_button.set_tooltip_text(Some(&t("Folders History")));

    // The up arrow of the file managers: the parent directory is one
    // click away from the bar that shows where the panel is.
    let up_button = gtk::Button::new();
    {
        let image = gtk::Image::from_icon_name("go-up-symbolic");
        image.set_pixel_size(16);
        up_button.set_child(Some(&image));
    }
    up_button.set_tooltip_text(Some(&t("Up One Level")));
    {
        let sender = sender.clone();
        up_button.connect_clicked(move |_| sender.input(Msg::GoUp(side)));
    }

    // Both arrows are the same size, whatever the theme draws around
    // the menu button.
    for button in [
        up_button.clone().upcast::<gtk::Widget>(),
        history_button.clone().upcast::<gtk::Widget>(),
    ] {
        button.set_size_request(28, 28);
    }

    header.append(&up_button);
    header.append(&path_edit);
    header.append(&history_button);
    container.append(&header);

    // ---- file list -----------------------------------------------------
    let hit = RowHit::default();
    let store = gio::ListStore::new::<FileItem>();
    // The view sorts through its own sorter; the model below applies it.
    let sorting = gtk::SortListModel::new(Some(store.clone()), None::<gtk::Sorter>);
    let selection = gtk::MultiSelection::new(Some(sorting.clone()));
    let drag_origin = std::rc::Rc::new(std::cell::RefCell::new(None::<PathBuf>));
    let drag_password = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let drag = RowDrag {
        hit: hit.clone(),
        selection: selection.clone(),
        origin: drag_origin.clone(),
        password: drag_password.clone(),
        engine,
    };

    let view = gtk::ColumnView::new(Some(selection.clone()));
    view.set_hexpand(true);
    view.set_vexpand(true);

    let name_column = text_column(&t("Name"), 0.0, &drag, |item: &FileItem| {
        let mut name = item.name();
        if item.is_dir() && name != ".." {
            name.push('/');
        }
        name
    });
    name_column.set_sorter(Some(&column_sorter(0)));

    let size_column = text_column(&t("Size"), 1.0, &drag, |item: &FileItem| {
        if item.is_dir() {
            String::new()
        } else {
            format_size(item.size())
        }
    });
    size_column.set_sorter(Some(&column_sorter(3)));

    let extension_column = text_column(&t("Type"), 0.0, &drag, |item: &FileItem| item.kind());
    extension_column.set_sorter(Some(&column_sorter(1)));

    let time_column = text_column(&t("Modified"), 0.0, &drag, |item: &FileItem| {
        item.modified()
    });
    time_column.set_sorter(Some(&column_sorter(2)));
    // The last column reaches to the right edge of the list: a press
    // there is a press on a row, and a drag starts like anywhere else.
    time_column.set_expand(true);

    // A click on a header changes the view's sorter; the model keeps up
    // so the View menu can show the same sort.  GTK sets the column and
    // then the direction, so the state is read on idle: reading it while
    // GTK is halfway through would report the old direction and make
    // the model re-apply the wrong one.
    if let Some(sorter) = view.sorter().and_downcast::<gtk::ColumnViewSorter>() {
        let columns = [
            name_column.clone(),
            extension_column.clone(),
            time_column.clone(),
            size_column.clone(),
        ];
        for connect in [0usize, 1] {
            let sender = sender.clone();
            let columns = columns.clone();
            let for_idle = sorter.clone();
            let report = move || {
                let sender = sender.clone();
                let columns = columns.clone();
                let sorter = for_idle.clone();
                gtk4::glib::idle_add_local_once(move || {
                    let (key, ascending) = match sorter.primary_sort_column() {
                        Some(column) => {
                            let key = columns
                                .iter()
                                .position(|mine| *mine == column)
                                .map(|index| index as u8)
                                .unwrap_or(4);
                            (key, sorter.primary_sort_order() == gtk::SortType::Ascending)
                        }
                        None => (4, true),
                    };
                    sender.input(Msg::ColumnSorted(key, ascending));
                });
            };
            if connect == 0 {
                sorter.connect_primary_sort_column_notify(move |_| report());
            } else {
                sorter.connect_primary_sort_order_notify(move |_| report());
            }
        }
    }

    view.append_column(&name_column);
    view.append_column(&size_column);
    view.append_column(&extension_column);
    view.append_column(&time_column);
    sorting.set_sorter(view.sorter().as_ref());

    // The icon modes share the model and the selection with the list:
    // switching the view keeps what is selected.
    let grid = gtk::GridView::new(Some(selection.clone()), Some(grid_factory(false, &drag)));
    grid.set_min_columns(2);
    grid.set_max_columns(8);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&view));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);

    let grid_scroll = gtk::ScrolledWindow::new();
    grid_scroll.set_child(Some(&grid));
    grid_scroll.set_hexpand(true);
    grid_scroll.set_vexpand(true);

    let stack = gtk::Stack::new();
    stack.add_named(&scroll, Some("details"));
    stack.add_named(&grid_scroll, Some("icons"));
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    container.append(&stack);

    // The view switch of the file managers sits at the right end of the
    // status bar, one panel each: it switches this panel's view without
    // taking room from the list or covering the rows.
    let view_switch = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    view_switch.add_css_class("view-switch");
    view_switch.set_valign(gtk::Align::Center);

    let icon_widget = |icon: &str| -> gtk::Widget {
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(16);
        image.upcast()
    };
    let make_view_button = |child: gtk::Widget, tooltip: &str, mode: u8| {
        let button = gtk::ToggleButton::new();
        button.set_child(Some(&child));
        button.set_tooltip_text(Some(tooltip));
        button.add_css_class("flat");
        // A compact target that does not make the status bar taller.
        button.set_size_request(20, 20);
        // A press here changes the view, not where the keyboard works:
        // the arrows keep walking the list after the click.
        button.set_focus_on_click(false);
        let sender = sender.clone();
        button.connect_clicked(move |_| sender.input(Msg::PanelViewMode(side, mode)));
        button
    };
    // The list button draws its own icon: the theme icons square for it
    // have five lines (Yaru) or miss the staggered look, and four lines
    // read better at 16 pixels than a block of five.
    let list_icon = gtk::DrawingArea::new();
    list_icon.set_content_width(16);
    list_icon.set_content_height(16);
    list_icon.set_halign(gtk::Align::Center);
    list_icon.set_valign(gtk::Align::Center);
    list_icon.set_draw_func(|area, cr, _width, _height| {
        let color = area.color();
        cr.set_source_rgba(
            color.red() as f64,
            color.green() as f64,
            color.blue() as f64,
            color.alpha() as f64,
        );
        // Four thin left-aligned lines with tight spacing; the first
        // is a little shorter, the lengths vary.
        for (y, width) in [(3.0, 10.0), (6.0, 13.0), (9.0, 9.0), (12.0, 12.0)] {
            cr.rectangle(1.0, y, width, 1.0);
        }
        let _ = cr.fill();
    });
    let view_large = make_view_button(icon_widget("view-grid-symbolic"), &t("Large Icons"), 0);
    let view_small = make_view_button(icon_widget("view-app-grid-symbolic"), &t("Small Icons"), 1);
    let view_list = make_view_button(list_icon.upcast(), &t("List"), 2);
    let view_details = make_view_button(icon_widget("view-list-symbolic"), &t("Details"), 3);
    view_switch.append(&view_large);
    view_switch.append(&view_small);
    view_switch.append(&view_list);
    view_switch.append(&view_details);

    // ---- status bar (four fields, like 7zFM) ---------------------------
    let status_box = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    status_box.set_margin_start(8);
    status_box.set_margin_end(8);
    status_box.set_margin_top(3);
    status_box.set_margin_bottom(3);

    // The status fields take their natural width, but with an ellipsis
    // their minimum is small: a narrow panel shrinks the fields instead
    // of forcing the whole panel wider than its half of the window.
    let count = gtk::Label::new(None);
    count.set_xalign(0.0);
    count.set_ellipsize(pango::EllipsizeMode::End);

    let selected_size = gtk::Label::new(None);
    selected_size.set_xalign(0.0);
    selected_size.set_ellipsize(pango::EllipsizeMode::End);

    let item_size = gtk::Label::new(None);
    item_size.set_xalign(0.0);
    item_size.set_ellipsize(pango::EllipsizeMode::End);

    let item_time = gtk::Label::new(None);
    item_time.set_xalign(0.0);
    item_time.set_ellipsize(pango::EllipsizeMode::End);

    status_box.append(&count);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&selected_size);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&item_size);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&item_time);

    // Push the view switch to the right end, where the file managers
    // keep it.
    let spacer = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    status_box.append(&spacer);
    status_box.append(&view_switch);
    container.append(&status_box);

    // ---- signals -------------------------------------------------------
    {
        let sender = sender.clone();
        let editing = editing.clone();
        path_edit.connect_activate(move |entry| {
            editing.set(false);
            sender.input(Msg::NavigatePathBar(side, entry.text().to_string()));
        });
    }
    {
        // Any keystroke in the bar is user editing: the panel state must
        // not overwrite it until the edit ends.
        let editing = editing.clone();
        let writing = writing.clone();
        path_edit.connect_changed(move |_| {
            if !writing.get() {
                editing.set(true);
            }
        });
    }
    {
        // Clicking away ends the edit; the next panel update may write.
        let editing = editing.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| editing.set(false));
        path_edit.add_controller(focus);
    }
    {
        // Escape puts the current folder back in the bar.
        let sender = sender.clone();
        let editing = editing.clone();
        let view = view.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| match key {
            gtk4::gdk::Key::Escape => {
                editing.set(false);
                sender.input(Msg::Refresh(side));
                view.grab_focus();
                gtk4::glib::Propagation::Stop
            }
            _ => gtk4::glib::Propagation::Proceed,
        });
        path_edit.add_controller(keys);
    }
    {
        let sender = sender.clone();
        let button = history_button.clone();
        let editing = editing.clone();
        history_list.connect_row_activated(move |_, row| {
            if let Some(label) = row.child().and_downcast::<gtk::Label>() {
                editing.set(false);
                sender.input(Msg::NavigatePathBar(side, label.text().to_string()));
            }
            button.popdown();
        });
    }
    {
        // Double click opens a row.  The row is remembered as the
        // selection changes: the second press of a double click clears the
        // selection before the click is delivered.
        let current = std::rc::Rc::new(std::cell::RefCell::new(None::<(String, bool)>));
        {
            let current = current.clone();
            let sender = sender.clone();
            selection.connect_selection_changed(move |selection, _, _| {
                let mut names = Vec::new();
                // `current` remembers the row under the pointer for the
                // double click (the parent entry included), while the
                // model's focused row skips "..": Rename, Copy To and
                // Move To must never reach the folder above.
                let mut current_row: Option<(String, bool)> = None;
                let mut focused: Option<(String, bool)> = None;
                let bitset = selection.selection();
                // `init_first` returns the iterator and its first value.
                if let Some((mut iter, first)) = gtk4::BitsetIter::init_first(&bitset) {
                    for position in std::iter::once(first).chain(iter.by_ref()) {
                        if let Some(item) = selection.item(position).and_downcast::<FileItem>() {
                            if !item.is_parent() {
                                names.push(item.name());
                            }
                            if current_row.is_none() {
                                current_row = Some((item.name(), item.is_dir()));
                            }
                            if focused.is_none() && !item.is_parent() {
                                focused = Some((item.name(), item.is_dir()));
                            }
                        }
                    }
                }
                *current.borrow_mut() = current_row;
                sender.input(Msg::SelectionChanged(
                    side,
                    names,
                    focused.map(|(name, _)| name),
                ));
            });
        }

        {
            let sender = sender.clone();
            let store = store.clone();
            view.connect_activate(move |_, position| {
                if let Some(item) = store.item(position).and_downcast::<FileItem>() {
                    sender.input(Msg::ActivateRow(side, item.name(), item.is_dir()));
                }
            });
        }
        {
            // The icon views activate the same way the list does.
            let sender = sender.clone();
            let store = store.clone();
            grid.connect_activate(move |_, position| {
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
        // List keys.  They live on the list rather than in the application
        // accelerators so that typing in the path bar is never intercepted.
        for view in [
            view.clone().upcast::<gtk::Widget>(),
            grid.clone().upcast::<gtk::Widget>(),
        ] {
            let sender = sender.clone();
            let selection = selection.clone();
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, state| {
                handle_list_key(&sender, side, &selection, key, state)
            });
            view.add_controller(keys);
        }
    }
    // The theme has no hover state for the plain boxes and labels the
    // rows are made of, and `:hover` only reaches the widget right under
    // the pointer: the cell is found by its class from the pick here.
    for widget in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let hovered: std::rc::Rc<std::cell::RefCell<Option<gtk::Widget>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let motion = gtk::EventControllerMotion::new();
        {
            let hovered = hovered.clone();
            let area = widget.clone();
            motion.connect_motion(move |_, x, y| {
                let cell = area.pick(x, y, gtk::PickFlags::DEFAULT).and_then(|picked| {
                    if picked.has_css_class("file-cell") {
                        return Some(picked);
                    }
                    // The pick of a grid stops at the item wrapper; the
                    // cell is the child inside it.
                    if let Some(child) = picked.first_child() {
                        if child.has_css_class("file-cell") {
                            return Some(child);
                        }
                    }
                    let mut parent = picked.parent();
                    while let Some(candidate) = parent.clone() {
                        if candidate.has_css_class("file-cell") {
                            return Some(candidate);
                        }
                        parent = candidate.parent();
                    }
                    None
                });
                let mut held = hovered.borrow_mut();
                if held.as_ref() != cell.as_ref() {
                    if let Some(old) = held.as_ref() {
                        old.remove_css_class("hovered");
                    }
                    if let Some(found) = cell.as_ref() {
                        found.add_css_class("hovered");
                    }
                    *held = cell;
                }
            });
        }
        {
            let hovered = hovered.clone();
            motion.connect_leave(move |_| {
                if let Some(old) = hovered.borrow_mut().take() {
                    old.remove_css_class("hovered");
                }
            });
        }
        widget.add_controller(motion);
    }

    // ---- drag and drop ------------------------------------------------
    // Rows drag out as file references (see `remember_row`): real paths
    // double as `text/uri-list` for other programs, entries of an open
    // archive go to the other panel.  Files dropped onto the panel join
    // the folder or the archive it shows.
    for widget in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let drop = gtk::DropTarget::new(
            gtk4::gdk::FileList::static_type(),
            gtk4::gdk::DragAction::COPY,
        );
        // The rows of this program come first: a drag between the panels
        // keeps its meaning as rows, while a drag from another program
        // only offers files.
        drop.set_types(&[
            gtk::StringList::static_type(),
            gtk4::gdk::FileList::static_type(),
        ]);
        {
            let sender = sender.clone();
            drop.connect_drop(move |_, value, _, _| {
                let Some(items) = dropped_items(value) else {
                    return false;
                };
                sender.input(Msg::Dropped { side, items });
                true
            });
        }
        widget.add_controller(drop);
    }
    {
        // Track which panel the user is working in.
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        path_edit.add_controller(focus);
    }
    for view in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        view.add_controller(focus);
    }

    // ---- right-click menu -------------------------------------------
    // The entries act on the selection; a press on a row that is not
    // selected makes that row the selection first, the way the file
    // managers do.  The cells noted the row on the way up.
    // The popover hangs on the panel box, not on the list stack: a
    // popover parented to the GtkStack trips GTK's disposal into an
    // endless walk of the children - closing the window left the
    // process spinning at full CPU instead of exiting.
    let context = gtk::PopoverMenu::from_model(Some(&menu::context_menu(None, true)));
    context.set_parent(&container);
    {
        let sender = sender.clone();
        let hit = hit.clone();
        let selection = selection.clone();
        // A weak handle on purpose: the closure of a controller must
        // not hold the popover strongly - the window disposal then
        // walks in circles and the process spins after the close
        // instead of exiting.
        let context = context.downgrade();
        let for_rect = stack.clone();
        let for_parent = container.clone();
        let right = gtk::GestureClick::new();
        right.set_button(3);
        right.connect_pressed(move |_, _, x, y| {
            let Some(context) = context.upgrade() else {
                return;
            };
            sender.input(Msg::SetActive(side));
            // The quick verbs carry the name of the row the press landed
            // on, so they read like the shell extension's entries.
            let mut name = None;
            if let Some(position) = hit.get() {
                hit.set(None);
                if let Some(item) = selection.item(position).and_downcast::<FileItem>() {
                    if !item.is_parent() {
                        name = Some(item.name());
                    }
                }
                if !selection.is_selected(position) {
                    // A right-click on a row outside the selection acts
                    // on that row alone.
                    selection.unselect_all();
                    selection.select_item(position, false);
                }
            }
            // The quick verbs name a single row; with several selected
            // they act on all of them, so they keep the generic labels.
            let single = selection.selection().size() == 1;
            context.set_menu_model(Some(&menu::context_menu(name.as_deref(), single)));
            // The popover hangs on the panel box; the press point is in
            // the list below it.
            let (x, y) = for_rect
                .compute_point(&for_parent, &gtk4::graphene::Point::new(x as f32, y as f32))
                .map(|point| (point.x() as i32, point.y() as i32))
                .unwrap_or((x as i32, y as i32));
            context.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x, y, 0, 0)));
            context.popup();
        });
        stack.add_controller(right);
    }

    PanelWidgets {
        container,
        path_bar: header.clone(),
        path_edit,
        history_list,
        drag_origin,
        view,
        grid,
        stack,
        view_large,
        view_small,
        view_list,
        view_details,
        store,
        selection,
        name_column,
        extension_column,
        size_column,
        time_column,
        applied_sort: std::cell::Cell::new((u8::MAX, true)),
        applied_view: std::cell::Cell::new(u8::MAX),
        drag: drag.clone(),
        count,
        selected_size,
        item_size,
        item_time,
        editing,
        writing,
        shown: std::cell::Cell::new(u64::MAX),
    }
}

/// Opens one menu of the bar, the way Alt+its access key does.
fn popup_menu(menubar: &gtk::Box, index: usize) {
    let mut buttons = Vec::new();
    collect_menu_buttons(&menubar.clone().upcast::<gtk::Widget>(), &mut buttons);
    if let Some(button) = buttons.get(index) {
        button.popup();
    }
}

/// The menu buttons under a widget, in the order they stand.
fn collect_menu_buttons(widget: &gtk::Widget, buttons: &mut Vec<gtk::MenuButton>) {
    if let Some(button) = widget.downcast_ref::<gtk::MenuButton>() {
        buttons.push(button.clone());
        return;
    }
    let mut child = widget.first_child();
    while let Some(node) = child {
        collect_menu_buttons(&node, buttons);
        child = node.next_sibling();
    }
}

fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// The keys of the file list, as mapped in `PanelKey.cpp`.
/// The names of dropped files in the folder 7-Zip adds them from.  A
/// drop can carry files from several folders; those get a staging
/// folder of their own, since the engine takes names from one place.
fn stage_files(files: &[PathBuf]) -> Option<(PathBuf, Vec<String>)> {
    let parents: Vec<Option<&Path>> = files.iter().map(|path| path.parent()).collect();
    let names: Vec<String> = files
        .iter()
        .map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect::<Option<Vec<_>>>()?;
    if parents.windows(2).all(|pair| pair[0] == pair[1]) {
        let working = parents.first().and_then(|parent| *parent)?.to_path_buf();
        return Some((working, names));
    }
    let staging = std::env::temp_dir().join(format!("zipbox-{}-add", std::process::id()));
    let _ = std::fs::create_dir_all(&staging);
    ops::copy_items(files, &staging).ok()?;
    Some((staging, names))
}

/// Where the unpacked copies of dragged archive entries live.
fn drag_staging_root() -> PathBuf {
    std::env::temp_dir().join("zipbox-drag")
}

/// Removes the temporary files and folders zipbox leaves in the system
/// temp directory: view extracts, add staging, drag staging, split /
/// combine work and downloaded updates.  Returns the status message.
fn delete_temporary_files() -> Result<String, zs_engine::EngineError> {
    let root = std::env::temp_dir();
    let entries = std::fs::read_dir(&root)
        .map_err(|error| zs_engine::EngineError::Other(error.to_string()))?;
    let mut count = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("zipbox-") && !name.starts_with("zs-ops-") {
            continue;
        }
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path).is_ok()
        } else {
            std::fs::remove_file(&path).is_ok()
        };
        if removed {
            count += 1;
        }
    }
    Ok(tr_format("Deleted %1 item(s)", &[&count.to_string()]))
}

/// Removes staged drags that a run which ended abruptly left behind.
fn clean_stale_drags() {
    let Ok(entries) = std::fs::read_dir(drag_staging_root()) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|when| now.duration_since(when).ok())
            .map(|age| age.as_secs() > 24 * 60 * 60)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Unpacks `entries` of `archive` into a fresh temporary folder and
/// returns the shared state behind the drag: a folder stands for
/// everything below it, so a file is not sent twice.  The unpacking
/// runs on a worker thread while the drag travels; the drop waits for
/// the copies only once it has landed (see [`crate::drag`]).  The
/// folder goes away after some time.
fn stage_entries(
    engine: &Engine,
    archive: &Path,
    entries: &[String],
    password: &str,
) -> Option<std::sync::Arc<crate::drag::Staging>> {
    let mut safe: Vec<&String> = entries
        .iter()
        .filter(|entry| {
            !entry.is_empty()
                && Path::new(entry).components().all(|part| {
                    matches!(
                        part,
                        std::path::Component::Normal(_) | std::path::Component::CurDir
                    )
                })
        })
        .collect();
    if safe.is_empty() {
        return None;
    }
    safe.sort();

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    let staging = drag_staging_root().join(format!("{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&staging).ok()?;

    // The names decide the result before anything is unpacked: an entry
    // inside a dragged folder is not sent a second time on its own.
    let mut tops: Vec<PathBuf> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for entry in safe {
        if kept
            .iter()
            .any(|parent| entry.starts_with(&format!("{parent}/")))
        {
            continue;
        }
        kept.push(entry.to_string());
        tops.push(staging.join(entry));
    }

    let mut request = ExtractRequest::new(archive, &staging);
    request.items = kept;
    request.restore_paths = true;
    request.overwrite = OverwriteMode::Overwrite;
    request.password = password.to_string();
    let engine = engine.clone();
    let result = std::sync::Arc::new(crate::drag::Staging::default());
    let settled = result.clone();
    std::thread::spawn(move || {
        let done = engine
            .extract(&request, &mut |_| {}, &Default::default())
            .is_ok();
        // Only the copies that are really there: a dragged folder is
        // one entry covering everything below it.
        settled.finish(if done {
            tops.into_iter().filter(|path| path.exists()).collect()
        } else {
            Vec::new()
        });
    });

    // The drop and the copy the file manager makes after it take a
    // while: leave the files in place for some time, then clean up.
    let expired = staging;
    gtk4::glib::timeout_add_seconds_local(600, move || {
        let _ = std::fs::remove_dir_all(&expired);
        gtk4::glib::ControlFlow::Break
    });
    Some(result)
}

/// The rows under a drag, as file references.  Real paths double as
/// `text/uri-list` for other programs.  Entries of an open archive are
/// unpacked into a temporary folder first, so the file manager receives
/// real files and copies - that is, extracts - them to the drop target.
fn drag_payload(
    selection: &gtk::MultiSelection,
    origin: &Option<PathBuf>,
    fallback: Option<u32>,
    engine: Option<&Engine>,
    password: &str,
) -> Option<gtk4::gdk::ContentProvider> {
    let bitset = selection.selection();
    let mut positions: Vec<u32> = Vec::new();
    if let Some((mut iter, first)) = gtk::BitsetIter::init_first(&bitset) {
        positions.push(first);
        positions.extend(iter.by_ref());
    }
    // The press that starts a drag does not always select the row
    // before the drag source asks for the payload; the row it landed on
    // stands in for the selection then.
    if positions.is_empty() {
        positions.extend(fallback);
    }
    let mut files: Vec<gio::File> = Vec::new();
    let mut encoded: Vec<String> = Vec::new();
    let mut entries: Vec<String> = Vec::new();
    for position in positions {
        let Some(item) = selection.item(position).and_downcast::<FileItem>() else {
            continue;
        };
        if item.is_parent() {
            continue;
        }
        let path = item.full_path();
        match origin {
            Some(archive) => {
                encoded.push(format!("archive\n{}\n{path}", archive.display()));
                entries.push(path);
            }
            None => {
                encoded.push(format!("file\n{path}"));
                files.push(gio::File::for_path(&path));
            }
        }
    }
    if encoded.is_empty() {
        return None;
    }
    let strings: Vec<&str> = encoded.iter().map(String::as_str).collect();
    let internal =
        gtk4::gdk::ContentProvider::for_value(&gtk::StringList::new(&strings).to_value());
    // The rows of this program come first: a drag between the panels
    // keeps its meaning as archive entries, the file references are
    // for the other programs.
    match origin {
        Some(archive) => {
            // An archive entry has no file of its own: the copies are
            // unpacked while the drag travels and handed over when the
            // drop asks for them.
            let external = match engine {
                Some(engine) => stage_entries(engine, archive, &entries, password)
                    .map(crate::drag::UriProvider::new),
                None => None,
            };
            match external {
                Some(external) => Some(gtk4::gdk::ContentProvider::new_union(&[
                    internal,
                    external.upcast(),
                ])),
                None => Some(internal),
            }
        }
        None => {
            if files.is_empty() {
                return Some(internal);
            }
            let external = gtk4::gdk::ContentProvider::for_value(
                &gtk4::gdk::FileList::from_array(&files).to_value(),
            );
            Some(gtk4::gdk::ContentProvider::new_union(&[internal, external]))
        }
    }
}

/// The rows behind a drop: real files from outside or from the folder
/// panel, entries of an open archive from the other panel.
fn dropped_items(value: &gtk4::glib::Value) -> Option<Vec<DropItem>> {
    // The rows of this program first: a drag between the panels keeps
    // its meaning as rows, files from another program are just files.
    if let Ok(list) = value.get::<gtk::StringList>() {
        let mut items = Vec::new();
        for index in 0..list.n_items() {
            let text = list.string(index)?;
            let mut parts = text.splitn(3, '\n');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("file"), Some(path), None) => items.push(DropItem::File(PathBuf::from(path))),
                (Some("archive"), Some(archive), Some(entry)) => items.push(DropItem::Entry {
                    archive: PathBuf::from(archive),
                    entry: entry.to_string(),
                }),
                _ => {}
            }
        }
        return Some(items);
    }
    if let Ok(list) = value.get::<gtk4::gdk::FileList>() {
        let mut items = Vec::new();
        for file in list.files() {
            if let Some(path) = file.path() {
                items.push(DropItem::File(path));
            }
        }
        return Some(items);
    }
    None
}

/// Whether Shift is held right now.
///
/// A toolbar click reaches the model as an action activation, which has
/// no event of its own, so the modifier is read from the keyboard device
/// that delivered the click.
fn shift_held() -> bool {
    gtk4::gdk::Display::default()
        .and_then(|display| display.default_seat())
        .and_then(|seat| seat.keyboard())
        .map(|keyboard| {
            keyboard
                .modifier_state()
                .contains(gtk4::gdk::ModifierType::SHIFT_MASK)
        })
        .unwrap_or(false)
}

fn handle_list_key(
    sender: &ComponentSender<AppModel>,
    side: Side,
    selection: &gtk::MultiSelection,
    key: gtk4::gdk::Key,
    state: gtk4::gdk::ModifierType,
) -> gtk4::glib::Propagation {
    use gtk4::gdk::{Key, ModifierType};
    use gtk4::glib::Propagation;

    let control = state.contains(ModifierType::CONTROL_MASK);
    let shift = state.contains(ModifierType::SHIFT_MASK);
    let alt = state.contains(ModifierType::ALT_MASK);

    if control && !alt && !shift && matches!(key, Key::a | Key::A) {
        selection.select_all();
        return Propagation::Stop;
    }
    if control && !alt && matches!(key, Key::Page_Down) {
        sender.input(Msg::Command(Command::OpenInside));
        return Propagation::Stop;
    }
    if control && !alt && matches!(key, Key::Page_Up) {
        sender.input(Msg::GoUp(side));
        return Propagation::Stop;
    }
    if control
        || (alt
            && !matches!(
                key,
                Key::Up
                    | Key::Left
                    | Key::Right
                    | Key::Return
                    | Key::KP_Enter
                    | Key::KP_Add
                    | Key::KP_Subtract
            ))
    {
        return Propagation::Proceed;
    }

    let message = match key {
        // Enter is not here: the list activates its cursor row on Enter
        // on its own (the same signal as a double click), and handling it
        // too made the two compete.
        Key::BackSpace => Msg::GoUp(side),
        Key::backslash => Msg::Command(Command::OpenRoot),
        Key::Tab => Msg::FocusList(other(side)),
        Key::Delete if shift => Msg::DeleteSelected(true),
        Key::Delete => Msg::DeleteSelected(false),
        Key::F2 => Msg::Command(Command::Rename),
        Key::F3 => Msg::Command(Command::View),
        Key::F4 if shift => Msg::Command(Command::CreateFile),
        Key::F4 => Msg::Command(Command::Edit),
        Key::F5 => Msg::Command(Command::CopyTo),
        Key::F6 => Msg::Command(Command::MoveTo),
        Key::F7 => Msg::Command(Command::CreateFolder),
        Key::Return | Key::KP_Enter if alt => Msg::Command(Command::Properties),
        // The number pad selection keys of 7zFM.
        Key::KP_Add if shift => Msg::SelectOp(SelectOp::All),
        Key::KP_Add if alt => Msg::SelectOp(SelectOp::ByType(true)),
        Key::KP_Add => Msg::Command(Command::SelectMask),
        Key::KP_Subtract if shift => Msg::SelectOp(SelectOp::None),
        Key::KP_Subtract if alt => Msg::SelectOp(SelectOp::ByType(false)),
        Key::KP_Subtract => Msg::Command(Command::DeselectMask),
        Key::KP_Multiply => Msg::SelectOp(SelectOp::Invert),
        Key::Up if alt => Msg::Command(Command::SyncSameFolder),
        Key::Left | Key::Right if alt => Msg::Command(Command::SyncSubFolder),
        _ => return Propagation::Proceed,
    };
    sender.input(message);
    Propagation::Stop
}

/// The Create Folder prompt (7zFM opens it with "New Folder" filled in).
fn show_create_folder_dialog(
    parent: &gtk::ApplicationWindow,
    default_name: &str,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Create Folder"))
        .default_width(380)
        .build();

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let label = gtk::Label::new(Some(&t("Folder name:")));
    label.set_xalign(0.0);
    outer.append(&label);

    let entry = gtk::Entry::new();
    entry.set_text(default_name);
    entry.set_hexpand(true);
    entry.set_activates_default(true);
    outer.append(&entry);

    let buttons = gtk::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk::Button::with_label(&t("Cancel"));
    let ok = gtk::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let entry = entry.clone();
        ok.connect_clicked(move |_| {
            let name = entry.text().to_string();
            if !name.trim().is_empty() {
                sender.input(Msg::CreateFolder(name));
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    {
        let closer = dialog.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk4::gdk::Key::Escape {
                closer.close();
                gtk4::glib::Propagation::Stop
            } else {
                gtk4::glib::Propagation::Proceed
            }
        });
        dialog.add_controller(keys);
    }

    entry.select_region(0, -1);
    entry.grab_focus();
    dialog.present();
}

/// A column that renders one property of the row as text.
fn text_column(
    title: &str,
    xalign: f32,
    drag: &RowDrag,
    text: impl Fn(&FileItem) -> String + 'static,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    {
        let drag = drag.clone();
        factory.connect_setup(move |_, item| {
            let label = gtk::Label::new(None);
            label.set_xalign(xalign);
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_hexpand(true);
            // The label inside a box that fills the cell: an empty cell
            // has no words to grab, and a drag of the row must start
            // anywhere in the row.
            let cell = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
            cell.set_hexpand(true);
            cell.set_vexpand(true);
            cell.add_css_class("file-cell");
            cell.append(&label);
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(&cell));
                remember_row(item, &cell, &drag);
            }
        });
    }
    let text = std::rc::Rc::new(text);
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(cell)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let Some(label) = cell.first_child().and_downcast::<gtk::Label>() else {
            return;
        };
        label.set_text(&text(&entry));
        // A name cut short by the column is still readable on hover.
        label.set_tooltip_text(Some(&entry.name()));
        cell.set_tooltip_text(Some(&entry.name()));
    });
    gtk::ColumnViewColumn::new(Some(title), Some(factory))
}

// ---------------------------------------------------------------------------
// favorites
// ---------------------------------------------------------------------------

/// The ten Favorites slots live in one file of ten lines, the way 7zFM
/// keeps them in `Favorites` under its own settings directory.
fn bookmarks_path() -> PathBuf {
    crate::config::config_base()
        .join("zipbox")
        .join("favorites")
}

/// The old home of the Favorites file; read when the new one is not
/// there yet, so an upgrade keeps the slots.
fn legacy_bookmarks_path() -> PathBuf {
    crate::config::config_base()
        .join("7zipshell")
        .join("favorites")
}

fn load_bookmarks() -> Vec<Option<String>> {
    let mut slots: Vec<Option<String>> = vec![None; 10];
    let current = bookmarks_path();
    let path = if current.exists() {
        current
    } else {
        legacy_bookmarks_path()
    };
    if let Ok(text) = std::fs::read_to_string(path) {
        for (slot, line) in text.lines().take(10).enumerate() {
            let line = line.trim();
            if !line.is_empty() {
                slots[slot] = Some(line.to_string());
            }
        }
    }
    slots
}

fn save_bookmarks(slots: &[Option<String>]) {
    let path = bookmarks_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text: String = slots
        .iter()
        .map(|slot| format!("{}\n", slot.clone().unwrap_or_default()))
        .collect();
    let _ = std::fs::write(path, text);
}

/// The start of a file as text for the viewer.  The Windows viewer also
/// has a hex mode; this one shows text only, and says so when the file
/// was cut short.
fn preview_text(bytes: &[u8]) -> String {
    const LIMIT: usize = 256 * 1024;
    let slice = &bytes[..bytes.len().min(LIMIT)];
    let mut text = String::from_utf8_lossy(slice).into_owned();
    if bytes.len() > LIMIT {
        text.push_str(&tr_format(
            "\n\n[%1]",
            &[&t(
                "the file is larger than the preview; only the first part is shown",
            )],
        ));
    }
    text
}

/// `mm:ss` for the progress window.
fn clock_text(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str) -> LocalEntry {
        LocalEntry {
            name: name.to_string(),
            path: PathBuf::from(name),
            size: 0,
            is_dir: false,
            is_parent: false,
            kind: String::new(),
            modified_raw: 0,
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn batch_progress_counts_every_archive() {
        // Two thirds of the batch left: the first archive alone must not
        // reach 100%.
        let batch = BatchProgress {
            total: 300,
            done: 0,
            current: 100,
        };
        assert_eq!(batch.overall(0), 0);
        assert_eq!(batch.overall(50), 16);
        assert_eq!(batch.overall(99), 33);

        let batch = BatchProgress {
            total: 300,
            done: 100,
            current: 100,
        };
        assert_eq!(batch.overall(0), 33);
        assert_eq!(batch.overall(100), 66);

        let batch = BatchProgress {
            total: 300,
            done: 200,
            current: 100,
        };
        assert_eq!(batch.overall(100), 100);
    }

    #[test]
    fn batch_progress_is_clamped() {
        let unknown = BatchProgress::default();
        assert_eq!(unknown.overall(-5), 0);
        assert_eq!(unknown.overall(150), 100);
        let odd = BatchProgress {
            total: 50,
            done: 0,
            current: 100,
        };
        assert_eq!(odd.overall(100), 100);
    }

    #[test]
    fn refresh_keeps_the_rows_that_are_still_there() {
        let mut panel = Panel {
            rows: vec![row("a"), row("b")],
            selected: names(&["a", "gone"]),
            ..Panel::default()
        };
        select_after_listing(&mut panel, true, None);
        assert_eq!(panel.selected, names(&["a"]));
    }

    #[test]
    fn moving_to_another_folder_drops_the_selection() {
        let mut panel = Panel {
            rows: vec![row("a")],
            selected: names(&["a"]),
            focused: Some("a".to_string()),
            ..Panel::default()
        };
        select_after_listing(&mut panel, false, None);
        assert!(panel.selected.is_empty());
        assert_eq!(panel.focused, None);
    }

    #[test]
    fn extraction_selects_the_rows_it_added() {
        let mut panel = Panel {
            rows: vec![row("old"), row("src1"), row("src2")],
            selected: names(&["old"]),
            ..Panel::default()
        };
        let before = ["old".to_string()].into_iter().collect();
        select_after_listing(&mut panel, true, Some(SelectRows::Added(before)));
        assert_eq!(panel.selected, names(&["src1", "src2"]));
    }

    #[test]
    fn compression_selects_the_archive_it_wrote() {
        let mut panel = Panel {
            rows: vec![row("loose.txt"), row("loose.7z")],
            selected: names(&["loose.txt"]),
            ..Panel::default()
        };
        select_after_listing(
            &mut panel,
            true,
            Some(SelectRows::Names(vec![PathBuf::from("loose.7z")])),
        );
        assert_eq!(panel.selected, names(&["loose.7z"]));
    }
}
