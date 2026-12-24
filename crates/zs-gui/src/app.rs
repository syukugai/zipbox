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
use zs_engine::{ArchiveEntry, ArchiveSource, Node};

use crate::dialogs;
use crate::file_item::{format_size, natural_cmp, FileItem};
use crate::i18n::{format as tr_format, t};
use crate::jobs::{self, JobResult, LocalEntry, Side};
use crate::menu::{self, Command};
use crate::ops;
use crate::password::{PasswordRequest, PasswordResponse};

mod commands;
mod view;

use commands::open_editor;

pub(crate) use view::relaunch;
use view::{add_archive_chunk, is_archive_name, show_password_dialog};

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
    side: Side,
    sender: ComponentSender<AppModel>,
}

/// What a dragged row was dropped onto: nothing special (the panel's
/// current folder or open archive), a folder row, or an archive file row.
#[derive(Debug, Clone)]
pub enum DropOnto {
    Folder(String),
    Archive(PathBuf),
}

/// What a drop should do: copy, move, or ask Copy here / Move here
/// (a right-button drag inside the program).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropMode {
    Copy,
    Move,
    Ask,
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

/// One file opened with F4 from inside an archive.
struct EditWatch {
    archive: PathBuf,
    entry: String,
    temp_dir: PathBuf,
    password: String,
    /// Kept alive so the monitor keeps reporting.
    #[allow(dead_code)]
    monitor: gio::FileMonitor,
    writing: bool,
    dirty: bool,
}

/// A local copy or move, before and while it runs.  The conflict check
/// and the dialog work on the same description.
#[derive(Debug, Clone)]
struct LocalOp {
    moving: bool,
    paths: Vec<PathBuf>,
    target: PathBuf,
    changed: Vec<PathBuf>,
    verb: String,
    status: String,
    /// Cut-and-paste drops the clipboard only once the move starts,
    /// not when the user cancels the conflict dialog.
    clear_clipboard: bool,
    /// Archive entries dropped together with files wait for the copy.
    extract_after: Option<Vec<(PathBuf, Vec<String>)>>,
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
    /// A local copy or move waiting for the conflict check or dialog,
    /// and staying set while the job runs so a combined drop knows to
    /// extract its archive entries next.
    Local {
        op: LocalOp,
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
    /// A nested archive waiting for the password of one of its levels.
    Nested {
        side: Side,
        request: zs_engine::NestedRequest,
        step: usize,
    },
    /// The inner archive is materialized; its listing needs a password.
    NestedList {
        side: Side,
        path: PathBuf,
        label: String,
        request: ListRequest,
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
    /// What the path bar shows when `archive` is a cache file of a nested
    /// archive: `outer.7z/inner.zip`.
    archive_label: Option<String>,
    /// The top archive of a nested chain, and the entries that lead to
    /// the file in `archive`.
    nested_root: Option<PathBuf>,
    nested: Vec<zs_engine::NestedStep>,
    /// The password of the innermost archive; the outer chain uses
    /// `password` instead.
    nested_password: String,
    selected: Vec<String>,
    focused: Option<String>,
    rows: Vec<LocalEntry>,
    /// Direct-child names already added from the streaming archive
    /// listing, with their row index, so a folder synthesized by a
    /// nested path merges with the archive's own directory entry.
    archive_seen: std::collections::HashMap<String, usize>,
    /// Bumped whenever `rows` is replaced, so the view can tell whether
    /// it has to rebuild its store: rebuilding moves the cursor back to
    /// the first row.
    version: u64,
    /// Rows appended since the last view update, for the streaming list.
    appended: std::cell::Cell<usize>,
    /// The listing that is running and the folder it walks: a change
    /// folds into it instead of starting a second walk of the tree.
    listing: Option<zs_engine::job::CancelToken>,
    listing_folder: Option<PathBuf>,
    /// A change came while the listing was running: list again after it.
    stale: bool,
    /// Whether this panel shows its hidden files - the switch at the
    /// bottom of the panel speaks for this panel.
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

    /// True when the archive was opened from inside another archive.
    fn is_nested(&self) -> bool {
        !self.nested.is_empty()
    }

    /// The full entry path inside the archive of the row with this name.
    fn archive_entry_path(&self, name: &str) -> Option<String> {
        self.rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.path.display().to_string())
    }

    /// The full entry paths of the selected rows, for the engine.
    fn archive_entry_paths(&self, names: &[String]) -> Vec<String> {
        names
            .iter()
            .filter_map(|name| self.archive_entry_path(name))
            .collect()
    }

    fn path_text(&self) -> String {
        match &self.archive {
            Some(archive) => {
                let base = self
                    .archive_label
                    .clone()
                    .unwrap_or_else(|| archive.display().to_string());
                if self.inner.is_empty() {
                    base
                } else {
                    format!("{base}/{}", self.inner)
                }
            }
            None => self.folder.display().to_string(),
        }
    }

    /// The VFS node this panel shows, with the archive's settings.
    fn node(&self, work_dir: Option<PathBuf>) -> Node {
        match &self.archive {
            Some(archive) => {
                let mut source = ArchiveSource::new(archive);
                source.password = if self.is_nested() {
                    self.nested_password.clone()
                } else {
                    self.password.clone()
                };
                source.work_dir = work_dir;
                let path = self
                    .inner
                    .split('/')
                    .filter(|part| !part.is_empty())
                    .map(str::to_string);
                Node::in_archive(source, path)
            }
            None => Node::local(&self.folder),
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
    /// Open this exact file, skipping volume detection: the user chose
    /// it in the missing-volume dialog.
    OpenExactArchive(Side, PathBuf),
    /// An archive entry that is itself an archive: extract it to the
    /// cache, then show it.
    OpenNested {
        side: Side,
        entry: String,
    },
    /// Leave one nested archive level.
    NestedUp(Side),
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
    /// The hidden-files switch at the bottom of one panel.
    PanelShowHidden(Side, bool),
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
    /// File ▸ CRC SHA: hash the selected local files.
    Crc {
        method: String,
    },
    /// File ▸ Open Outside: hand a local file or folder to the desktop.
    OpenOutside,
    /// Edit ▸ Copy (cut = false) or Cut (cut = true).
    ClipCopy {
        cut: bool,
    },
    /// Edit ▸ Paste: into the panel's folder, or into the named folder
    /// row from the context menu.
    ClipPaste {
        into: Option<String>,
    },
    /// File ▸ Comment: show the comment of the focused archive entry.
    ShowComment,
    /// Pause or resume the running engine process.
    PauseJob,
    /// The editor of an F4 file wrote something.
    EditSaved,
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
    /// Options ▸ Settings: forget the recent archives list.
    ClearRecentArchives,
    /// Rows dropped onto a panel; `onto` names the folder or archive
    /// row the pointer landed on, if any.
    Dropped {
        side: Side,
        items: Vec<DropItem>,
        onto: Option<DropOnto>,
        /// Copy by default, move with Shift, or ask after a right drag.
        mode: DropMode,
    },
    /// The right-drag Copy here / Move here dialog was answered.
    DropChoice {
        moving: bool,
    },
    /// The conflict dialog was accepted: what to do with each existing
    /// target of a local copy or move.
    LocalPlan {
        actions: Vec<(String, jobs::ConflictAction)>,
    },
    /// The local conflict dialog was closed without an answer.
    LocalCancelled,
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
    /// The small hidden-files switch at the bottom of the panel.
    hidden_toggle: gtk::ToggleButton,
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
    /// Context-menu Paste into the folder row under the pointer: the
    /// action takes the row name as its string parameter.
    paste_into_action: gio::SimpleAction,
    /// The Favorites slot section and the paths it was last filled with.
    favorites: gio::Menu,
    favorites_rendered: String,
    /// File > Recent Archives submenu and its section.
    recent: gio::Menu,
    recent_section: gio::Menu,
    recent_rendered: String,
    recent_visible: bool,
    /// The "Add folder to Favorites as" section, hidden inside archives.
    favorites_add: gio::Menu,
    favorites_add_visible: bool,
    favorites_button: gtk::MenuButton,
    /// The CRC SHA section, hidden when no local file can be hashed.
    crc_section: gio::Menu,
    crc_visible: bool,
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
    progress_log: gtk::TextView,
    progress_log_text: String,
    progress_queue: gtk::Label,
    progress_pause: gtk::Button,
    /// True while the running operation still owns the progress window.
    progress_active: std::rc::Rc<std::cell::Cell<bool>>,
    progress_timer_armed: std::cell::Cell<bool>,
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
    /// Bytes per second of the running job, from its percentage and the
    /// input size the job reported.
    speed: crate::speed::SpeedMeter,
    /// The files the running job has named, for the progress window's log.
    progress_files: Vec<String>,
    /// Operations waiting for the running one to finish.
    queued: std::collections::VecDeque<Msg>,
    /// True while a password dialog is open; the queue must wait for it.
    password_open: bool,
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
    /// The last row activation, to ignore the second click of a double
    /// click after the view has already moved.
    last_activate: Option<(std::time::Instant, Side, String)>,
    /// Edit ▸ Cut/Copy/Paste: real files or archive entries.
    clipboard: Option<(Vec<DropItem>, bool)>,
    /// The archive entry currently open in an editor with F4.
    edit_watch: Option<EditWatch>,
    /// Upper bound of the nested-archive cache, in MiB.
    nested_cache_mb: u64,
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
    /// Recently opened archives, newest first (at most ten).
    recent: Vec<String>,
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
        let (node, nested, label) = {
            let panel = self.panel(side);
            (
                panel
                    .archive
                    .as_ref()
                    .map(|_| panel.node(self.work_dir_path())),
                panel.is_nested(),
                panel.path_text(),
            )
        };
        if let Some(node) = node {
            let Some(engine) = self.engine.clone() else {
                self.set_status(t("7-Zip engine not found"));
                return;
            };
            let Some(request) = node.list_request() else {
                return;
            };
            let archive = node
                .archive_path()
                .expect("an archive node has an archive")
                .to_path_buf();
            self.pending = if nested {
                Pending::NestedList {
                    side,
                    path: archive.clone(),
                    label,
                    request: request.clone(),
                }
            } else {
                Pending::List {
                    side,
                    path: archive.clone(),
                    request: request.clone(),
                }
            };
            {
                let panel = self.panel_mut(side);
                panel.rows.clear();
                panel.archive_seen.clear();
                panel.version += 1;
                panel.appended.set(0);
            }
            let token = jobs::list_archive(notifier(sender), side, engine, request, archive);
            self.panel_mut(side).listing = Some(token);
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
        self.speed.reset();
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
        self.speed.reset();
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
        self.speed.reset();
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

    /// Starts the next waiting operation, unless one is running or a
    /// password prompt is up.
    ///
    /// The prompt blocks the queue on purpose: the next job may need the
    /// same password, and starting it would replace the dialog.  Every
    /// path that closes the prompt without starting a job (Cancel, the
    /// window close button) has to call this, or the queue stalls for
    /// good.
    fn drain_queue(&mut self, sender: &ComponentSender<Self>) {
        if self.password_open || self.cancel.is_some() {
            return;
        }
        if let Some(next) = self.queued.pop_front() {
            sender.input(next);
        }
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

    /// Moves an opened archive to the front of File > Recent Archives
    /// and writes the list to disk.
    fn remember_recent(&mut self, path: &Path) {
        let text = path.display().to_string();
        if text.is_empty() {
            return;
        }
        self.recent.retain(|entry| entry != &text);
        self.recent.insert(0, text);
        self.recent.truncate(10);
        save_recent(&self.recent);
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
            nested_cache_mb: self.nested_cache_mb,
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
                // The row names are relative to the folder on screen;
                // the engine wants full entry paths inside the archive.
                let items = panel.archive_entry_paths(&names);
                let password = panel.password.clone();
                let work_dir = self.work_dir_path();
                let delete_work_dir = work_dir.clone();
                self.cancel = Some(jobs::spawn(notifier(sender), move |progress, cancel| {
                    let request = zs_engine::ExtractRequest {
                        archive: archive.clone(),
                        items: items.clone(),
                        output_dir: target.clone(),
                        overwrite: zs_engine::OverwriteMode::AutoRenameExtracting,
                        restore_paths: true,
                        password: password.clone(),
                        work_dir: work_dir.clone(),
                        ..Default::default()
                    };
                    if let Err(error) =
                        engine.extract(&request, &mut |update| progress(update.clone()), cancel)
                    {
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
                            items: items.clone(),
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
                            &[&items.len().to_string(), &target.display().to_string()],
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
                let status = if moving {
                    t("Moving...")
                } else {
                    t("Copying...")
                };
                self.begin_local_op(
                    LocalOp {
                        moving,
                        paths,
                        target,
                        changed,
                        verb,
                        status,
                        clear_clipboard: false,
                        extract_after: None,
                    },
                    sender,
                );
            }
        }
    }

    /// Starts the conflict check of a local copy or move; the answer
    /// either starts the job or opens the conflict dialog.
    fn begin_local_op(&mut self, op: LocalOp, sender: &ComponentSender<Self>) {
        self.progress = None;
        self.progress_files.clear();
        self.started = None;
        self.speed.reset();
        let paths = op.paths.clone();
        let target = op.target.clone();
        self.pending = Pending::Local { op };
        self.cancel = Some(jobs::check_local_conflicts(notifier(sender), paths, target));
        self.set_status(t("Checking the target folder..."));
    }

    /// Starts a local copy or move with the answers of the conflict
    /// dialog (empty means nothing existed in the way).
    fn launch_local_op(
        &mut self,
        op: LocalOp,
        actions: Vec<(String, jobs::ConflictAction)>,
        sender: &ComponentSender<Self>,
    ) {
        if op.clear_clipboard {
            self.clipboard = None;
        }
        let plan = ops::ConflictPlan::from_answers(&actions);
        let run = op.clone();
        self.pending = Pending::Local { op };
        self.progress = None;
        self.progress_files.clear();
        self.started = None;
        self.speed.reset();
        let LocalOp {
            moving,
            paths,
            target,
            changed,
            verb,
            status,
            ..
        } = run;
        self.cancel = Some(jobs::local_with_progress(
            notifier(sender),
            &verb,
            changed,
            move |emit, cancel| {
                if moving {
                    ops::move_items_with_plan(&paths, &target, cancel, &plan, emit)
                } else {
                    ops::copy_items_with_plan(&paths, &target, cancel, &plan, emit)
                }
            },
        ));
        self.set_status(status);
    }

    /// Extracts archive entries dropped on a folder, using the password
    /// of the archive panel they came from.
    fn extract_dropped_entries(
        &mut self,
        entries: Vec<(PathBuf, Vec<String>)>,
        folder: PathBuf,
        sender: &ComponentSender<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            self.set_status(t("7-Zip engine not found"));
            return;
        };
        let work_dir = self.work_dir_path();
        let queue = entries
            .into_iter()
            .map(|(archive, list)| {
                let mut request = zs_engine::ExtractRequest::new(&archive, &folder);
                request.items = list;
                request.restore_paths = true;
                request.overwrite = zs_engine::OverwriteMode::Overwrite;
                request.work_dir = work_dir.clone();
                request.password = if self.left.archive.as_deref() == Some(archive.as_path()) {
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
        self.extract_next_in_batch(queue, engine, sender);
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
                let entry = panel
                    .archive_entry_path(&name)
                    .unwrap_or_else(|| name.clone());
                rows.push((t("Path"), format!("{}/{}", archive.display(), entry)));
                if let Some(row) = panel.rows.iter().find(|row| row.name == name) {
                    rows.push((t("Type"), row.kind.clone()));
                    rows.push((t("Size"), format_size(row.size)));
                    rows.push((
                        t("Modified"),
                        crate::file_item::format_timestamp(row.modified_raw),
                    ));
                    if !row.method.is_empty() {
                        rows.push((t("Method:"), row.method.clone()));
                    }
                    if !row.crc.is_empty() {
                        rows.push((t("CRC:"), row.crc.clone()));
                    }
                    rows.push((
                        t("Encrypted"),
                        if row.encrypted { t("Yes") } else { t("No") },
                    ));
                    if !row.comment.is_empty() {
                        rows.push((t("Comment"), row.comment.clone()));
                    }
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
        // A folder/archive listing is not the operation whose Cancel
        // button is showing: it must not clear the token of a compression
        // or extraction that is still running in the background.
        let finished = !matches!(
            result,
            JobResult::Progress { .. }
                | JobResult::Total { .. }
                | JobResult::Folder { .. }
                | JobResult::ArchiveChunk { .. }
                | JobResult::ArchiveDone { .. }
                | JobResult::LocalChecked { .. }
        );
        // A handler may start the next phase of the same operation (the
        // target-folder check hands over to the extraction, a test batch
        // hands over to its next archive).  That new run has its own
        // token; clearing it here would disable Cancel and let a queued
        // task start next to the running one.
        let before = self.cancel.clone();
        self.handle_inner(result, sender, root);
        let replaced = match (&before, &self.cancel) {
            (Some(before), Some(after)) => !before.same_job(after),
            _ => false,
        };
        // A batch of archives is one operation: while the next archive
        // starts, the bar and the clock stay instead of disappearing
        // and jumping back to 0%.
        if finished && !replaced && self.extract_batch.is_none() {
            self.progress = None;
            self.progress_files.clear();
            self.started = None;
            self.cancel = None;
            self.speed.reset();
            if matches!(self.pending, Pending::Local { .. }) {
                self.pending = Pending::Nothing;
            }
            self.drain_queue(sender);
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

            JobResult::ArchiveChunk {
                side,
                path,
                entries,
            } => {
                let show_hidden = self.panel(side).show_hidden;
                let panel = self.panel_mut(side);
                let expected = panel.archive.as_ref() == Some(&path)
                    || (panel.archive.is_none()
                        && panel.folder == path.parent().unwrap_or(Path::new("")));
                if !expected {
                    return;
                }
                if panel.listed.as_deref() != Some(path.as_path()) {
                    panel.rows.clear();
                    panel.archive_seen.clear();
                    panel.version += 1;
                    panel.listed = Some(path.clone());
                    panel.archive = Some(path.clone());
                }
                let inner = panel.inner.clone();
                let added = add_archive_chunk(
                    &mut panel.rows,
                    &mut panel.archive_seen,
                    entries,
                    &inner,
                    show_hidden,
                );
                panel.appended.set(panel.appended.get() + added);
            }

            JobResult::ArchiveDone { side, path, count } => {
                let same = self.panel(side).listed.as_deref() == Some(path.as_path());
                let panel = self.panel_mut(side);
                panel.listing = None;
                panel.listed = Some(path.clone());
                panel.archive = Some(path.clone());
                panel.archive_seen.clear();
                jobs::sort_entries(&mut panel.rows);
                panel.version += 1;
                panel.appended.set(0);
                select_after_listing(panel, same, None);
                let _ = count;
                self.set_status(tr_format("Opened %1", &[&path.display().to_string()]));
            }

            JobResult::EditReady {
                archive,
                entry,
                temp_dir,
                temp_file,
                password,
            } => match open_editor(&self.editor, &temp_file) {
                Ok(()) => {
                    let file = gio::File::for_path(&temp_file);
                    match file.monitor_file(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
                    {
                        Ok(monitor) => {
                            let sender = sender.clone();
                            monitor.connect_changed(move |_, _, _, event| {
                                if matches!(
                                    event,
                                    gio::FileMonitorEvent::Changed
                                        | gio::FileMonitorEvent::ChangesDoneHint
                                        | gio::FileMonitorEvent::Created
                                ) {
                                    sender.input(Msg::EditSaved);
                                }
                            });
                            self.edit_watch = Some(EditWatch {
                                archive,
                                entry,
                                temp_dir,
                                password,
                                monitor,
                                writing: false,
                                dirty: false,
                            });
                            self.set_status(t("Editing..."));
                        }
                        Err(error) => self.set_status(error.to_string()),
                    }
                }
                Err(error) => self.set_status(error),
            },

            JobResult::Edited { archive } => {
                let dirty = if let Some(watch) = &mut self.edit_watch {
                    watch.writing = false;
                    watch.dirty
                } else {
                    false
                };
                self.set_status(t("Archive updated"));
                self.refresh_changed(&[archive], None, sender);
                if dirty {
                    sender.input(Msg::EditSaved);
                }
            }

            JobResult::NestedPassword {
                side,
                request,
                step,
                entry,
            } => {
                self.set_status(t("Password required"));
                self.pending = Pending::Nested {
                    side,
                    request,
                    step,
                };
                show_password_dialog(root, PasswordRequest::Nested { entry }, sender.clone());
            }

            JobResult::Hashed { method, text } => {
                dialogs::show_viewer(root, &t("CRC SHA"), &text);
                self.set_status(tr_format("%1 checksums ready.", &[&method]));
            }

            JobResult::NestedReady {
                side,
                file,
                label,
                root,
                steps,
                password,
            } => {
                let panel = self.panel_mut(side);
                panel.archive = Some(file);
                panel.archive_label = Some(label);
                panel.nested_root = Some(root);
                panel.nested = steps;
                panel.password = password;
                panel.nested_password.clear();
                panel.inner.clear();
                panel.listed = None;
                self.reload(side, sender);
            }

            JobResult::LocalChecked { conflicts } => {
                let Pending::Local { op } = std::mem::replace(&mut self.pending, Pending::Nothing)
                else {
                    return;
                };
                if self
                    .cancel
                    .as_ref()
                    .is_none_or(|token| token.is_cancelled())
                {
                    self.cancel = None;
                    self.set_status(t("Cancelled"));
                    self.drain_queue(sender);
                    return;
                }
                if conflicts.is_empty() {
                    self.launch_local_op(op, Vec::new(), sender);
                    return;
                }
                self.pending = Pending::Local { op };
                dialogs::show_local_conflict_dialog(root, conflicts, sender.clone());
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

            JobResult::Moved {
                target,
                sources,
                count,
            } => {
                self.pending = Pending::Nothing;
                let moved = count.to_string();
                self.set_status(tr_format("Moved %1 item(s).", &[&moved]));
                // Both sides change: the target gained the entries and
                // every source lost them.
                let mut changed = crate::jobs::archive_changed(&target);
                for source in &sources {
                    changed.extend(crate::jobs::archive_changed(source));
                }
                self.refresh_changed(&changed, Some(Reveal::Names(vec![target.clone()])), sender);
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
                if let Pending::Local { op } =
                    std::mem::replace(&mut self.pending, Pending::Nothing)
                {
                    if let Some(entries) = op.extract_after {
                        self.extract_dropped_entries(entries, op.target, sender);
                    }
                }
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

            JobResult::Total { bytes } => {
                self.speed.set_total(Some(bytes));
            }

            JobResult::Progress { percent, file } => {
                // The rate follows the archive 7-Zip is reading; the bar
                // follows the whole batch, so the percentage is scaled
                // after sampling the rate.
                self.speed.sample(percent, std::time::Instant::now());
                let percent = match &self.extract_batch {
                    Some(batch) => batch.overall(percent),
                    None => percent,
                };
                let speed = self
                    .speed
                    .rate()
                    .map(crate::file_item::format_speed)
                    .unwrap_or_default();
                if speed.is_empty() {
                    self.set_status(format!("{percent}%  {file}"));
                } else {
                    self.set_status(format!("{percent}%  {speed}  {file}"));
                }
                if self.started.is_none() {
                    self.started = Some(std::time::Instant::now());
                }
                if !file.is_empty() && self.progress_files.last() != Some(&file) {
                    self.progress_files.push(file.clone());
                    if self.progress_files.len() > 200 {
                        self.progress_files.remove(0);
                    }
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
                if context.starts_with("cannot update") {
                    if let Some(watch) = &mut self.edit_watch {
                        watch.writing = false;
                    }
                }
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
                    self.password_open = true;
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
                        Pending::NestedList {
                            side,
                            path,
                            label,
                            request,
                        } => {
                            self.pending = Pending::NestedList {
                                side,
                                path: path.clone(),
                                label: label.clone(),
                                request: request.clone(),
                            };
                            PasswordRequest::Nested { entry: label }
                        }
                        Pending::Nested {
                            side,
                            request,
                            step,
                        } => {
                            let entry = request
                                .steps
                                .get(step)
                                .map(|level| level.entry.clone())
                                .unwrap_or_default();
                            self.pending = Pending::Nested {
                                side,
                                request: request.clone(),
                                step,
                            };
                            PasswordRequest::Nested { entry }
                        }
                        Pending::Local { op } => {
                            self.pending = Pending::Local { op };
                            return;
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
                    let mut message = tr_format("%1: %2", &[&context, &error.summary()]);
                    let sandbox_hint = sandbox_permission_hint(&context);
                    if let Some(hint) = &sandbox_hint {
                        message.push_str("\n\n");
                        message.push_str(hint);
                    }
                    self.set_status(&message);
                    if sandbox_hint.is_some() && !extraction {
                        dialogs::show_error_dialog(root, &message);
                    }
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
    widgets
        .paste_into_action
        .set_enabled(model.command_enabled(Command::ClipPaste));
}

impl AppModel {
    fn command_enabled(&self, command: Command) -> bool {
        match command {
            Command::Bookmark(slot) => self
                .bookmarks
                .get(slot as usize)
                .and_then(|bookmark| bookmark.as_deref())
                .is_some_and(|path| Path::new(path).exists()),
            Command::Recent(slot) => self
                .recent
                .get(slot as usize)
                .is_some_and(|path| Path::new(path).exists()),
            _ => {
                let clipboard_has_items = self
                    .clipboard
                    .as_ref()
                    .is_some_and(|(items, _)| !items.is_empty());
                panel_command_enabled(
                    self.active(),
                    command,
                    clipboard_has_items,
                    !self.history.is_empty(),
                    self.engine.is_some(),
                )
            }
        }
    }
}

/// What the active panel can do right now.  The menus hide entries whose
/// action is disabled, so an entry that would do nothing is never shown.
fn panel_command_enabled(
    panel: &Panel,
    command: Command,
    clipboard_has_items: bool,
    history_has_entries: bool,
    engine_available: bool,
) -> bool {
    // The focused row, looked up in the real entries: the ".." row is
    // a navigation shortcut, not a file, and may never be renamed,
    // copied or moved.
    let focused = panel
        .focused
        .as_deref()
        .and_then(|name| panel.rows.iter().find(|row| row.name == name));
    let selected_rows: Vec<&LocalEntry> = panel
        .rows
        .iter()
        .filter(|row| panel.selected.iter().any(|name| name == &row.name))
        .collect();
    let has_selection = !selected_rows.is_empty();
    // Exactly one selected entry, and a file: Split / Combine / Link.
    let single_file = selected_rows.len() == 1 && !selected_rows[0].is_dir;
    let selected_archive = selected_rows
        .iter()
        .any(|row| !row.is_dir && is_archive_name(&row.name));
    match command {
        Command::Open => has_selection,
        Command::OpenInside => {
            !panel.is_archive()
                && focused.is_some_and(|row| !row.is_dir && is_archive_name(&row.name))
        }
        Command::OpenOutside => !panel.is_archive() && focused.is_some(),
        Command::Comment => focused.is_some_and(|row| !row.comment.is_empty()),
        Command::Add | Command::AddSevenZip | Command::AddZip => {
            !panel.is_archive() && has_selection
        }
        Command::Extract | Command::ExtractHere | Command::ExtractToName | Command::Test => {
            panel.is_archive() || selected_archive
        }
        Command::Delete => !panel.is_nested() && has_selection,
        Command::Rename => !panel.is_nested() && focused.is_some(),
        Command::Properties => focused.is_some(),
        // A directory has nothing to show in the viewer or the editor.
        Command::View => focused.is_some_and(|row| !row.is_dir),
        Command::Edit => !panel.is_nested() && focused.is_some_and(|row| !row.is_dir),
        Command::CopyTo | Command::MoveTo => has_selection || focused.is_some(),
        Command::Split | Command::Combine => !panel.is_archive() && single_file,
        Command::CreateFolder => !panel.is_nested(),
        Command::CreateFile => !panel.is_archive(),
        Command::Link => !panel.is_archive() && single_file,
        Command::ClipCopy | Command::ClipCut => !panel.is_nested() && has_selection,
        Command::ClipPaste => clipboard_has_items && !panel.is_nested(),
        Command::SelectAll | Command::Invert | Command::SelectMask => !panel.rows.is_empty(),
        Command::SelectNone | Command::DeselectMask => has_selection,
        Command::SelectByType | Command::DeselectByType => focused.is_some(),
        Command::OpenRoot => panel.is_archive() || panel.folder.as_path() != Path::new("/"),
        Command::History => history_has_entries,
        Command::Benchmark => engine_available,
        // A slot stores a filesystem path; an archive's inner path
        // would not be usable again.
        Command::SetBookmark(_) => !panel.is_archive(),
        Command::Up => panel.archive.is_some() || panel.folder.parent().is_some(),
        Command::Crc(_) => {
            !panel.is_archive()
                && panel.rows.iter().any(|row| {
                    !row.is_dir
                        && row.name != ".."
                        && (panel.focused.as_deref() == Some(row.name.as_str())
                            || panel.selected.iter().any(|name| name == &row.name))
                })
        }
        _ => true,
    }
}

fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// Turns a permission failure inside the snap sandbox into a message
/// with the command or interface that fixes it.
fn sandbox_permission_hint(context: &str) -> Option<String> {
    std::env::var_os("SNAP")?;
    let path = context.strip_prefix("cannot read ")?;
    let path = Path::new(path.trim());
    let denied = std::fs::read_dir(path)
        .err()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
    if !denied {
        return None;
    }
    let text = path.to_string_lossy();
    let external = text == "/media"
        || text == "/mnt"
        || text == "/run/media"
        || text.starts_with("/media/")
        || text.starts_with("/mnt/")
        || text.starts_with("/run/media/");
    if external {
        Some(t(
            "Snap sandbox cannot read this path. Connect external drives with: sudo snap connect zipbox:removable-media",
        ))
    } else {
        Some(t(
            "The snap sandbox only allows your home folder and connected external drives.",
        ))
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
/// F4 leaves the extracted file in the system temporary folder.  A run
/// that ended before the editor closed leaves the folder behind; remove
/// the ones older than a day, like the drag staging folders.
fn clean_stale_edits() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("zipbox-edit-") {
            continue;
        }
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

/// The Open... dialog: pick an archive or folder for the active panel.
fn show_open_archive_dialog(
    parent: &gtk::ApplicationWindow,
    side: Side,
    sender: ComponentSender<AppModel>,
) {
    let chooser = gtk::FileDialog::new();
    chooser.set_title(&t("Open..."));
    chooser.set_modal(true);
    chooser.open(
        Some(parent),
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    sender.input(Msg::OpenArchive(side, path));
                }
            }
        },
    );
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

/// Recently opened archives: one path per line, newest first.
fn recent_path() -> PathBuf {
    crate::config::config_base().join("zipbox").join("recent")
}

fn load_recent() -> Vec<String> {
    let mut paths = Vec::new();
    if let Ok(text) = std::fs::read_to_string(recent_path()) {
        for line in text.lines().take(10) {
            let line = line.trim();
            if !line.is_empty() {
                paths.push(line.to_string());
            }
        }
    }
    paths
}

fn save_recent(paths: &[String]) {
    let path = recent_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut text = String::new();
    for path in paths.iter().take(10) {
        text.push_str(path);
        text.push('\n');
    }
    let _ = std::fs::write(path, text);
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
            method: String::new(),
            crc: String::new(),
            encrypted: false,
            comment: String::new(),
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

    #[test]
    fn menu_commands_hide_when_nothing_is_selected() {
        let panel = Panel {
            folder: PathBuf::from("/tmp"),
            rows: vec![row("a.txt"), row("archive.7z")],
            ..Panel::default()
        };
        for command in [
            Command::Open,
            Command::OpenInside,
            Command::OpenOutside,
            Command::Comment,
            Command::View,
            Command::Edit,
            Command::Rename,
            Command::Properties,
            Command::CopyTo,
            Command::MoveTo,
            Command::Delete,
            Command::Add,
            Command::AddSevenZip,
            Command::AddZip,
            Command::Extract,
            Command::ExtractHere,
            Command::ExtractToName,
            Command::Test,
            Command::Split,
            Command::Combine,
            Command::Link,
            Command::ClipCopy,
            Command::ClipCut,
            Command::SelectNone,
            Command::DeselectMask,
            Command::SelectByType,
            Command::DeselectByType,
            Command::Crc("SHA256"),
        ] {
            assert!(
                !panel_command_enabled(&panel, command, false, false, false),
                "{} should be hidden without a selection",
                command.name()
            );
        }
        assert!(!panel_command_enabled(
            &panel,
            Command::ClipPaste,
            false,
            false,
            false
        ));
        // These work on the folder even with no selection.
        for command in [
            Command::OpenDialog,
            Command::CreateFolder,
            Command::CreateFile,
            Command::SelectAll,
            Command::Invert,
            Command::SelectMask,
            Command::Up,
            Command::Refresh,
        ] {
            assert!(
                panel_command_enabled(&panel, command, false, false, false),
                "{} should remain available",
                command.name()
            );
        }
    }

    #[test]
    fn menu_commands_follow_the_focused_entry_kind() {
        let mut archive_row = row("bundle.7z");
        let mut selected = Panel {
            folder: PathBuf::from("/tmp"),
            rows: vec![archive_row.clone(), row("a.txt")],
            selected: names(&["bundle.7z"]),
            focused: Some("bundle.7z".to_string()),
            ..Panel::default()
        };
        assert!(panel_command_enabled(
            &selected,
            Command::OpenInside,
            false,
            false,
            true
        ));
        assert!(panel_command_enabled(
            &selected,
            Command::OpenOutside,
            false,
            false,
            true
        ));
        assert!(panel_command_enabled(
            &selected,
            Command::Extract,
            false,
            false,
            true
        ));
        assert!(!panel_command_enabled(
            &selected,
            Command::Comment,
            false,
            false,
            true
        ));

        archive_row.comment = "release notes".to_string();
        selected.rows[0] = archive_row;
        assert!(panel_command_enabled(
            &selected,
            Command::Comment,
            false,
            false,
            true
        ));

        let text = Panel {
            folder: PathBuf::from("/tmp"),
            rows: vec![row("a.txt")],
            selected: names(&["a.txt"]),
            focused: Some("a.txt".to_string()),
            ..Panel::default()
        };
        assert!(!panel_command_enabled(
            &text,
            Command::OpenInside,
            false,
            false,
            true
        ));
        assert!(!panel_command_enabled(
            &text,
            Command::Extract,
            false,
            false,
            true
        ));
        assert!(panel_command_enabled(
            &text,
            Command::OpenOutside,
            false,
            false,
            true
        ));
        assert!(panel_command_enabled(
            &text,
            Command::Split,
            false,
            false,
            true
        ));
    }

    #[test]
    fn archive_and_empty_panels_hide_unavailable_commands() {
        let archive = Panel {
            folder: PathBuf::from("/tmp"),
            archive: Some(PathBuf::from("/tmp/a.7z")),
            rows: vec![row("inside.txt")],
            ..Panel::default()
        };
        assert!(panel_command_enabled(
            &archive,
            Command::Extract,
            false,
            false,
            true
        ));
        assert!(panel_command_enabled(
            &archive,
            Command::Test,
            false,
            false,
            true
        ));
        assert!(!panel_command_enabled(
            &archive,
            Command::OpenOutside,
            false,
            false,
            true
        ));
        assert!(!panel_command_enabled(
            &archive,
            Command::CreateFile,
            false,
            false,
            true
        ));
        assert!(!panel_command_enabled(
            &archive,
            Command::Add,
            false,
            false,
            true
        ));

        let empty = Panel {
            folder: PathBuf::from("/tmp"),
            ..Panel::default()
        };
        for command in [
            Command::SelectAll,
            Command::Invert,
            Command::SelectMask,
            Command::SelectNone,
            Command::DeselectMask,
        ] {
            assert!(
                !panel_command_enabled(&empty, command, false, false, false),
                "{} should be hidden in an empty folder",
                command.name()
            );
        }
    }
}
