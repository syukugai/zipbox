//! The menu bar, the commands behind it, and the keyboard map.
//!
//! The tree follows `resource.rc` of the Windows 7-Zip File Manager item for
//! item (see `docs/7ZIP-FM-SPEC.md`).  Every entry is a `win.<name>` action,
//! so the same action drives the menu, the toolbar and the shortcut; that is
//! how 7zFM works too, where a menu ID is handled by one `WM_COMMAND` case.

use gtk4::gio;
use gtk4::gio::prelude::*;
use gtk4::glib::variant::ToVariant;

use crate::i18n::t;

/// One command of the File Manager.  `Copy` so it can sit in a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    // File
    OpenDialog,
    Open,
    OpenInside,
    OpenInsideOne,
    OpenInsideParser,
    OpenOutside,
    View,
    Edit,
    Rename,
    CopyTo,
    MoveTo,
    Delete,
    Split,
    Combine,
    Properties,
    Comment,
    Crc(&'static str),
    Diff,
    CreateFolder,
    CreateFile,
    Link,
    AltStreams,
    Quit,
    // Edit
    ClipCopy,
    ClipCut,
    ClipPaste,
    SelectAll,
    SelectNone,
    Invert,
    SelectMask,
    DeselectMask,
    SelectByType,
    DeselectByType,
    // View
    ViewMode(u8),
    Sort(u8),
    Flat,
    ShowHidden,
    TwoPanels,
    Timestamp(u8),
    TimestampUtc,
    ToolbarArchive,
    ToolbarStandard,
    ToolbarLarge,
    ToolbarButtonsText,
    OpenRoot,
    Up,
    History,
    PathBar,
    Refresh,
    AutoRefresh,
    // Favorites
    Bookmark(u8),
    SetBookmark(u8),
    // File > Recent Archives (slots 0..9, newest first)
    Recent(u8),
    // Tools
    Options,
    Benchmark,
    TempDir,
    // Help
    Help,
    CheckUpdates,
    Feedback,
    About,
    // Toolbar buttons (7zFM has no menu entries for these).
    Add,
    Extract,
    Test,
    // The quick verbs of the Windows shell extension: no dialog, the
    // name comes from the selection.
    AddSevenZip,
    AddZip,
    ExtractHere,
    ExtractToName,
    // Not from the Windows menu, kept out of it.
    SyncSameFolder,
    SyncSubFolder,
    FocusPath(bool),
    FocusList(bool),
    FocusActivePath,
    Theme,
}

impl Command {
    /// False while the command is still a placeholder: its menu entry and
    /// toolbar button are shown but greyed out, like a 7zFM item whose
    /// condition is not met.  Turn these on as the phase lands.
    pub fn implemented(self) -> bool {
        matches!(
            self,
            Command::OpenDialog
                | Command::Open
                | Command::OpenInside
                | Command::OpenOutside
                | Command::ClipCopy
                | Command::ClipCut
                | Command::ClipPaste
                | Command::Comment
                | Command::Crc(_)
                | Command::Up
                | Command::PathBar
                | Command::Refresh
                | Command::OpenRoot
                | Command::CreateFolder
                | Command::CreateFile
                | Command::Rename
                | Command::CopyTo
                | Command::MoveTo
                | Command::Delete
                | Command::Split
                | Command::Combine
                | Command::Properties
                | Command::View
                | Command::Edit
                | Command::Link
                | Command::Sort(_)
                | Command::ViewMode(_)
                | Command::Flat
                | Command::ShowHidden
                | Command::AutoRefresh
                | Command::Timestamp(_)
                | Command::TimestampUtc
                | Command::SelectAll
                | Command::SelectNone
                | Command::Invert
                | Command::SelectMask
                | Command::DeselectMask
                | Command::SelectByType
                | Command::DeselectByType
                | Command::Options
                | Command::TwoPanels
                | Command::ToolbarArchive
                | Command::ToolbarStandard
                | Command::ToolbarLarge
                | Command::ToolbarButtonsText
                | Command::Quit
                | Command::Help
                | Command::CheckUpdates
                | Command::Feedback
                | Command::About
                | Command::Add
                | Command::Extract
                | Command::Test
                | Command::AddSevenZip
                | Command::AddZip
                | Command::ExtractHere
                | Command::ExtractToName
                | Command::SyncSameFolder
                | Command::SyncSubFolder
                | Command::Bookmark(_)
                | Command::SetBookmark(_)
                | Command::Recent(_)
                | Command::Theme
                | Command::FocusPath(_)
                | Command::FocusList(_)
                | Command::FocusActivePath
                | Command::History
                | Command::Benchmark
                | Command::TempDir
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Command::OpenDialog => "open-dialog",
            Command::Open => "open",
            Command::OpenInside => "open-inside",
            Command::OpenInsideOne => "open-inside-one",
            Command::OpenInsideParser => "open-inside-parser",
            Command::OpenOutside => "open-outside",
            Command::View => "view",
            Command::Edit => "edit",
            Command::Rename => "rename",
            Command::CopyTo => "copy-to",
            Command::MoveTo => "move-to",
            Command::Delete => "delete",
            Command::Split => "split",
            Command::Combine => "combine",
            Command::Properties => "properties",
            Command::Comment => "comment",
            Command::Crc("CRC32") => "crc32",
            Command::Crc("CRC64") => "crc64",
            Command::Crc("XXH64") => "xxh64",
            Command::Crc("MD5") => "md5",
            Command::Crc("SHA1") => "sha1",
            Command::Crc("SHA256") => "sha256",
            Command::Crc("SHA384") => "sha384",
            Command::Crc("SHA512") => "sha512",
            Command::Crc("SHA3-256") => "sha3-256",
            Command::Crc("BLAKE2sp") => "blake2sp",
            Command::Crc(_) => "crc-all",
            Command::Diff => "diff",
            Command::CreateFolder => "new-folder",
            Command::CreateFile => "new-file",
            Command::Link => "link",
            Command::AltStreams => "alt-streams",
            Command::Quit => "quit",
            Command::ClipCopy => "clip-copy",
            Command::ClipCut => "clip-cut",
            Command::ClipPaste => "clip-paste",
            Command::SelectAll => "select-all",
            Command::SelectNone => "select-none",
            Command::Invert => "invert",
            Command::SelectMask => "select",
            Command::DeselectMask => "deselect",
            Command::SelectByType => "select-type",
            Command::DeselectByType => "deselect-type",
            Command::ViewMode(0) => "view-large",
            Command::ViewMode(1) => "view-small",
            Command::ViewMode(2) => "view-list",
            Command::ViewMode(_) => "view-details",
            Command::Sort(0) => "sort-name",
            Command::Sort(1) => "sort-type",
            Command::Sort(2) => "sort-date",
            Command::Sort(3) => "sort-size",
            Command::Sort(_) => "sort-none",
            Command::Timestamp(0) => "time-0",
            Command::Timestamp(1) => "time-1",
            Command::Timestamp(2) => "time-2",
            Command::Timestamp(3) => "time-3",
            Command::Timestamp(_) => "time-4",
            Command::TimestampUtc => "time-utc",
            Command::Flat => "flat",
            Command::ShowHidden => "show-hidden",
            Command::TwoPanels => "two-panels",
            Command::ToolbarArchive => "toolbar-archive",
            Command::ToolbarStandard => "toolbar-standard",
            Command::ToolbarLarge => "toolbar-large",
            Command::ToolbarButtonsText => "toolbar-text",
            Command::OpenRoot => "open-root",
            Command::Up => "up",
            Command::History => "history",
            Command::PathBar => "path-bar",
            Command::Refresh => "refresh",
            Command::AutoRefresh => "auto-refresh",
            Command::Bookmark(0) => "bookmark-0",
            Command::Bookmark(1) => "bookmark-1",
            Command::Bookmark(2) => "bookmark-2",
            Command::Bookmark(3) => "bookmark-3",
            Command::Bookmark(4) => "bookmark-4",
            Command::Bookmark(5) => "bookmark-5",
            Command::Bookmark(6) => "bookmark-6",
            Command::Bookmark(7) => "bookmark-7",
            Command::Bookmark(8) => "bookmark-8",
            Command::Bookmark(_) => "bookmark-9",
            Command::Recent(0) => "recent-0",
            Command::Recent(1) => "recent-1",
            Command::Recent(2) => "recent-2",
            Command::Recent(3) => "recent-3",
            Command::Recent(4) => "recent-4",
            Command::Recent(5) => "recent-5",
            Command::Recent(6) => "recent-6",
            Command::Recent(7) => "recent-7",
            Command::Recent(8) => "recent-8",
            Command::Recent(_) => "recent-9",
            Command::SetBookmark(0) => "set-bookmark-0",
            Command::SetBookmark(1) => "set-bookmark-1",
            Command::SetBookmark(2) => "set-bookmark-2",
            Command::SetBookmark(3) => "set-bookmark-3",
            Command::SetBookmark(4) => "set-bookmark-4",
            Command::SetBookmark(5) => "set-bookmark-5",
            Command::SetBookmark(6) => "set-bookmark-6",
            Command::SetBookmark(7) => "set-bookmark-7",
            Command::SetBookmark(8) => "set-bookmark-8",
            Command::SetBookmark(_) => "set-bookmark-9",
            Command::Options => "options",
            Command::Benchmark => "benchmark",
            Command::TempDir => "temp-dir",
            Command::Help => "help",
            Command::CheckUpdates => "check-updates",
            Command::Feedback => "feedback",
            Command::About => "about",
            Command::Add => "add",
            Command::Extract => "extract",
            Command::Test => "test",
            Command::AddSevenZip => "add-7z",
            Command::AddZip => "add-zip",
            Command::ExtractHere => "extract-here",
            Command::ExtractToName => "extract-to-name",
            Command::SyncSameFolder => "sync-same",
            Command::SyncSubFolder => "sync-sub",
            Command::FocusPath(true) => "focus-left",
            Command::FocusPath(false) => "focus-right",
            Command::FocusActivePath => "focus-active",
            Command::FocusList(true) => "list-left",
            Command::FocusList(false) => "list-right",
            Command::Theme => "theme",
        }
    }

    pub fn from_name(name: &str) -> Option<Command> {
        ACTIONS
            .iter()
            .chain(KEY_ACTIONS.iter())
            .find(|(entry, _)| *entry == name)
            .map(|(_, command)| *command)
    }
}

/// Everything the window offers as an action, in the Windows 7zFM order.
/// The command behind an action name.
pub fn command_of(action: &str) -> Command {
    ACTIONS
        .iter()
        .find(|(name, _)| *name == action)
        .map(|(_, command)| *command)
        .expect("every toolbar action has a command")
}

pub const ACTIONS: &[(&str, Command)] = &[
    ("open-dialog", Command::OpenDialog),
    ("open", Command::Open),
    ("open-inside", Command::OpenInside),
    ("open-inside-one", Command::OpenInsideOne),
    ("open-inside-parser", Command::OpenInsideParser),
    ("open-outside", Command::OpenOutside),
    ("view", Command::View),
    ("edit", Command::Edit),
    ("rename", Command::Rename),
    ("copy-to", Command::CopyTo),
    ("move-to", Command::MoveTo),
    ("delete", Command::Delete),
    ("split", Command::Split),
    ("combine", Command::Combine),
    ("properties", Command::Properties),
    ("clip-copy", Command::ClipCopy),
    ("clip-cut", Command::ClipCut),
    ("clip-paste", Command::ClipPaste),
    ("comment", Command::Comment),
    ("crc32", Command::Crc("CRC32")),
    ("crc64", Command::Crc("CRC64")),
    ("xxh64", Command::Crc("XXH64")),
    ("md5", Command::Crc("MD5")),
    ("sha1", Command::Crc("SHA1")),
    ("sha256", Command::Crc("SHA256")),
    ("sha384", Command::Crc("SHA384")),
    ("sha512", Command::Crc("SHA512")),
    ("sha3-256", Command::Crc("SHA3-256")),
    ("blake2sp", Command::Crc("BLAKE2sp")),
    ("crc-all", Command::Crc("*")),
    ("diff", Command::Diff),
    ("new-folder", Command::CreateFolder),
    ("new-file", Command::CreateFile),
    ("link", Command::Link),
    ("alt-streams", Command::AltStreams),
    ("quit", Command::Quit),
    ("select-all", Command::SelectAll),
    ("select-none", Command::SelectNone),
    ("invert", Command::Invert),
    ("select", Command::SelectMask),
    ("deselect", Command::DeselectMask),
    ("select-type", Command::SelectByType),
    ("deselect-type", Command::DeselectByType),
    ("view-large", Command::ViewMode(0)),
    ("view-small", Command::ViewMode(1)),
    ("view-list", Command::ViewMode(2)),
    ("view-details", Command::ViewMode(3)),
    ("sort-name", Command::Sort(0)),
    ("sort-type", Command::Sort(1)),
    ("sort-date", Command::Sort(2)),
    ("sort-size", Command::Sort(3)),
    ("sort-none", Command::Sort(4)),
    ("time-0", Command::Timestamp(0)),
    ("time-1", Command::Timestamp(1)),
    ("time-2", Command::Timestamp(2)),
    ("time-3", Command::Timestamp(3)),
    ("time-4", Command::Timestamp(4)),
    ("time-utc", Command::TimestampUtc),
    ("flat", Command::Flat),
    ("show-hidden", Command::ShowHidden),
    ("two-panels", Command::TwoPanels),
    ("toolbar-archive", Command::ToolbarArchive),
    ("toolbar-standard", Command::ToolbarStandard),
    ("toolbar-large", Command::ToolbarLarge),
    ("toolbar-text", Command::ToolbarButtonsText),
    ("open-root", Command::OpenRoot),
    ("up", Command::Up),
    ("history", Command::History),
    ("path-bar", Command::PathBar),
    ("refresh", Command::Refresh),
    ("auto-refresh", Command::AutoRefresh),
    ("options", Command::Options),
    ("benchmark", Command::Benchmark),
    ("temp-dir", Command::TempDir),
    ("help", Command::Help),
    ("check-updates", Command::CheckUpdates),
    ("feedback", Command::Feedback),
    ("about", Command::About),
    ("bookmark-0", Command::Bookmark(0)),
    ("bookmark-1", Command::Bookmark(1)),
    ("bookmark-2", Command::Bookmark(2)),
    ("bookmark-3", Command::Bookmark(3)),
    ("bookmark-4", Command::Bookmark(4)),
    ("bookmark-5", Command::Bookmark(5)),
    ("bookmark-6", Command::Bookmark(6)),
    ("bookmark-7", Command::Bookmark(7)),
    ("bookmark-8", Command::Bookmark(8)),
    ("bookmark-9", Command::Bookmark(9)),
    ("set-bookmark-0", Command::SetBookmark(0)),
    ("set-bookmark-1", Command::SetBookmark(1)),
    ("set-bookmark-2", Command::SetBookmark(2)),
    ("set-bookmark-3", Command::SetBookmark(3)),
    ("set-bookmark-4", Command::SetBookmark(4)),
    ("set-bookmark-5", Command::SetBookmark(5)),
    ("set-bookmark-6", Command::SetBookmark(6)),
    ("set-bookmark-7", Command::SetBookmark(7)),
    ("set-bookmark-8", Command::SetBookmark(8)),
    ("set-bookmark-9", Command::SetBookmark(9)),
    ("recent-0", Command::Recent(0)),
    ("recent-1", Command::Recent(1)),
    ("recent-2", Command::Recent(2)),
    ("recent-3", Command::Recent(3)),
    ("recent-4", Command::Recent(4)),
    ("recent-5", Command::Recent(5)),
    ("recent-6", Command::Recent(6)),
    ("recent-7", Command::Recent(7)),
    ("recent-8", Command::Recent(8)),
    ("recent-9", Command::Recent(9)),
    ("add", Command::Add),
    ("extract", Command::Extract),
    ("test", Command::Test),
    ("add-7z", Command::AddSevenZip),
    ("add-zip", Command::AddZip),
    ("extract-here", Command::ExtractHere),
    ("extract-to-name", Command::ExtractToName),
    ("theme", Command::Theme),
    ("focus-left", Command::FocusPath(true)),
    ("focus-right", Command::FocusPath(false)),
    ("focus-active", Command::FocusActivePath),
    ("list-left", Command::FocusList(true)),
    ("list-right", Command::FocusList(false)),
];

/// The archive buttons of the first toolbar.
pub const ARCHIVE_BUTTONS: &[(&str, &str)] =
    &[("add", "Add"), ("extract", "Extract"), ("test", "Test")];

/// The file operations, kept apart from the view switches.
pub const FILE_BUTTONS: &[(&str, &str)] = &[
    ("copy-to", "Copy"),
    ("move-to", "Move"),
    ("delete", "Delete"),
    ("properties", "Info"),
];

/// The view switches closing the toolbar.  The icon and detail views are
/// switched by the small control floating over each list.
pub const VIEW_BUTTONS: &[(&str, &str)] = &[
    ("refresh", "Refresh"),
    ("show-hidden", "Show Hidden Files"),
    ("two-panels", "2 Panels"),
];

// ---------------------------------------------------------------------------
// menu model
// ---------------------------------------------------------------------------

/// The six menus of the bar with the access key each shows: the label
/// reads "文件(F)" and Alt+F opens the menu, the way the menu bar of
/// Windows works.  The letters follow 7zFM's own bar (F E V A T H).
pub const BAR_MENUS: &[(&str, char)] = &[
    ("File", 'F'),
    ("Edit", 'E'),
    ("View", 'V'),
    ("Favorites", 'A'),
    ("Tools", 'T'),
    ("Help", 'H'),
];

/// The place of the menu the access key opens, in the order of the bar.
pub fn bar_index_of(key: char) -> Option<usize> {
    BAR_MENUS
        .iter()
        .position(|(_, letter)| letter.eq_ignore_ascii_case(&key))
}

/// The label of a top-level menu: it carries its access key, the "(F)"
/// of "文件(F)".
fn bar_label(name: &str) -> String {
    let key = BAR_MENUS
        .iter()
        .find(|(menu_name, _)| *menu_name == name)
        .map(|(_, key)| *key)
        .unwrap_or(' ');
    format!("{}({key})", t(name))
}

/// The key each menu entry shows on its right.
///
/// GTK puts the shortcut of an action next to the entry on its own only
/// when the action takes no parameter: the view and sort entries carry
/// their state as the parameter, and the keys the file list handles
/// itself (F2..F7, Del, BackSpace, ...) are not application accelerators
/// at all.  The table spells those out; every entry must match the
/// bindings in [`ACCELS`] or the list keys of `app.rs`.
pub const MENU_KEYS: &[(&str, &str)] = &[
    // File
    ("open-dialog", "<Control>o"),
    ("open-inside", "<Control>Page_Down"),
    ("view", "F3"),
    ("edit", "F4"),
    ("rename", "F2"),
    ("copy-to", "F5"),
    ("move-to", "F6"),
    ("delete", "Delete"),
    ("properties", "<Alt>Return"),
    ("new-folder", "F7"),
    ("new-file", "<Control>n"),
    ("quit", "<Control>w"),
    // Edit
    ("clip-copy", "<Control>c"),
    ("clip-cut", "<Control>x"),
    ("clip-paste", "<Control>v"),
    ("select-all", "<Control>a"),
    // View
    ("view-large", "<Control>1"),
    ("view-small", "<Control>2"),
    ("view-list", "<Control>3"),
    ("view-details", "<Control>4"),
    ("sort-name", "<Control>F3"),
    ("sort-type", "<Control>F4"),
    ("sort-date", "<Control>F5"),
    ("sort-size", "<Control>F6"),
    ("sort-none", "<Control>F7"),
    ("show-hidden", "<Control>h"),
    ("two-panels", "F9"),
    ("open-root", "\\"),
    ("up", "BackSpace"),
    ("history", "<Alt>F12"),
    ("refresh", "<Control>r"),
    // Help
    ("help", "F1"),
];

/// The key the menu shows for an action, if any.
fn key_of(action: &str) -> Option<&'static str> {
    MENU_KEYS
        .iter()
        .find(|(name, _)| *name == action)
        .map(|(_, key)| *key)
}

fn item(label: &str, action: &str) -> gio::MenuItem {
    let entry = gio::MenuItem::new(Some(label), Some(&format!("win.{action}")));
    if let Some(key) = key_of(action) {
        entry.set_attribute_value("accel", Some(&key.to_variant()));
    }
    // An entry that cannot run is left out of the menu instead of
    // sitting there greyed out: the menus offer only what works.
    entry.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
    entry
}

/// A menu entry whose action takes a parameter, such as Paste into the
/// folder row under the pointer.
fn item_with_target(label: &str, action: &str, target: &str) -> gio::MenuItem {
    let entry = item(label, action);
    entry.set_attribute_value("target", Some(&target.to_variant()));
    entry
}

/// A menu entry with a key of its own to show: the Favorites slots are
/// matched on the physical key, so the text comes from the slot number.
fn keyed(label: &str, action: &str, key: &str) -> gio::MenuItem {
    let entry = item(label, action);
    entry.set_attribute_value("accel", Some(&key.to_variant()));
    entry
}

/// A checkable entry.  The target has to be spelled out, otherwise GTK
/// cannot tell whether the current state means "checked".
fn check(label: &str, action: &str, value: bool) -> gio::MenuItem {
    let entry = item(label, action);
    entry.set_attribute_value("target", Some(&value.to_variant()));
    entry
}

fn radio(label: &str, action: &str, value: u8) -> gio::MenuItem {
    let entry = item(label, action);
    entry.set_attribute_value("target", Some(&value.to_variant()));
    entry
}

fn section(menu: &gio::Menu, entries: &[gio::MenuItem]) {
    let group = gio::Menu::new();
    for entry in entries {
        group.append_item(entry);
    }
    menu.append_section(None, &group);
}

/// What a right-click in the file list landed on.  The blank area and
/// the ".." row both count as the folder background: they clear the
/// selection and offer only folder-level commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextTarget {
    Background,
    File,
    Folder,
}

/// The menu that button 3 pops over the file lists: what the menus do
/// with the selection, at the pointer.  `name` is the row the press
/// landed on; the quick verbs carry its name the way the Windows shell
/// extension does.  `paste_into` names the local folder row the menu
/// should paste into, when the press landed on a folder.
pub fn context_menu(
    name: Option<&str>,
    single: bool,
    target: ContextTarget,
    paste_into: Option<&str>,
) -> gio::Menu {
    let menu = gio::Menu::new();
    // The quick verbs name the row the press landed on.  With several
    // rows selected they act on the whole selection, so the generic
    // labels say that instead of naming one of them.
    let stem = if single {
        name.map(|name| {
            std::path::Path::new(name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.to_string())
        })
        .filter(|stem| !stem.is_empty())
    } else {
        None
    };

    // Packing and unpacking come first: they are what the window is for.
    let add_7z = match &stem {
        Some(stem) => t("Add to \"%1.7z\"").replace("%1", stem),
        None => t("Add to .7z"),
    };
    let add_zip = match &stem {
        Some(stem) => t("Add to \"%1.zip\"").replace("%1", stem),
        None => t("Add to .zip"),
    };
    let extract_to = match &stem {
        Some(stem) => t("Extract to \"%1/\"").replace("%1", stem),
        None => t("Extract to Folder"),
    };
    section(
        &menu,
        &[
            item(&t("Add to Archive..."), "add"),
            item(&add_7z, "add-7z"),
            item(&add_zip, "add-zip"),
            item(&t("Extract Here"), "extract-here"),
            item(&extract_to, "extract-to-name"),
            item(&t("Extract files..."), "extract"),
            item(&t("Test Archive"), "test"),
        ],
    );
    section(
        &menu,
        &[
            item(&t("Open"), "open"),
            item(&t("Open Inside"), "open-inside"),
            item(&t("View"), "view"),
            item(&t("Edit"), "edit"),
        ],
    );
    // Copy and Cut need a row; Paste needs a folder target: the clicked
    // folder row, or the folder shown by the panel for blank space.
    let mut clipboard = Vec::new();
    if target != ContextTarget::Background {
        clipboard.push(item(&t("Cut"), "clip-cut"));
        clipboard.push(item(&t("Copy"), "clip-copy"));
    }
    match target {
        ContextTarget::Background => {
            clipboard.push(item(&t("Paste"), "clip-paste"));
        }
        ContextTarget::Folder => {
            if let Some(folder) = paste_into {
                clipboard.push(item_with_target(&t("Paste"), "clip-paste-into", folder));
            } else {
                clipboard.push(item(&t("Paste"), "clip-paste"));
            }
        }
        ContextTarget::File => {}
    }
    if !clipboard.is_empty() {
        section(&menu, &clipboard);
    }
    if target == ContextTarget::Background {
        // A right click on blank space is where a file manager creates
        // new entries in the folder the panel shows.
        section(
            &menu,
            &[
                item(&t("Create Folder"), "new-folder"),
                item(&t("Create File"), "new-file"),
            ],
        );
    }
    section(
        &menu,
        &[
            item(&t("Rename"), "rename"),
            item(&t("Copy To..."), "copy-to"),
            item(&t("Move To..."), "move-to"),
            item(&t("Link..."), "link"),
            item(&t("Delete"), "delete"),
        ],
    );
    section(&menu, &[item(&t("Properties"), "properties")]);
    section(
        &menu,
        &[
            item(&t("Select All"), "select-all"),
            item(&t("Deselect All"), "select-none"),
            item(&t("Invert Selection"), "invert"),
        ],
    );
    section(&menu, &[item(&t("Refresh"), "refresh")]);
    menu
}

/// The switches that choose which toolbars and buttons appear.  The View
/// menu shows them as a submenu, and a right click on the toolbar pops
/// the same menu at the pointer.
pub fn toolbars_menu() -> gio::Menu {
    let toolbars = gio::Menu::new();
    section(
        &toolbars,
        &[
            check(&t("Archive Toolbar"), "toolbar-archive", true),
            check(&t("Standard Toolbar"), "toolbar-standard", true),
        ],
    );
    section(
        &toolbars,
        &[
            check(&t("Large Buttons"), "toolbar-large", true),
            check(&t("Show Buttons Text"), "toolbar-text", true),
        ],
    );
    toolbars
}

/// The six menus of the bar.
pub fn menus() -> Menus {
    let mut bar: Vec<(String, gio::Menu)> = Vec::new();

    // ---- File ----------------------------------------------------------
    // The entries the engine cannot back yet (Open Outside, Open Inside *
    // and #, the CRC submenu, Comment, Diff and Alternate streams) stay
    // out of the menu instead of sitting there greyed out.
    let file = gio::Menu::new();
    section(
        &file,
        &[
            item(&t("Open..."), "open-dialog"),
            item(&t("Open"), "open"),
            item(&t("Open Inside"), "open-inside"),
            item(&t("Open Outside"), "open-outside"),
        ],
    );
    let recent = gio::Menu::new();
    fill_recent(&recent, &[]);
    let recent_section = gio::Menu::new();
    file.append_section(None, &recent_section);
    section(
        &file,
        &[
            item(&t("Add to Archive..."), "add"),
            item(&t("Add to .7z"), "add-7z"),
            item(&t("Add to .zip"), "add-zip"),
        ],
    );
    section(
        &file,
        &[
            item(&t("Extract Here"), "extract-here"),
            item(&t("Extract to Folder"), "extract-to-name"),
            item(&t("Extract files..."), "extract"),
            item(&t("Test Archive"), "test"),
        ],
    );
    let crc_section = gio::Menu::new();
    fill_crc_submenu(&crc_section, true);
    file.append_section(None, &crc_section);
    section(
        &file,
        &[
            item(&t("View"), "view"),
            item(&t("Edit"), "edit"),
            item(&t("Comment"), "comment"),
        ],
    );
    section(
        &file,
        &[
            item(&t("Rename"), "rename"),
            item(&t("Copy To..."), "copy-to"),
            item(&t("Move To..."), "move-to"),
            item(&t("Delete"), "delete"),
        ],
    );
    section(
        &file,
        &[
            item(&t("Split file..."), "split"),
            item(&t("Combine files..."), "combine"),
        ],
    );
    section(&file, &[item(&t("Properties"), "properties")]);
    section(
        &file,
        &[
            item(&t("Create Folder"), "new-folder"),
            item(&t("Create File"), "new-file"),
            item(&t("Link..."), "link"),
        ],
    );
    section(&file, &[item(&t("Exit"), "quit")]);
    bar.push((bar_label("File"), file));

    // ---- Edit ----------------------------------------------------------
    let edit = gio::Menu::new();
    section(
        &edit,
        &[
            item(&t("Cut"), "clip-cut"),
            item(&t("Copy"), "clip-copy"),
            item(&t("Paste"), "clip-paste"),
        ],
    );
    section(
        &edit,
        &[
            item(&t("Select All"), "select-all"),
            item(&t("Deselect All"), "select-none"),
            item(&t("Invert Selection"), "invert"),
            item(&t("Select..."), "select"),
            item(&t("Deselect..."), "deselect"),
        ],
    );
    section(
        &edit,
        &[
            item(&t("Select by Type"), "select-type"),
            item(&t("Deselect by Type"), "deselect-type"),
        ],
    );
    bar.push((bar_label("Edit"), edit));

    // ---- View ----------------------------------------------------------
    let view = gio::Menu::new();
    section(
        &view,
        &[
            radio(&t("Large Icons"), "view-large", 0),
            radio(&t("Small Icons"), "view-small", 1),
            radio(&t("List"), "view-list", 2),
            radio(&t("Details"), "view-details", 3),
        ],
    );
    section(
        &view,
        &[
            radio(&t("Name"), "sort-name", 0),
            radio(&t("Type"), "sort-type", 1),
            radio(&t("Date"), "sort-date", 2),
            radio(&t("Size"), "sort-size", 3),
            radio(&t("Unsorted"), "sort-none", 4),
        ],
    );
    // The date submenu: 7zFM gives it the date itself as its title and
    // fills it with the timestamp at every precision.  It is rebuilt
    // when the View menu opens, so the title and the samples stay
    // current (see `refresh_dates`).
    let dates = gio::Menu::new();
    fill_dates(&dates);
    let date_item = gio::MenuItem::new_submenu(Some(&date_title()), &dates);
    let date_group = gio::Menu::new();
    date_group.append_item(&check(&t("Flat View"), "flat", true));
    date_group.append_item(&check(&t("Show Hidden Files"), "show-hidden", true));
    date_group.append_item(&check(&t("2 Panels"), "two-panels", true));
    date_group.append_item(&date_item);
    let date_position = date_group.n_items() - 1;
    view.append_section(None, &date_group);

    section(
        &view,
        &[
            gio::MenuItem::new_submenu(Some(&t("Toolbars")), &toolbars_menu()),
            item(&t("Open Root Folder"), "open-root"),
            item(&t("Up One Level"), "up"),
            check(&t("Path Bar"), "path-bar", true),
            item(&t("Folders History..."), "history"),
            item(&t("Refresh"), "refresh"),
            check(&t("Auto Refresh"), "auto-refresh", true),
        ],
    );
    bar.push((bar_label("View"), view));

    // ---- Favorites -----------------------------------------------------
    let favorites = gio::Menu::new();
    let favorites_add = gio::Menu::new();
    fill_favorites_add(&favorites_add, true);
    favorites.append_section(None, &favorites_add);
    // The slots themselves are filled by `fill_favorites` from the
    // paths the model holds: an empty slot reads "-", a used one shows
    // the folder, the way 7zFM rebuilds this menu every time.
    let favorites_slots = gio::Menu::new();
    favorites.append_section(None, &favorites_slots);
    bar.push((bar_label("Favorites"), favorites));

    // ---- Tools ---------------------------------------------------------
    let tools = gio::Menu::new();
    section(&tools, &[item(&t("Options..."), "options")]);
    section(&tools, &[item(&t("Benchmark"), "benchmark")]);
    section(&tools, &[item(&t("Delete Temporary Files..."), "temp-dir")]);
    bar.push((bar_label("Tools"), tools));

    // ---- Help ----------------------------------------------------------
    let help = gio::Menu::new();
    section(&help, &[item(&t("Contents..."), "help")]);
    section(&help, &[item(&t("Check for Updates..."), "check-updates")]);
    section(&help, &[item(&t("Send Feedback..."), "feedback")]);
    section(
        &help,
        &[item(&format!("{}...", t("About zipbox")), "about")],
    );
    bar.push((bar_label("Help"), help));

    Menus {
        bar,
        recent,
        recent_section,
        favorites: favorites_slots,
        favorites_add,
        crc_section,
        dates,
        date_group,
        date_position,
    }
}

/// The handles the window keeps on the parts of the menu it updates
/// after start-up: the Favorites slots and the date submenu.
pub struct Menus {
    pub bar: Vec<(String, gio::Menu)>,
    pub recent: gio::Menu,
    pub recent_section: gio::Menu,
    pub favorites: gio::Menu,
    pub favorites_add: gio::Menu,
    pub crc_section: gio::Menu,
    pub dates: gio::Menu,
    pub date_group: gio::Menu,
    pub date_position: i32,
}

/// Fill (or clear) the CRC SHA submenu section.  When no local file can
/// be hashed the whole section goes away instead of showing an empty
/// submenu.
fn fill_crc_submenu(section: &gio::Menu, visible: bool) {
    section.remove_all();
    if !visible {
        return;
    }
    let crc = gio::Menu::new();
    for (label, action) in [
        ("CRC32", "crc32"),
        ("CRC64", "crc64"),
        ("XXH64", "xxh64"),
        ("MD5", "md5"),
        ("SHA1", "sha1"),
        ("SHA256", "sha256"),
        ("SHA384", "sha384"),
        ("SHA512", "sha512"),
        ("SHA3-256", "sha3-256"),
        ("BLAKE2sp", "blake2sp"),
        ("*", "crc-all"),
    ] {
        crc.append_item(&item(label, action));
    }
    let entry = gio::MenuItem::new_submenu(Some(&t("CRC SHA")), &crc);
    section.append_item(&entry);
}

/// Fill (or clear) the "Add folder to Favorites as" section.  Inside an
/// archive no path can be stored, so the whole submenu is hidden.
fn fill_favorites_add(section: &gio::Menu, visible: bool) {
    section.remove_all();
    if !visible {
        return;
    }
    let add = gio::Menu::new();
    for slot in 0..10 {
        let label = format!("{} {slot}", t("Bookmark"));
        let name = format!("set-bookmark-{slot}");
        add.append_item(&keyed(&label, &name, &format!("<Shift><Alt>{slot}")));
    }
    let entry = gio::MenuItem::new_submenu(Some(&t("Add folder to Favorites as")), &add);
    section.append_item(&entry);
}

/// Show or hide the whole CRC SHA submenu.
pub fn set_crc_submenu(section: &gio::Menu, visible: bool) {
    fill_crc_submenu(section, visible);
}

/// Show or hide the whole "Add folder to Favorites as" submenu.
pub fn set_favorites_add(section: &gio::Menu, visible: bool) {
    fill_favorites_add(section, visible);
}

/// Fill the File ▸ Recent Archives submenu, newest first.
pub fn fill_recent(menu: &gio::Menu, paths: &[String]) {
    menu.remove_all();
    for (slot, path) in paths.iter().take(10).enumerate() {
        menu.append_item(&item(&shorten_path(path, 80), &format!("recent-{slot}")));
    }
}

/// Show or hide the whole Recent Archives submenu.
pub fn set_recent_section(section: &gio::Menu, menu: &gio::Menu, visible: bool) {
    section.remove_all();
    if visible {
        let entry = gio::MenuItem::new_submenu(Some(&t("Recent Archives")), menu);
        section.append_item(&entry);
    }
}

/// The timestamp the date submenu demonstrates.
fn now_nanos() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as i64)
        .unwrap_or(0)
}

fn date_title() -> String {
    crate::file_item::format_at_level(now_nanos(), 0, crate::file_item::timestamp_utc())
}

/// Fill the date submenu with the current time at every precision and
/// the UTC switch.
fn fill_dates(dates: &gio::Menu) {
    let now = now_nanos();
    let utc = crate::file_item::timestamp_utc();
    dates.remove_all();
    for level in 0..5u8 {
        dates.append_item(&radio(
            &crate::file_item::format_at_level(now, level, utc),
            &format!("time-{level}"),
            level,
        ));
    }
    section(dates, &[check(&t("UTC"), "time-utc", true)]);
}

/// Rebuild the date submenu in place: the View menu calls this when it
/// opens, so the title and the samples never show the start-up time.
pub fn refresh_dates(group: &gio::Menu, position: i32, dates: &gio::Menu) {
    fill_dates(dates);
    if position >= 0 && position < group.n_items() {
        let item = gio::MenuItem::new_submenu(Some(&date_title()), dates);
        group.remove(position);
        group.insert_item(position, &item);
    }
}

/// Fill the Favorites slot section: the stored folder, or "-" when the
/// slot is empty, with Alt+digit shown on the right like 7zFM.
pub fn fill_favorites(slots: &gio::Menu, bookmarks: &[Option<String>]) {
    slots.remove_all();
    for slot in 0..10usize {
        let label = match bookmarks.get(slot).and_then(|path| path.as_deref()) {
            Some(path) => shorten_path(path, 80),
            None => "-".to_string(),
        };
        slots.append_item(&keyed(
            &label,
            &format!("bookmark-{slot}"),
            &format!("<Alt>{slot}"),
        ));
    }
}

/// 7zFM cuts a long folder name in the middle with " ... ".
fn shorten_path(path: &str, max: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max {
        return path.to_string();
    }
    let keep = max.saturating_sub(5);
    let head = keep / 2;
    let tail = keep - head;
    let mut text: String = chars[..head].iter().collect();
    text.push_str(" ... ");
    text.extend(&chars[chars.len() - tail..]);
    text
}

/// Shortcuts of the window actions.  The list keys (Delete, F2, Num+,
/// Insert, ...) are handled by the list itself, not here: they must not
/// fire while the path bar has the focus.
///
/// A menu action that carries state also carries a parameter (that is how
/// GMenu tells "checked" from "not checked"), and GTK refuses to activate
/// such an action from a keyboard shortcut, which passes no parameter:
/// "Trying to invoke action without arguments, but action expects
/// parameter".  Those commands bind their keys to the parameterless twin
/// in [`KEY_ACTIONS`] instead.
pub const KEY_ACTIONS: &[(&str, Command)] = &[
    ("k-two-panels", Command::TwoPanels),
    ("k-sort-name", Command::Sort(0)),
    ("k-sort-type", Command::Sort(1)),
    ("k-sort-date", Command::Sort(2)),
    ("k-sort-size", Command::Sort(3)),
    ("k-sort-none", Command::Sort(4)),
    ("k-view-large", Command::ViewMode(0)),
    ("k-view-small", Command::ViewMode(1)),
    ("k-view-list", Command::ViewMode(2)),
    ("k-view-details", Command::ViewMode(3)),
];

pub const ACCELS: &[(&str, &[&str])] = &[
    ("win.help", &["F1"]),
    ("win.open-dialog", &["<Control>o"]),
    ("win.k-two-panels", &["F9"]),
    ("win.show-hidden", &["<Control>h"]),
    ("win.k-view-large", &["<Control>1"]),
    ("win.k-view-small", &["<Control>2"]),
    ("win.k-view-list", &["<Control>3"]),
    ("win.k-view-details", &["<Control>4"]),
    ("win.k-sort-name", &["<Control>F3"]),
    ("win.k-sort-type", &["<Control>F4"]),
    ("win.k-sort-date", &["<Control>F5"]),
    ("win.k-sort-size", &["<Control>F6"]),
    ("win.k-sort-none", &["<Control>F7"]),
    ("win.refresh", &["<Control>r"]),
    ("win.focus-active", &["<Control>l"]),
    ("win.new-file", &["<Control>n"]),
    ("win.properties", &["<Alt>Return"]),
    ("win.clip-copy", &["<Control>c", "<Control>Insert"]),
    ("win.clip-cut", &["<Control>x"]),
    ("win.clip-paste", &["<Control>v", "<Shift>Insert"]),
    ("win.quit", &["<Control>w"]),
    ("win.history", &["<Alt>F12"]),
    ("win.focus-left", &["<Alt>F1"]),
    ("win.focus-right", &["<Alt>F2"]),
    // Alt+0..9 and Alt+Shift+0..9 (the Favorites slots) are not here: a
    // shortcut matches the *symbol* of the key, and Shift+1 produces '!',
    // so no spelling works on every keyboard layout.  They are matched on
    // the physical key instead, like 7zFM's own VK_1..VK_9 handling.
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entries_hide_when_their_action_is_disabled() {
        let entry = item("Open", "open");
        let action = entry
            .attribute_value("action", None)
            .and_then(|value| value.get::<String>())
            .unwrap();
        assert_eq!(action, "win.open");
        let hidden = entry
            .attribute_value("hidden-when", None)
            .and_then(|value| value.get::<String>())
            .unwrap();
        assert_eq!(hidden, "action-disabled");
    }

    fn context_actions(
        model: &impl IsA<gio::MenuModel>,
        actions: &mut Vec<(String, Option<String>)>,
    ) {
        let model = model.as_ref();
        for index in 0..model.n_items() {
            if let Some(link) = model.item_link(index, "section") {
                context_actions(&link, actions);
                continue;
            }
            if let Some(link) = model.item_link(index, "submenu") {
                context_actions(&link, actions);
                continue;
            }
            let Some(action) = model
                .item_attribute_value(index, "action", None)
                .and_then(|value| value.get::<String>())
            else {
                continue;
            };
            let target = model
                .item_attribute_value(index, "target", None)
                .and_then(|value| value.get::<String>());
            actions.push((action, target));
        }
    }

    #[test]
    fn context_menu_clipboard_follows_the_clicked_kind() {
        let mut file = Vec::new();
        context_actions(
            &context_menu(Some("a.txt"), true, ContextTarget::File, None),
            &mut file,
        );
        let names: Vec<&str> = file.iter().map(|(action, _)| action.as_str()).collect();
        assert!(names.contains(&"win.clip-cut"), "{names:?}");
        assert!(names.contains(&"win.clip-copy"), "{names:?}");
        assert!(
            !names.iter().any(|name| name.contains("paste")),
            "{names:?}"
        );

        let mut folder = Vec::new();
        context_actions(
            &context_menu(Some("docs"), true, ContextTarget::Folder, Some("docs")),
            &mut folder,
        );
        let paste = folder
            .iter()
            .find(|(action, _)| action == "win.clip-paste-into")
            .expect("folder menu has no paste-into entry");
        assert_eq!(paste.1.as_deref(), Some("docs"));
        assert!(folder.iter().any(|(action, _)| action == "win.clip-cut"));

        let mut background = Vec::new();
        context_actions(
            &context_menu(None, false, ContextTarget::Background, None),
            &mut background,
        );
        let names: Vec<&str> = background
            .iter()
            .map(|(action, _)| action.as_str())
            .collect();
        assert!(names.contains(&"win.clip-paste"), "{names:?}");
        assert!(!names.contains(&"win.clip-cut"), "{names:?}");
        assert!(!names.contains(&"win.clip-copy"), "{names:?}");
        assert!(names.contains(&"win.new-folder"), "{names:?}");
        assert!(names.contains(&"win.new-file"), "{names:?}");
        assert!(!file.iter().any(|(action, _)| action == "win.new-folder"));
        assert!(!folder.iter().any(|(action, _)| action == "win.new-folder"));
    }

    #[test]
    fn long_bookmark_paths_keep_both_ends() {
        let path = "/home/someone/a/very/long/folder/name/that/does/not/fit/in/the/menu";
        let text = shorten_path(path, 40);
        assert!(text.chars().count() <= 40, "{text}");
        assert!(text.starts_with("/home"), "{text}");
        assert!(text.ends_with("menu"), "{text}");
        assert!(text.contains(" ... "), "{text}");
        assert_eq!(shorten_path("/tmp", 40), "/tmp");
    }

    /// `implemented()` gates every window action: a command that works
    /// but is missing from the list gets a greyed-out menu entry and a
    /// dead shortcut, with no other symptom.
    #[test]
    fn the_working_commands_are_enabled() {
        for command in [
            Command::OpenDialog,
            Command::Recent(0),
            Command::ClipCopy,
            Command::ClipCut,
            Command::ClipPaste,
            Command::Comment,
            Command::Crc("SHA256"),
            Command::OpenOutside,
        ] {
            assert!(command.implemented(), "{} is disabled", command.name());
        }
        // Still off: the features that were deliberately left out.
        for command in [Command::Diff, Command::AltStreams] {
            assert!(
                !command.implemented(),
                "{} turned on by mistake",
                command.name()
            );
        }
    }
}
