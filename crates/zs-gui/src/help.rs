//! The Help window (F1) and the About box.
//!
//! Both are plain GTK windows.  The text is written in English and
//! translated by [`t`], like every other string of the interface, so the
//! window follows the language of the settings.

use gtk::prelude::*;
use gtk4 as gtk;

use crate::i18n::t;

const SHOT_MAIN_EN: &[u8] = include_bytes!("../assets/help/main-en.png");
const SHOT_MAIN_ZH: &[u8] = include_bytes!("../assets/help/main-zh_cn.png");
const SHOT_ARCHIVE_EN: &[u8] = include_bytes!("../assets/help/archive-en.png");
const SHOT_ARCHIVE_ZH: &[u8] = include_bytes!("../assets/help/archive-zh_cn.png");
const SHOT_DRAG_EN: &[u8] = include_bytes!("../assets/help/drag-en.png");
const SHOT_DRAG_ZH: &[u8] = include_bytes!("../assets/help/drag-zh_cn.png");
const SHOT_CONFLICT_EN: &[u8] = include_bytes!("../assets/help/conflict-en.png");
const SHOT_CONFLICT_ZH: &[u8] = include_bytes!("../assets/help/conflict-zh_cn.png");
const SHOT_OPTIONS_EN: &[u8] = include_bytes!("../assets/help/options-en.png");
const SHOT_OPTIONS_ZH: &[u8] = include_bytes!("../assets/help/options-zh_cn.png");

/// One page of the help window: a scrolling column of headings,
/// paragraphs and commands.
struct Page {
    column: gtk::Box,
    scroll: gtk::ScrolledWindow,
}

impl Page {
    fn new() -> Page {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        column.set_margin_top(14);
        column.set_margin_bottom(14);
        column.set_margin_start(16);
        column.set_margin_end(16);

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .child(&column)
            .build();
        scroll.set_vexpand(true);

        Page { column, scroll }
    }

    /// A section title, in bold.
    fn heading(&self, text: &str) {
        let label = gtk::Label::new(None);
        label.set_markup(&format!(
            "<b>{}</b>",
            gtk::glib::markup_escape_text(&t(text))
        ));
        label.set_xalign(0.0);
        label.set_margin_top(12);
        self.column.append(&label);
    }

    fn body(&self, text: &str) {
        self.paragraph(&t(text), 0);
    }

    fn bullet(&self, text: &str) {
        self.paragraph(&format!("•  {}", t(text)), 12);
    }

    fn paragraph(&self, text: &str, indent: i32) {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_selectable(true);
        label.set_margin_start(indent);
        label.set_margin_end(10);
        self.column.append(&label);
    }

    /// A command or path, in the monospace font and selectable.
    fn command(&self, text: &str) {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_selectable(true);
        label.set_margin_start(12);
        label.add_css_class("monospace");
        self.column.append(&label);
    }

    /// A command and its description: the command in monospace, the
    /// description translated.
    fn command_pair(&self, command: &str, text: &str) {
        self.command(&format!("{command:<28}{}", t(text)));
    }

    /// A screenshot from the embedded help assets with a wrapped caption.
    fn figure(&self, png: &'static [u8], caption: &str) {
        let picture = gtk::Picture::new();
        if let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(png)) {
            let width = texture.width().max(1);
            let height = texture.height().max(1);
            let shown_width = width.min(760);
            let shown_height = ((height as f64 * shown_width as f64 / width as f64).round()) as i32;
            picture.set_paintable(Some(&texture));
            picture.set_size_request(shown_width, shown_height.max(1));
        }
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_halign(gtk::Align::Center);
        picture.set_margin_top(8);
        picture.set_margin_bottom(2);
        picture.set_margin_end(10);
        self.column.append(&picture);

        let label = gtk::Label::new(Some(&t(caption)));
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_margin_start(12);
        label.set_margin_end(10);
        label.set_margin_bottom(14);
        label.add_css_class("dim-label");
        self.column.append(&label);
    }

    fn widget(&self) -> &gtk::ScrolledWindow {
        &self.scroll
    }
}

/// Help (F1): one tab per topic.
pub fn show_help(parent: &gtk::ApplicationWindow) {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .title(t("Contents"))
        .default_width(900)
        .default_height(680)
        .build();

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let heading = gtk::Label::new(None);
    heading.set_markup(&format!(
        "<big><b>zipbox {} — {}</b></big>",
        env!("CARGO_PKG_VERSION"),
        gtk::glib::markup_escape_text(&t("Help"))
    ));
    heading.set_xalign(0.0);
    outer.append(&heading);

    let hint = gtk::Label::new(Some(&t("F1 opens this window, Esc closes it.")));
    hint.set_xalign(0.0);
    hint.add_css_class("dim-label");
    outer.append(&hint);

    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    for (name, page) in [
        (t("Quick Start"), quick_start()),
        (t("Interface Tour"), interface_tour()),
        (t("Archives"), archives()),
        (t("Shortcuts"), shortcuts()),
        (t("Command Line"), command_line()),
        (t("Troubleshooting"), troubleshooting()),
    ] {
        tabs.append_page(page.widget(), Some(&gtk::Label::new(Some(&name))));
    }
    outer.append(&tabs);

    let close = gtk::Button::with_label(&t("Close"));
    close.set_halign(gtk::Align::End);
    close.add_css_class("suggested-action");
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    outer.append(&close);

    window.set_child(Some(&outer));
    window.set_default_widget(Some(&close));
    escape_closes(&window);
    window.present();
}

fn quick_start() -> Page {
    let page = Page::new();
    page.body(
        "zipbox is a two-panel file manager modelled on the 7-Zip File Manager of \
         Windows. The panel with the keyboard focus is the active one, and every \
         command works on it.",
    );

    page.heading("Getting around");
    page.bullet(
        "Enter or a double click opens the item under the cursor: a folder, an archive or a file.",
    );
    page.bullet(
        "An archive opens inside the panel and its contents replace the folder \
         listing; Backspace or Ctrl+PgUp goes back out.",
    );
    page.bullet(
        "The two arrows left of the path bar walk through the history of that panel; \
         the button on its right lists the mounted drives.",
    );
    page.bullet(
        "Type a path and press Enter to go there. Ctrl+L puts the cursor into the \
         active path bar, Alt+F1 and Alt+F2 into the left and the right one.",
    );
    page.bullet(
        "File > Open... (Ctrl+O) opens an archive with a file dialog; File > Recent \
         Archives lists the last ten archives you opened.",
    );
    page.bullet("The first start shows a welcome window with the first steps.");

    page.heading("Two panels");
    page.bullet(
        "F9 shows one panel or two. With two panels a command still runs on the active one only.",
    );
    page.bullet(
        "Alt+Up shows the folder of the active panel in the other one; Alt+Left and \
         Alt+Right open the item under the cursor there, a folder or an archive.",
    );
    page.bullet("Tab moves the focus to the other panel.");
    page.bullet(
        "Drag files, folders or archive entries onto the other panel or a folder \
         icon to copy or extract them there; drop them on an archive icon or an \
         archive panel to add them to that archive.",
    );
    page.bullet(
        "Hold Shift while dragging local files or folders to move them instead of \
         copying them.",
    );
    page.bullet(
        "Right-drag local files or folders onto a folder to choose Copy here or Move here.",
    );

    page.heading("Favorites");
    page.bullet(
        "Alt+0 ... Alt+9 opens a Favorites slot, Alt+Shift+0 ... Alt+Shift+9 stores \
         the current folder in one.",
    );

    page.heading("The menu bar and the toolbars");
    page.bullet(
        "The menus carry the access keys of Windows: Alt+F opens File, Alt+E Edit, \
         Alt+V View, Alt+A Favorites, Alt+T Tools and Alt+H Help.",
    );
    page.bullet(
        "The menus only show commands that work right now: entries that need a \
         selection, a suitable focused item or clipboard contents stay hidden until \
         they apply.",
    );
    page.bullet(
        "The toolbar has Add, Extract and Test as well as Copy, Move, Delete and \
         Info; View > Toolbars decides which buttons appear.",
    );
    page.bullet(
        "A right click on the toolbar opens the switches of View > Toolbars at the \
         pointer.",
    );
    page.bullet("The right end of each status bar switches that panel between large icons, small icons, a list and details.");
    page.bullet(
        "Copy, move, delete, split and combine show a progress window with the current \
         file, speed, Pause and Cancel.",
    );
    page.bullet(
        "Copying, moving or pasting onto an existing item asks whether to overwrite it, \
         save the new item under a free name (Rename) or cancel before anything is \
         written.",
    );
    page.bullet(
        "View offers large icons, small icons, list and details (Ctrl+1 ... Ctrl+4) plus \
         Flat View, Show Hidden Files and Auto Refresh; sort by name, type, date, size \
         or unsorted with Ctrl+F3 ... Ctrl+F7 or the column headers. The date submenu \
         chooses the timestamp precision and UTC, and the switch at the right end of \
         each status bar also changes that panel's view.",
    );
    page.bullet(
        "Edit > Cut, Copy and Paste (Ctrl+X/C/V, Ctrl+Insert, Shift+Insert) work between \
         folders and archives. Cutting between archives copies first and removes the \
         source only after the copy succeeds; split archives cannot be edited.",
    );
    page.bullet(
        "Extracting and compressing also use the progress window; commands issued while \
         a job runs wait in its queue, which has Pause, Resume and Cancel.",
    );
    page.bullet(
        "The title-bar button switches between the light and dark theme. Right-click a \
         row for its context menu, or the toolbar for the toolbar switches.",
    );
    page.bullet(
        "Tools > Options covers the program, file manager menus, 7-Zip engine, work \
         folder, editor, general settings and language; Settings there also clears \
         File > Recent Archives and the recent files shown in the Open dialog. Tools > \
         Benchmark tests the engine, and Tools > Delete Temporary Files removes \
         zipbox's temporary files.",
    );
    page
}

fn interface_tour() -> Page {
    let page = Page::new();
    let zh = matches!(
        crate::i18n::current(),
        crate::i18n::Language::ZhCn | crate::i18n::Language::ZhHk | crate::i18n::Language::ZhTw
    );
    let shot = |en: &'static [u8], chinese: &'static [u8]| if zh { chinese } else { en };

    page.figure(
        shot(SHOT_MAIN_EN, SHOT_MAIN_ZH),
        "Main window: two panels, path bars, menus, toolbars and status bars.",
    );
    page.figure(
        shot(SHOT_DRAG_EN, SHOT_DRAG_ZH),
        "Drag and drop: right-drag local files or folders to choose Copy here or Move here; Shift-drag moves them.",
    );
    page.figure(
        shot(SHOT_ARCHIVE_EN, SHOT_ARCHIVE_ZH),
        "Archives: open and browse an archive inside a panel; extract, test or edit its entries.",
    );
    page.figure(
        shot(SHOT_CONFLICT_EN, SHOT_CONFLICT_ZH),
        "File operations: copying onto an existing file asks Overwrite, Rename or Cancel before writing.",
    );
    page.figure(
        shot(SHOT_OPTIONS_EN, SHOT_OPTIONS_ZH),
        "Options: file manager menus, 7-Zip engine, folders, editor, settings and language; Settings clears the recent archives list.",
    );
    page
}

fn archives() -> Page {
    let page = Page::new();

    page.heading("Browsing archives");
    page.bullet(
        "7z, zip, tar, rar, iso, cab, wim, gz, bz2 and xz archives open inside the \
         panel. Any volume of a split set (.001, .z01, .rNN, .partN.rar) can be \
         opened; a missing volume offers a dialog to pick the first volume.",
    );
    page.bullet(
        "Nested archives open read-only and are extracted to a cache on demand (up to \
         2 GiB). F4 edits a file inside a writable archive and writes it back with a \
         check and a .bak copy; split and nested archives are read-only.",
    );

    page.heading("Extracting archives");
    page.bullet(
        "Extract Here writes into the folder the archive sits in, Extract to Folder \
         into a folder named after the archive, and Extract files... asks for the \
         target, the overwrite mode, the path mode, a mask and the password.",
    );
    page.bullet(
        "The overwrite modes are: overwrite the files on disk, skip them, rename the \
         extracted files, or rename the files already there.",
    );
    page.bullet(
        "Ask before overwrite reads the archive first and asks about every file that \
         already exists in the target folder; each one can be overwritten, renamed \
         or skipped, and the check box spreads the same answer over the files that \
         are left.  The files such an answer left alone are reported once the whole \
         extraction has finished; Tools > Options > Settings can turn that report \
         off.",
    );

    page.heading("Creating");
    page.bullet(
        "Add to Archive... compresses the selection: name and format, level, method, \
         dictionary, word size, threads, solid block, volumes, update mode, path \
         mode, delete the sources, AES-256 with encrypted file names, and extra \
         parameters.",
    );
    page.bullet(
        "Add to .7z and Add to .zip skip the dialog and name the archive after the first item.",
    );
    page.bullet("Files copied or dragged onto a panel that shows an archive are added to it.");

    page.heading("Changing an archive");
    page.bullet(
        "Delete moves files to the trash; Shift+Delete, or Shift with the toolbar \
         Delete button, removes them from the disk after a confirmation.  Inside an \
         archive, Delete asks for confirmation and removes the entry, Rename (F2) \
         renames one, Create Folder (F7) adds a folder. The engine writes the change \
         into archives of a writable format such as 7z, zip, tar and wim.",
    );

    page.heading("Testing, hashes, volumes");
    page.bullet(
        "Test Archive runs the engine's test over every selected archive. Split \
         file... cuts a file into .001, .002, ... volumes and Combine files... joins \
         them back, naming the volume it misses.",
    );
    page.bullet("Link... creates a symbolic or hard link next to the selected file.");
    page.bullet(
        "File > CRC SHA computes CRC32, CRC64, XXH64, MD5, SHA1, SHA256, SHA384, \
         SHA512, SHA3-256 or BLAKE2sp for the selected local files; archive entries \
         must be extracted first.",
    );

    page.heading("File manager context menu");
    page.bullet(
        "In Nautilus (GNOME Files) and Dolphin the zipbox submenu appears when you \
         right-click files, folders or archives; install or remove it under Tools > \
         Options > File manager. Archives get Open archive, Extract Here, Extract to \
         Folder, Extract files... and Test archive.",
    );
    page.bullet(
        "Any file or folder can be packed with Add to Archive..., Add to \".7z\" or \
         Add to \".zip\"; the quick entries name the archive after the first selected \
         item and skip the dialog.",
    );
    page.bullet(
        "For a single file the CRC SHA submenu calculates checksums, writes a SHA-256 \
         file (file.sha256) or tests a checksum file alongside it. When a menu action \
         hits an existing target it asks whether to overwrite, rename or skip, and \
         lists skipped files at the end.",
    );
    page
}

fn shortcuts() -> Page {
    let page = Page::new();
    page.body("The keys of the file lists work on the active panel; the menus show their key on the right.");

    let groups: &[(&str, &[(&str, &str)])] = &[
        (
            "Panels and navigation",
            &[
                ("Enter", "Open the item under the cursor"),
                ("Ctrl+O", "Open an archive"),
                ("Ctrl+PgDn", "Open the folder inside the archive"),
                ("Backspace / Ctrl+PgUp", "One level up; leave the archive"),
                ("Tab", "Focus the other panel"),
                ("F9", "One panel / two panels"),
                ("Ctrl+L", "Type into the active path bar"),
                ("Alt+F1 / Alt+F2", "Type into the left / right path bar"),
                ("Alt+Up", "Show this folder in the other panel"),
                (
                    "Alt+Left / Alt+Right",
                    "Open the cursor item in the other panel",
                ),
                ("Alt+0 ... Alt+9", "Go to a Favorites slot"),
                ("Alt+Shift+0 ... Alt+Shift+9", "Store the folder in a slot"),
            ],
        ),
        (
            "Files and folders",
            &[
                ("F2", "Rename"),
                ("F3", "View"),
                ("F4", "Edit; Shift+F4 creates a file"),
                ("F5", "Copy To..."),
                ("F6", "Move To..."),
                ("F7", "Create Folder"),
                (
                    "Delete",
                    "Move to the trash; in an archive, remove the entry",
                ),
                ("Shift+Delete", "Delete permanently (asks for confirmation)"),
                ("Alt+Enter", "Properties"),
                ("Ctrl+N", "Create File"),
                ("Ctrl+C / Ctrl+Insert", "Copy"),
                ("Ctrl+X", "Cut"),
                ("Ctrl+V / Shift+Insert", "Paste"),
                ("Alt+F12", "Folders History..."),
            ],
        ),
        (
            "Selection",
            &[
                ("Ctrl+A", "Select All"),
                ("Num+", "Select by mask"),
                ("Num-", "Deselect by mask"),
                ("Num*", "Invert Selection"),
                ("Shift+Num+ / Shift+Num-", "Select all / deselect all"),
                ("Alt+Num+ / Alt+Num-", "Select / deselect by type"),
            ],
        ),
        (
            "Views and sorting",
            &[
                (
                    "Ctrl+1 ... Ctrl+4",
                    "Large icons, small icons, list, details",
                ),
                (
                    "Ctrl+F3 ... Ctrl+F7",
                    "Sort by name, type, date, size, unsorted",
                ),
                ("Ctrl+H", "Show Hidden Files"),
                ("Ctrl+R", "Refresh"),
                ("F1", "This help window"),
            ],
        ),
        (
            "Window",
            &[
                (
                    "Alt+F E V A T H",
                    "Open the File, Edit, View, Favorites, Tools, Help menu",
                ),
                ("Ctrl+W", "Close the window"),
            ],
        ),
    ];

    for (heading, rows) in groups {
        page.heading(heading);
        let grid = gtk::Grid::builder()
            .column_spacing(24)
            .row_spacing(3)
            .build();
        for (row, (key, action)) in rows.iter().enumerate() {
            let key_label = gtk::Label::new(Some(*key));
            key_label.set_xalign(0.0);
            key_label.add_css_class("monospace");

            let action_label = gtk::Label::new(Some(t(action).as_str()));
            action_label.set_xalign(0.0);
            action_label.set_hexpand(true);

            grid.attach(&key_label, 0, row as i32, 1, 1);
            grid.attach(&action_label, 1, row as i32, 1, 1);
        }
        page.column.append(&grid);
    }
    page
}

fn command_line() -> Page {
    let page = Page::new();
    page.body(
        "The program is a file manager first; the actions below let the file manager \
         menus and scripts work without a window. They report on the terminal and \
         set the exit code.",
    );

    page.heading("Syntax");
    page.command("zipbox [PATH...]");
    page.command("zipbox [--password PW] ACTION [PATH...]");

    page.heading("Actions");
    for (command, text) in [
        (
            "--extract-here PATHS",
            "extract into the folder the archive sits in",
        ),
        (
            "--extract-to-name PATHS",
            "extract each archive into a folder of its own",
        ),
        ("--extract-dialog PATHS", "extract with the dialog"),
        ("--test PATHS", "test the archives"),
        ("--add-dialog PATHS", "open \"Add to Archive\" over PATHS"),
        (
            "--add-quick 7z|zip PATHS",
            "compress into PATHS[0].7z or .zip",
        ),
        ("--open PATH", "show PATH in the window"),
        ("--crc METHOD PATHS", "print the checksums"),
        (
            "--crc-save METHOD PATHS",
            "write <file>.<method> next to each file",
        ),
        (
            "--crc-check PATHS",
            "verify the .sha256/.md5 files in PATHS",
        ),
        ("--menu", "the dialogs of a file manager menu"),
        ("--help", "this list"),
        ("--version", "print the version"),
    ] {
        page.command_pair(command, text);
    }

    page.bullet(
        "Put --password PW before an action to supply the archive password without \
         being asked.",
    );
    page.bullet(
        "With --menu, a target file that already exists is listed in a dialog \
         first; every file can be overwritten, renamed or skipped, and the files \
         an answer left alone are listed when the run is over.",
    );

    page.heading("Hash methods");
    page.command("CRC32 CRC64 XXH64 MD5 SHA1 SHA256 SHA384 SHA512 SHA3-256 BLAKE2sp");

    page.heading("Example");
    page.command("zipbox --extract-here ~/Downloads/*.7z");
    page.command("zipbox --crc SHA256 ~/Downloads/photo.7z");

    page.heading("Environment");
    page.bullet("SEVENZIP_GUI_BINARY overrides the engine the search finds.");
    page.bullet(
        "ZS_LANG (de, en, es, fi, fr, it, ja, ko, nl, pl, pt, ru, sv, vi, zh_CN, \
         zh_HK, zh_TW) overrides the language of the settings.",
    );
    page.bullet("XDG_CONFIG_HOME moves the settings away from ~/.config.");
    page
}

fn troubleshooting() -> Page {
    let page = Page::new();

    page.heading("The 7-Zip engine was not found");
    page.body(
        "Every archive operation runs through the 7-Zip command line tool. The .deb \
         carries its own copy in /usr/lib/zipbox/7zz; otherwise install it (sudo apt \
         install 7zip) or set the path under Tools > Options > 7-Zip.",
    );

    page.heading("A password is asked");
    page.body(
        "Encrypted archives ask once per command. The actions of the file manager \
         menus open their own password window, because a dialog behind other windows \
         is easy to miss.",
    );

    page.heading("Where the settings live");
    page.body(
        "The settings are ~/.config/zipbox/config.toml (folders, view modes, sort \
         order, toolbars, editor, language) and ~/.config/zipbox/favorites. Deleting \
         them restores the defaults.",
    );

    page.heading("Temporary files");
    page.body(
        "Entries dragged out of an archive are unpacked into a temporary folder under \
         /tmp and removed when the drag ends.",
    );
    page.bullet(
        "Tools > Delete Temporary Files removes temporary files zipbox left under \
         /tmp, such as extracted viewers, drag staging and update downloads.",
    );

    page.heading("Options and feedback");
    page.bullet(
        "Tools > Options > File manager installs or removes the Nautilus and Dolphin \
         menus for the current user or all users.",
    );
    page.bullet(
        "Help > Send Feedback opens a copyable report about the program and the \
         system, with links to the Gitee and GitHub issue pages.",
    );

    page.heading("The language");
    page.body(
        "Tools > Options > Language switches the interface language: Simplified \
         Chinese, Traditional Chinese (Hong Kong and Taiwan), Dutch, English, \
         Finnish, French, German, Italian, Japanese, Korean, Polish, Portuguese, \
         Russian, Spanish, Swedish and Vietnamese; the program restarts itself to \
         apply the change.",
    );

    page.heading("Snap and Flatpak");
    page.bullet(
        "Snap file manager menus need the personal-files interface. Connect it \
         first: sudo snap connect zipbox:dot-local-share-file-managers",
    );
    page.bullet(
        "External drives in the snap need the removable-media interface: sudo \
         snap connect zipbox:removable-media",
    );

    page.heading("Updates");
    page.body(
        "Help > Check for Updates... reads the newest release from the project page \
         on Gitee. When it is newer, the window shows its release notes and can \
         download the package. A copy installed from the .deb asks for the \
         administrator password and installs it; a copy installed in any other way \
         only downloads the package and opens it; a copy installed as a snap opens \
         the App Center instead, because a snap cannot install packages. Check Again \
         asks the server again without closing the window. The start-up check is \
         turned on in Tools > Options > Settings and runs at most once a day.",
    );
    page.body("The update check queries Gitee and GitHub and uses whichever mirror answers.");
    page
}

/// About: the program, its licence and the engine it drives.
pub fn show_about(parent: &gtk::ApplicationWindow) {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("About zipbox"))
        .default_width(480)
        .resizable(false)
        .build();

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 12);
    outer.set_margin_top(24);
    outer.set_margin_bottom(20);
    outer.set_margin_start(24);
    outer.set_margin_end(24);

    let header = gtk::Box::new(gtk::Orientation::Vertical, 4);
    header.set_halign(gtk::Align::Center);

    let icon = {
        let theme = gtk::IconTheme::for_display(&gtk::prelude::WidgetExt::display(parent));
        if theme.has_icon("zipbox") {
            gtk::Image::from_icon_name("zipbox")
        } else {
            gtk::Image::from_icon_name("package-x-generic")
        }
    };
    icon.set_pixel_size(72);
    icon.set_halign(gtk::Align::Center);
    header.append(&icon);

    let title = gtk::Label::new(None);
    title.set_markup(&format!(
        "<span size=\"x-large\" weight=\"bold\">zipbox {}</span>",
        env!("CARGO_PKG_VERSION")
    ));
    title.set_halign(gtk::Align::Center);
    title.set_margin_top(6);
    header.append(&title);

    let tagline = gtk::Label::new(Some(&t(
        "A 7-Zip File Manager for Linux, built with GTK4 and Rust.\nCompression is done by the official 7-Zip command line tool.",
    )));
    tagline.set_justify(gtk::Justification::Center);
    tagline.set_wrap(true);
    tagline.set_halign(gtk::Align::Center);
    tagline.add_css_class("dim-label");
    header.append(&tagline);
    outer.append(&header);

    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let engine_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let engine_heading = gtk::Label::new(Some(&t("7-Zip engine")));
    engine_heading.set_halign(gtk::Align::Center);
    engine_heading.add_css_class("dim-label");
    engine_box.append(&engine_heading);
    match zs_engine::job::Engine::detect() {
        Ok(engine) => {
            let version = engine.version().unwrap_or_else(|_| t("unknown"));
            let line = format!("{} ({})", engine.path().display(), version);
            let label = gtk::Label::new(Some(&line));
            label.set_halign(gtk::Align::Center);
            label.set_justify(gtk::Justification::Center);
            label.set_wrap(true);
            label.set_selectable(true);
            label.add_css_class("monospace");
            engine_box.append(&label);
        }
        Err(_) => {
            let label = gtk::Label::new(Some(&t("7-Zip engine not found")));
            label.set_halign(gtk::Align::Center);
            label.set_wrap(true);
            engine_box.append(&label);
        }
    }
    outer.append(&engine_box);

    let links = gtk::Box::new(gtk::Orientation::Vertical, 2);
    links.set_halign(gtk::Align::Center);
    for page in [
        "https://gitee.com/syukugai/zipbox",
        "https://github.com/syukugai/zipbox",
    ] {
        let home = gtk::LinkButton::with_label(page, page);
        home.set_halign(gtk::Align::Center);
        links.append(&home);
    }
    let contact = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    contact.set_halign(gtk::Align::Center);
    contact.set_margin_top(6);
    let contact_label = gtk::Label::new(Some(&t("Contact:")));
    contact_label.add_css_class("dim-label");
    contact.append(&contact_label);
    contact.append(&gtk::LinkButton::with_label(
        "mailto:syukugai@hotmail.com",
        "syukugai@hotmail.com",
    ));
    links.append(&contact);
    outer.append(&links);

    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let credits = gtk::Box::new(gtk::Orientation::Vertical, 2);
    credits.set_halign(gtk::Align::Center);
    for text in [
        "7-Zip is created by Igor Pavlov.",
        "Licensed under the MIT license.",
    ] {
        let label = gtk::Label::new(Some(&t(text)));
        label.set_halign(gtk::Align::Center);
        label.set_justify(gtk::Justification::Center);
        label.set_wrap(true);
        label.add_css_class("dim-label");
        credits.append(&label);
    }
    outer.append(&credits);

    let ok = gtk::Button::with_label(&t("OK"));
    ok.set_halign(gtk::Align::End);
    ok.set_margin_top(2);
    ok.add_css_class("suggested-action");
    {
        let window = window.clone();
        ok.connect_clicked(move |_| window.close());
    }
    outer.append(&ok);

    window.set_child(Some(&outer));
    window.set_default_widget(Some(&ok));
    escape_closes(&window);
    window.present();
    ok.grab_focus();
}

/// Esc closes the window, like the close button.
fn escape_closes(window: &gtk::Window) {
    let keys = gtk::EventControllerKey::new();
    let window_clone = window.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            window_clone.close();
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_help_screenshots_are_png() {
        for png in [
            SHOT_MAIN_EN,
            SHOT_MAIN_ZH,
            SHOT_ARCHIVE_EN,
            SHOT_ARCHIVE_ZH,
            SHOT_DRAG_EN,
            SHOT_DRAG_ZH,
            SHOT_CONFLICT_EN,
            SHOT_CONFLICT_ZH,
            SHOT_OPTIONS_EN,
            SHOT_OPTIONS_ZH,
        ] {
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.len() > 1_000);
        }
    }
}
