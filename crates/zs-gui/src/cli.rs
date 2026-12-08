//! Command line actions for the file manager menus.
//!
//! The Dolphin service menu and the Nautilus extension call the binary
//! with `--extract-here`, `--test` and friends.  These run without a
//! window: they talk to the 7-Zip engine directly and report on the
//! terminal, which is what the file manager shows in its own output.

use gtk4::prelude::*;
use std::path::{Path, PathBuf};
use zs_engine::job::Engine;
use zs_engine::{ExtractRequest, OverwriteMode, SimpleRequest};

/// The actions the file manager menus use.  Anything else starts the GUI.
pub enum Action {
    ExtractHere(Vec<PathBuf>),
    /// The file manager's "Extract to..." - same as Extract Here for
    /// now, since the dialog would need a GUI.
    ExtractDialog(Vec<PathBuf>),
    /// "Extract to \"name\\\"": each archive into a folder of its own.
    ExtractToName(Vec<PathBuf>),
    Test(Vec<PathBuf>),
    Crc {
        method: String,
        paths: Vec<PathBuf>,
    },
    /// "SHA-256 -> file.sha256": write the hash next to the file.
    CrcSave {
        method: String,
        paths: Vec<PathBuf>,
    },
    /// "Checksum : Test": verify the hash files next to the files.
    CrcCheck(Vec<PathBuf>),
    /// Asks for a password in a window of its own and prints it.  The
    /// file manager menus use it: their own dialogs are easy to miss
    /// behind other windows.  The text is shown above the entry.
    AskPassword(String),
    /// Shows a message in a window of its own: the result of a menu
    /// action, which has no window to report in.
    Report {
        error: bool,
        text: String,
    },
    /// The file manager's "Add to archive...": the dialog of the
    /// program over the paths, and the compression it confirms.
    AddDialog(Vec<PathBuf>),
    /// The quick "Add to archive.7z" / ".zip" of the file manager menu:
    /// no dialog, the paths go into an archive named after the first.
    AddQuick {
        format: String,
        paths: Vec<PathBuf>,
    },
    /// Open a path in the GUI.
    Open(PathBuf),
}

/// Reads the arguments as an action.  Returns `None` when the command
/// line is not an action, which means "start the GUI".  A leading
/// `--password <pw>` is consumed and handed back: the file manager
/// prompts for it when an archive turns out to be encrypted.
pub fn parse(args: &[String]) -> Option<(Action, String, bool)> {
    let mut password = String::new();
    let mut menu_ui = false;
    let mut rest_all: &[String] = args;
    loop {
        match rest_all.first().map(|s| s.as_str()) {
            Some("--password") => {
                password = rest_all.get(1)?.clone();
                rest_all = &rest_all[2..];
            }
            Some("--menu") => {
                menu_ui = true;
                rest_all = &rest_all[1..];
            }
            _ => break,
        }
    }
    let action = parse_action(rest_all)?;
    Some((action, password, menu_ui))
}

fn parse_action(args: &[String]) -> Option<Action> {
    let (first, rest) = args.split_first()?;
    match first.as_str() {
        "--extract-here" | "-e" => Some(Action::ExtractHere(paths(rest))),
        "--extract-dialog" => Some(Action::ExtractDialog(paths(rest))),
        "--extract-to-name" => Some(Action::ExtractToName(paths(rest))),
        "--test" | "-t" => Some(Action::Test(paths(rest))),
        "--add-dialog" => Some(Action::AddDialog(paths(rest))),
        "--add-quick" => {
            // The format comes first ("7z", "zip"), then the paths.
            let (format, rest) = rest.split_first()?;
            Some(Action::AddQuick {
                format: format.clone(),
                paths: paths(rest),
            })
        }
        "--open" => Some(Action::Open(PathBuf::from(rest.first()?))),
        "--crc" | "-h" => {
            let (method, files) = rest.split_first()?;
            Some(Action::Crc {
                method: method.clone(),
                paths: paths(files),
            })
        }
        "--crc-save" => {
            let (method, files) = rest.split_first()?;
            Some(Action::CrcSave {
                method: method.clone(),
                paths: paths(files),
            })
        }
        "--crc-check" => Some(Action::CrcCheck(paths(rest))),
        "--ask-password" => Some(Action::AskPassword(rest.join(" "))),
        "--report" => {
            let error = rest.first().map(|s| s == "--error").unwrap_or(false);
            let start = if error { 1 } else { 0 };
            Some(Action::Report {
                error,
                text: rest.get(start..).unwrap_or(&[]).join(" "),
            })
        }
        _ => None,
    }
}

fn paths(rest: &[String]) -> Vec<PathBuf> {
    rest.iter().map(PathBuf::from).collect()
}

/// Runs an action to completion.  The return value becomes the exit code.
/// Centers a window on the screen and gives it the keyboard, after it
/// has been presented.
///
/// GTK4 left window placement to the window manager, and the window
/// manager puts an ordinary window wherever it likes and does not have
/// to hand it the keyboard - a dialog can be up while the typing still
/// goes to whatever was used before, which is the worst thing that can
/// happen to a password box.  Both are settled on the X11 level by
/// hand: the symbols are looked up at run time, so a build for Wayland
/// keeps the defaults.
fn center(window: &gtk4::Window) {
    // Let the window map and lay out before it is measured and moved.
    while gtk4::glib::MainContext::default().iteration(false) {}

    let display = <gtk4::Window as gtk4::prelude::WidgetExt>::display(window);
    let geometry = display
        .monitors()
        .item(0)
        .and_downcast::<gtk4::gdk::Monitor>()
        .map(|monitor| monitor.geometry());
    let Some(geometry) = geometry else {
        return;
    };

    {
        type GetXid = extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_ulong;
        type GetXdisplay = extern "C" fn(*mut std::ffi::c_void) -> *mut std::ffi::c_void;
        type MoveWindow = extern "C" fn(
            *mut std::ffi::c_void,
            std::ffi::c_ulong,
            std::ffi::c_int,
            std::ffi::c_int,
        );
        type Flush = extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int;

        type GetGeometry = extern "C" fn(
            *mut std::ffi::c_void,
            std::ffi::c_ulong,
            *mut std::ffi::c_ulong,
            *mut std::ffi::c_int,
            *mut std::ffi::c_int,
            *mut u32,
            *mut u32,
            *mut u32,
            *mut u32,
        ) -> std::ffi::c_int;
        extern "C" {
            fn dlsym(
                handle: *mut std::ffi::c_void,
                symbol: *const std::ffi::c_char,
            ) -> *mut std::ffi::c_void;
        }

        fn find<T>(name: &std::ffi::CStr) -> Option<T> {
            let pointer = unsafe { dlsym(std::ptr::null_mut(), name.as_ptr()) };
            if pointer.is_null() {
                return None;
            }
            Some(unsafe { std::mem::transmute_copy(&pointer) })
        }

        let (Some(get_xid), Some(get_xdisplay), Some(move_window), Some(flush), Some(get_geometry)) = (
            find::<GetXid>(c"gdk_x11_surface_get_xid"),
            find::<GetXdisplay>(c"gdk_x11_display_get_xdisplay"),
            find::<MoveWindow>(c"XMoveWindow"),
            find::<Flush>(c"XFlush"),
            find::<GetGeometry>(c"XGetGeometry"),
        ) else {
            return;
        };

        let Some(surface) = window.surface() else {
            return;
        };
        let surface_ptr: *mut gtk4::gdk::ffi::GdkSurface = gtk4::glib::translate::ToGlibPtr::<
            *mut gtk4::gdk::ffi::GdkSurface,
        >::to_glib_none(&surface)
        .0;
        let xid = get_xid(surface_ptr.cast());
        let display_ptr: *mut gtk4::gdk::ffi::GdkDisplay = gtk4::glib::translate::ToGlibPtr::<
            *mut gtk4::gdk::ffi::GdkDisplay,
        >::to_glib_none(&display)
        .0;
        let xdisplay = get_xdisplay(display_ptr.cast());
        if xid == 0 || xdisplay.is_null() {
            return;
        }

        // The real size of the mapped window, straight from X.
        let mut root = 0;
        let mut wx = 0;
        let mut wy = 0;
        let mut width = 0;
        let mut height = 0;
        let mut border = 0;
        let mut depth = 0;
        get_geometry(
            xdisplay,
            xid,
            &mut root,
            &mut wx,
            &mut wy,
            &mut width,
            &mut height,
            &mut border,
            &mut depth,
        );

        let x = geometry.x() + (geometry.width() - width as i32) / 2;
        let y = geometry.y() + (geometry.height() - height as i32) / 2;
        move_window(xdisplay, xid, x, y);
        flush(xdisplay);
    }

    // Raise the window and give it the keyboard through GDK: the raw
    // XSetInputFocus fails hard on a window that is not mapped yet,
    // while the toolkit settles both for itself.
    use gtk4::glib::object::Cast;
    if let Some(surface) = window.surface() {
        if let Ok(toplevel) = surface.downcast::<gtk4::gdk::Toplevel>() {
            toplevel.present(&gtk4::gdk::ToplevelLayout::new());
            toplevel.focus(0);
        }
    }
}

/// The numbers of the extraction window.  They live behind a shared
/// handle because the clock that ticks them must reach them even while
/// the password box holds up the work.
struct Stats {
    started: std::cell::Cell<std::time::Instant>,
    percent: std::cell::Cell<i32>,
    total: std::cell::Cell<u64>,
    files: std::cell::Cell<u32>,
    errors: std::cell::Cell<u32>,
    /// The work is over: the clock stops where it stands.
    frozen: std::cell::Cell<bool>,
}

/// The fields of the window: what has been done on the left, what it is
/// doing on the right - the layout of the Windows progress window.
#[derive(Clone)]
struct Fields {
    elapsed: gtk4::Label,
    remain: gtk4::Label,
    files: gtk4::Label,
    errors_title: gtk4::Label,
    errors: gtk4::Label,
    total: gtk4::Label,
    speed: gtk4::Label,
    processed: gtk4::Label,
    bar: gtk4::ProgressBar,
}

/// The window of one extraction, laid out like the progress window of
/// the Windows 7-Zip: the title carries the percentage and the archive,
/// the fields say what has been done and what is left, the record lists
/// the failures the way the Windows program numbers them, and the
/// buttons are its buttons - to the background, pause, cancel, and
/// close when the work is over.
struct ExtractWindow {
    window: gtk4::Window,
    fields: Fields,
    record: gtk4::TextView,
    record_scroll: gtk4::ScrolledWindow,
    pause: gtk4::Button,
    background: gtk4::Button,
    cancel: gtk4::Button,
    token: zs_engine::job::CancelToken,
    /// Once the work is over the Cancel button becomes Close (C), and
    /// what it does changes with it.
    finished: std::rc::Rc<std::cell::Cell<bool>>,
    /// The record holds something to read even though the work worked:
    /// keep the window up for it.
    keep: std::cell::Cell<bool>,
    stats: std::rc::Rc<Stats>,
    path: std::cell::RefCell<String>,
    last_file: std::cell::RefCell<String>,
}

impl ExtractWindow {
    fn new() -> ExtractWindow {
        let window = gtk4::Window::builder()
            .title(t("Extracting"))
            .default_width(580)
            .resizable(false)
            .build();

        let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        outer.set_margin_top(10);
        outer.set_margin_bottom(10);
        outer.set_margin_start(12);
        outer.set_margin_end(12);

        // The numbers, in the two columns of the Windows window.  The
        // values hug the column after them, like the numbers there.
        let grid = gtk4::Grid::new();
        grid.set_column_spacing(36);
        grid.set_row_spacing(2);
        let field = |row: i32, column: i32, key: &str| -> (gtk4::Label, gtk4::Label) {
            let name = gtk4::Label::new(Some(key));
            name.set_xalign(0.0);
            let value = gtk4::Label::new(None);
            value.set_xalign(1.0);
            value.set_hexpand(true);
            grid.attach(&name, column, row, 1, 1);
            grid.attach(&value, column + 1, row, 1, 1);
            (name, value)
        };
        let (_, elapsed) = field(0, 0, &t("Elapsed time:"));
        let (_, remain) = field(1, 0, &t("Remaining time:"));
        let (_, files) = field(2, 0, &t("Files:"));
        let (errors_title, errors) = field(3, 0, &t("Errors:"));
        let (_, total) = field(0, 2, &t("Total size:"));
        let (_, speed) = field(1, 2, &t("Speed:"));
        let (_, processed) = field(2, 2, &t("Processed:"));
        // The last two rows belong to compression.  Extraction leaves
        // them empty, the way the Windows window shows them.
        for (row, key) in [(3, t("Compressed size:")), (4, t("Ratio:"))] {
            let name = gtk4::Label::new(Some(&key));
            name.set_xalign(0.0);
            grid.attach(&name, 2, row, 1, 1);
        }
        outer.append(&grid);

        let bar = gtk4::ProgressBar::new();
        outer.append(&bar);

        // The record of failures: one numbered entry per error.  It
        // grows its frame with the first entry, the way the record of
        // the Windows window shows itself when there is something to
        // read, and stays bare while there is not.
        let record = gtk4::TextView::new();
        record.set_editable(false);
        record.set_cursor_visible(false);
        record.set_wrap_mode(gtk4::WrapMode::WordChar);
        let record_scroll = gtk4::ScrolledWindow::new();
        record_scroll.set_child(Some(&record));
        record_scroll.set_min_content_height(120);
        record_scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
        outer.append(&record_scroll);

        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        buttons.set_halign(gtk4::Align::End);
        let background = gtk4::Button::with_label(&t("Background (B)"));
        let pause = gtk4::Button::with_label(&t("Pause (P)"));
        let cancel = gtk4::Button::with_label(&t("Cancel"));
        buttons.append(&background);
        buttons.append(&pause);
        buttons.append(&cancel);
        outer.append(&buttons);

        let fields = Fields {
            elapsed,
            remain,
            files,
            errors_title,
            errors,
            total,
            speed,
            processed,
            bar,
        };

        window.set_child(Some(&outer));
        window.present();
        center(&window);

        let token = zs_engine::job::CancelToken::new();
        let finished = std::rc::Rc::new(std::cell::Cell::new(false));
        {
            // The work goes on behind the scenes; the window comes back
            // at the end when the record has something to read.
            let window = window.clone();
            background.connect_clicked(move |_| {
                window.set_visible(false);
            });
        }
        {
            let token = token.clone();
            let pause = pause.clone();
            pause.connect_clicked(move |button| {
                if token.is_paused() {
                    token.resume();
                    button.set_label(&t("Pause (P)"));
                } else {
                    token.pause();
                    button.set_label(&t("Resume (P)"));
                }
            });
        }
        {
            // Cancel while the work runs; once it is over the button is
            // Close (C) and closes the window instead.
            let token = token.clone();
            let window = window.clone();
            let finished = finished.clone();
            cancel.connect_clicked(move |_| {
                if finished.get() {
                    window.close();
                } else {
                    token.cancel();
                }
            });
        }
        {
            // The close button of the title bar is another way to say
            // Cancel while the work runs - the window then goes when the
            // work has stopped, not before.
            let token = token.clone();
            let finished = finished.clone();
            window.connect_close_request(move |_| {
                if finished.get() {
                    gtk4::glib::Propagation::Proceed
                } else {
                    token.cancel();
                    gtk4::glib::Propagation::Stop
                }
            });
        }

        let stats = std::rc::Rc::new(Stats {
            started: std::cell::Cell::new(std::time::Instant::now()),
            percent: std::cell::Cell::new(0),
            total: std::cell::Cell::new(0),
            files: std::cell::Cell::new(0),
            errors: std::cell::Cell::new(0),
            frozen: std::cell::Cell::new(false),
        });

        // The clock ticks by itself: the elapsed time keeps running even
        // while the password box has the work on hold, the way the clock
        // of the Windows window counts through the prompt.
        {
            let fields = fields.clone();
            let stats = stats.clone();
            gtk4::glib::timeout_add_seconds_local(1, move || {
                render(&fields, &stats);
                gtk4::glib::ControlFlow::Continue
            });
        }

        ExtractWindow {
            window,
            fields,
            record,
            record_scroll,
            pause,
            background,
            cancel,
            token,
            finished,
            keep: std::cell::Cell::new(false),
            stats,
            path: std::cell::RefCell::new(String::new()),
            last_file: std::cell::RefCell::new(String::new()),
        }
    }

    /// Starts the work on one archive: the title, the totals, the clock.
    fn start_archive(&self, path: &str, total: u64) {
        self.stats.started.set(std::time::Instant::now());
        self.stats.percent.set(0);
        self.stats.files.set(0);
        self.stats.total.set(total);
        *self.last_file.borrow_mut() = String::new();
        *self.path.borrow_mut() = path.to_string();
        self.fields.total.set_text(&if total > 0 {
            stat_size(total)
        } else {
            String::new()
        });
        self.tick(0);
    }

    /// The size of what is inside the archive, once it is known.
    fn set_total(&self, total: u64) {
        self.stats.total.set(total);
        self.fields.total.set_text(&stat_size(total));
    }

    /// A file is being written: it counts, and the numbers follow it.
    fn progress(&self, percent: i32, file: &str) {
        if self.last_file.borrow().as_str() != file {
            *self.last_file.borrow_mut() = file.to_string();
            self.stats.files.set(self.stats.files.get() + 1);
        }
        self.tick(percent);
    }

    /// The numbers of the window, and the title with them.
    fn tick(&self, percent: i32) {
        self.stats.percent.set(percent);
        render(&self.fields, &self.stats);
        let percent = percent.clamp(0, 100);
        self.window.set_title(Some(&format!(
            "{percent}% {} {}",
            t("Extracting"),
            self.path.borrow()
        )));
        while gtk4::glib::MainContext::default().iteration(false) {}
    }

    /// One numbered entry in the record of failures: what failed and
    /// what the engine said about it.
    fn log_error(&self, file: &str, message: &str) {
        self.stats.errors.set(self.stats.errors.get() + 1);
        let number = self.stats.errors.get();
        self.fields.errors_title.set_visible(true);
        self.fields.errors.set_visible(true);
        self.fields.errors.set_text(&number.to_string());
        self.record_scroll.set_has_frame(true);

        let mut text = format!("{number}  {file}\n");
        for line in message.lines().filter(|line| !line.trim().is_empty()) {
            text.push_str(&format!("  {}\n", t(line.trim())));
        }
        let buffer = self.record.buffer();
        let mut end = buffer.end_iter();
        buffer.insert(&mut end, &text);
        self.record.scroll_to_iter(&mut end, 0.0, false, 0.0, 0.0);
        while gtk4::glib::MainContext::default().iteration(false) {}
    }

    /// An informational entry in the record: the files an answer left
    /// alone.  The window stays up for it, like it does for errors.
    fn log_info(&self, paths: &[PathBuf]) {
        self.keep.set(true);
        self.record_scroll.set_has_frame(true);
        let mut text = format!(
            "{}\n",
            t("These files were not extracted because they already exist in the target folder:")
        );
        for path in paths {
            text.push_str(&format!("  {}\n", path.display()));
        }
        let buffer = self.record.buffer();
        let mut end = buffer.end_iter();
        buffer.insert(&mut end, &text);
        self.record.scroll_to_iter(&mut end, 0.0, false, 0.0, 0.0);
        while gtk4::glib::MainContext::default().iteration(false) {}
    }

    fn was_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    fn token(&self) -> zs_engine::job::CancelToken {
        self.token.clone()
    }

    /// The work is over.  The record says what happened: with errors
    /// the window stays up with it - and the button becomes Close (C),
    /// which closes it - and the program waits for that, otherwise
    /// returning from `main` would take the window with it.  Without
    /// errors the window goes at once and the file manager takes over.
    fn finish(&self, keep: bool) {
        let keep = keep || self.keep.get();
        self.finished.set(true);
        if !self.was_cancelled() {
            // The Windows window ends at 100% whether the work went
            // well or not.
            self.tick(100);
        }
        self.stats.frozen.set(true);
        self.pause.set_visible(false);
        self.background.set_visible(false);
        self.cancel.set_label(&t("Close (C)"));
        if !keep {
            self.close();
            return;
        }
        self.window.set_visible(true);
        let loop_handle = gtk4::glib::MainLoop::new(None, false);
        {
            let loop_handle = loop_handle.clone();
            self.window.connect_close_request(move |_| {
                loop_handle.quit();
                gtk4::glib::Propagation::Proceed
            });
        }
        loop_handle.run();
    }

    fn close(&self) {
        self.window.set_visible(false);
        self.window.close();
        while gtk4::glib::MainContext::default().iteration(false) {}
    }
}

/// The numbers of the window, from the shared stats.
fn render(fields: &Fields, stats: &Stats) {
    if stats.frozen.get() {
        return;
    }
    let percent = stats.percent.get().clamp(0, 100) as u64;
    let elapsed = stats.started.get().elapsed().as_secs();
    let done = stats.total.get() * percent / 100;
    fields.bar.set_fraction(percent as f64 / 100.0);
    fields.elapsed.set_text(&clock_text(elapsed));
    fields
        .remain
        .set_text(&match (elapsed * 100).checked_div(percent) {
            Some(whole) => clock_text(whole.saturating_sub(elapsed)),
            None => String::new(),
        });
    fields.processed.set_text(&stat_size(done));
    fields.speed.set_text(&if done > 0 && elapsed > 0 {
        format!("{}/s", stat_size(done / elapsed))
    } else {
        String::new()
    });
    fields.files.set_text(&stats.files.get().to_string());
    fields.errors.set_text(&stats.errors.get().to_string());
}

/// `hh:mm:ss` for the clocks of the window.
fn clock_text(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

/// The sizes of the window, the way the Windows program shows them:
/// "869 MB", "512 bytes", "0".
fn stat_size(bytes: u64) -> String {
    if bytes == 0 {
        return "0".to_string();
    }
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024 && unit + 1 < UNITS.len() {
        value /= 1024;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{value} {}", UNITS[unit])
    }
}

/// The path in the title of the window, shortened in the middle the way
/// the Windows title bar shows it: "...Dow ... 4NT72l647C2C392.7z".
fn middle_elided(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = (max - 5) / 2;
    let head: String = chars[..keep].iter().collect();
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head} ... {tail}")
}

/// Brings the file manager to the front with `paths` selected.
///
/// The freedesktop `org.freedesktop.FileManager1.ShowItems` call is the
/// only portable way to select more than one item: Nautilus and Dolphin
/// both implement it, and their command line `--select` takes a single
/// file (Nautilus opens a window per name instead).  The command lines
/// stay as a fallback for a session without the D-Bus interface.
fn select_in_file_manager(paths: &[PathBuf]) {
    if !paths.is_empty() && show_items(paths) {
        return;
    }
    let Some(folder) = paths.first().and_then(|p| p.parent()) else {
        return;
    };
    // With one item the file managers' own --select works; with more it
    // does not select them all, so the folder alone is opened.
    if let [path] = paths {
        if std::process::Command::new("nautilus")
            .arg("--select")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            return;
        }
        if std::process::Command::new("dolphin")
            .arg("--select")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            return;
        }
    }
    let _ = std::process::Command::new("xdg-open")
        .arg(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// What an attempt produced: a message, or that a password is needed.
enum Attempt {
    Done(String),
    /// The user closed a prompt or cancelled the work: no further
    /// archive of a batch runs.
    Cancelled,
    NeedsPassword,
    Failed(String),
}

/// Runs an action to completion.  The return value becomes the exit code.
///
/// `menu_ui` is set when a file manager menu started the action: the
/// password prompt and the result are then shown in windows of the
/// program itself, and a wrong password is asked for again.  Without it
/// the action behaves like a plain command line tool: no windows, a
/// message on the terminal.
pub fn run(action: Action, password: &str, menu_ui: bool) -> i32 {
    // The dialogs need no engine; the prompt prints to stdout.
    match action {
        Action::AskPassword(message) => {
            return match ask_password(&message, None) {
                Some(answer) => {
                    println!("{answer}");
                    0
                }
                None => 1,
            };
        }
        Action::Report { error, text } => {
            show_message(&text, error);
            return 0;
        }
        // Hand the path to the GUI by running it again without the
        // action: the GUI is a separate process, and the window it
        // opens is the feedback - no message box next to it.
        Action::Open(path) => {
            let gui = std::env::current_exe().unwrap_or_else(|_| "zipbox".into());
            match std::process::Command::new(gui).arg(&path).spawn() {
                Ok(_) => return 0,
                Err(error) => {
                    finish(&format!("zipbox: {error}"), true, menu_ui);
                    return 1;
                }
            }
        }
        // "Add to archive...": the dialog asks for everything, and the
        // compression runs once it is confirmed.
        Action::AddDialog(paths) => {
            return add_dialog(&paths, menu_ui);
        }
        _ => {}
    }

    // Menu mode shows windows for the progress, the password and the
    // result, so the toolkit has to be up; without a display it falls
    // back to the plain command line behaviour.
    let menu_ui = menu_ui && gtk4::init().is_ok();

    let engine = match Engine::detect() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("zipbox: {error}");
            return 1;
        }
    };

    // The extraction opens its window at once and runs behind it; a
    // password is asked for inside the work and the box closes the
    // moment the user confirms, right or wrong - the record in the
    // window says what happened, the way the Windows program does.
    let extracts = matches!(
        action,
        Action::ExtractHere(_) | Action::ExtractToName(_) | Action::ExtractDialog(_)
    );
    let operation = if menu_ui && extracts {
        Some(ExtractWindow::new())
    } else {
        None
    };

    let mut password = password.to_string();
    // What the operation wrote, so the file manager can be asked to
    // select all of it once the whole batch is done.
    let mut produced: Vec<PathBuf> = Vec::new();
    let attempt = perform(
        &engine,
        &action,
        &mut password,
        operation.as_ref(),
        &mut produced,
    );
    // A compression has nothing to report on screen when it worked; only
    // a failure opens a window.  The archive it wrote is selected in the
    // file manager instead.
    let quiet_success = matches!(action, Action::AddQuick { .. });

    // A clean extraction goes back to the file manager, which raises
    // itself with the files selected; one with errors leaves the window
    // open so its record can be read.
    match attempt {
        Attempt::Done(text) => {
            match &operation {
                Some(window) => window.finish(false),
                None if quiet_success => {
                    // Menu mode: the operation itself is the feedback;
                    // the terminal still gets the line.
                    if !menu_ui {
                        println!("{}", text.trim());
                    }
                }
                None => finish(&text, false, menu_ui),
            }
            // Only now, with the work window out of the way, the file
            // manager is raised with everything the operation wrote.
            if menu_ui && !produced.is_empty() {
                produced.sort();
                produced.dedup();
                // A file that was just created may not be in the file
                // manager's model yet; without the wait the selection
                // lands nowhere for the archive a compression wrote.
                std::thread::sleep(std::time::Duration::from_millis(300));
                select_in_file_manager(&produced);
            }
            0
        }
        Attempt::Failed(text) => {
            match &operation {
                // The record in the window says what went wrong: the
                // window stays until the user has read it.
                Some(window) => window.finish(true),
                None => finish(&text, true, menu_ui),
            }
            1
        }
        Attempt::Cancelled => {
            // The user said no to a prompt or stopped the work.  The
            // window closes and the file manager is left alone: asking
            // it to select files now would undo the cancellation.
            match &operation {
                Some(window) => window.finish(false),
                None => println!("{}", t("Cancelled")),
            }
            0
        }
        Attempt::NeedsPassword => {
            // Only the command line reaches here: menu mode asks for the
            // password inside the work instead.
            eprintln!("zipbox: the archive needs a password; run again with --password <pw>");
            1
        }
    }
}

/// What a probe of an archive found: whether it wants a password, the
/// size of what is inside, and the names of the top-level entries the
/// extraction will write.  The last are what the file manager is asked
/// to select afterwards.
struct Probe {
    needs_password: bool,
    total: u64,
    roots: Vec<String>,
    /// The file and directory entries a whole-archive extraction writes.
    files: Vec<String>,
    dirs: Vec<String>,
}

/// Whether an archive accepts the password: a listing reads the headers
/// only and answers that in a moment.
fn probe(engine: &Engine, archive: &Path, password: &str) -> Probe {
    let mut request = zs_engine::args::ListRequest::new(archive);
    request.password = password.to_string();
    match engine.list(&request) {
        Ok(entries) => {
            // Entries can be encrypted while the header is not; they
            // need the password just the same.
            let needs_password = password.is_empty() && entries.iter().any(|entry| entry.encrypted);
            let roots = top_level_roots(entries.iter().map(|entry| entry.path.as_str()));
            let files = entries
                .iter()
                .filter(|entry| !entry.is_dir)
                .map(|entry| entry.path.clone())
                .collect();
            let dirs = entries
                .iter()
                .filter(|entry| entry.is_dir)
                .map(|entry| entry.path.clone())
                .collect();
            Probe {
                needs_password,
                total: entries.iter().map(|entry| entry.size).sum(),
                roots,
                files,
                dirs,
            }
        }
        Err(error) => Probe {
            needs_password: matches!(classify(&error.to_string()), Attempt::NeedsPassword),
            total: 0,
            roots: Vec::new(),
            files: Vec::new(),
            dirs: Vec::new(),
        },
    }
}

/// The top-level names an extraction writes: the first component of
/// every entry path, once each.  Steps above the target and empty names
/// are dropped - 7-Zip would not write them there either.
fn top_level_roots<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for path in paths {
        let first = path
            .trim_start_matches("./")
            .split(['/', '\\'])
            .find(|part| !part.is_empty() && *part != ".");
        let Some(root) = first else { continue };
        if root == ".." {
            continue;
        }
        if !roots.iter().any(|known| known == root) {
            roots.push(root.to_string());
        }
    }
    roots
}

/// Asks the session's file manager to show and select `paths` through
/// the standard `org.freedesktop.FileManager1` interface.
fn show_items(paths: &[PathBuf]) -> bool {
    use gtk4::gio;

    let uris: Vec<String> = paths
        .iter()
        .map(|path| gio::File::for_path(path).uri().to_string())
        .collect();
    if uris.is_empty() {
        return false;
    }
    let Ok(connection) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
        return false;
    };
    connection
        .call_sync(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1",
            "ShowItems",
            Some(&(uris, String::new()).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            None::<&gio::Cancellable>,
        )
        .is_ok()
}

fn t(text: &str) -> String {
    crate::i18n::t(text)
}

/// Shows the result in a window or on the terminal.
fn finish(text: &str, error: bool, menu_ui: bool) {
    let text = text.trim();
    if menu_ui {
        show_message(text, error);
    } else if error {
        eprintln!("zipbox: {text}");
    } else {
        println!("{text}");
    }
}

/// Runs one action once; the password may change along the way.
fn perform(
    engine: &Engine,
    action: &Action,
    password: &mut String,
    operation: Option<&ExtractWindow>,
    produced: &mut Vec<PathBuf>,
) -> Attempt {
    let mut out = String::new();
    macro_rules! push {
        ($text:expr) => {{
            out.push_str(&$text);
            out.push('\n');
        }};
    }

    match action {
        Action::ExtractHere(archives) | Action::ExtractDialog(archives) => {
            let mut failed = false;
            for archive in archives {
                let target = archive
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                match extract_into(engine, archive, &target, password, operation, produced) {
                    Attempt::Done(text) => push!(text),
                    Attempt::Failed(text) => {
                        push!(text);
                        failed = true;
                    }
                    other => return other,
                }
            }
            if failed {
                return Attempt::Failed(t("The extraction finished with errors"));
            }
        }
        Action::ExtractToName(archives) => {
            let mut failed = false;
            for archive in archives {
                let target = archive
                    .parent()
                    .map(|parent| {
                        parent.join(
                            archive
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .as_ref(),
                        )
                    })
                    .unwrap_or_else(|| PathBuf::from("extracted"));
                // Each archive goes into its own new folder; that folder
                // is what the file manager selects, not its contents.
                let mut top = Vec::new();
                match extract_into(engine, archive, &target, password, operation, &mut top) {
                    Attempt::Done(text) => {
                        produced.push(target.clone());
                        push!(text)
                    }
                    Attempt::Failed(text) => {
                        push!(text);
                        failed = true;
                    }
                    other => return other,
                }
            }
            if failed {
                return Attempt::Failed(t("The extraction finished with errors"));
            }
        }
        Action::Test(archives) => {
            for archive in archives {
                match test(engine, archive, password) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
            }
        }
        Action::AddQuick { format, paths } => {
            let Some(request) = add_request(format, paths) else {
                return Attempt::Failed("zipbox: nothing to add".to_string());
            };
            match compress_add(engine, &request) {
                Attempt::Done(text) => {
                    produced.push(request.archive.clone());
                    push!(text)
                }
                other => return other,
            }
        }
        // Handled in `run` before the engine is started.
        Action::AddDialog(_) => return Attempt::Failed("zipbox: nothing to do".to_string()),
        Action::Crc { method, paths } => {
            for path in paths {
                match crc(engine, method, path) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
            }
        }
        Action::CrcSave { method, paths } => {
            for path in paths {
                match crc_save(engine, method, path) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
            }
        }
        Action::CrcCheck(paths) => {
            for path in paths {
                match crc_check(engine, path) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
            }
        }
        Action::Open(path) => {
            // Hand the path to the GUI by running it again without the
            // action: the GUI is a separate process, and the window it
            // opens is the feedback.
            let gui = std::env::current_exe().unwrap_or_else(|_| "zipbox".into());
            let _ = std::process::Command::new(gui).arg(path).spawn();
        }
        Action::AskPassword(_) | Action::Report { .. } => {}
    }

    if out.is_empty() {
        Attempt::Done(t("Done"))
    } else {
        Attempt::Done(out.trim_end().to_string())
    }
}

/// A failure of the work: the record of the window takes it when there
/// is a window, the caller's report otherwise.
fn record_or_fail(operation: Option<&ExtractWindow>, archive: &Path, text: String) -> Attempt {
    match operation {
        Some(ui) => {
            ui.log_error(&archive.display().to_string(), &text);
            Attempt::Failed(t("The extraction finished with errors"))
        }
        None => Attempt::Failed(text),
    }
}

/// The record of one failed run, the way the Windows window lists it:
/// one numbered entry per error, with the file it happened to and what
/// the engine said about it.
/// Splits the engine's account of a failed run into record entries:
/// what failed, and what the engine said about it.  The summary block
/// at the end (`ERRORS:` with category names such as `Headers Error`)
/// is dropped: it names the engine's internal error classes and says
/// nothing a user can act on - the lines above already do.
fn split_failures(stderr: &str) -> Vec<(String, Vec<String>)> {
    let mut entries: Vec<(String, Vec<String>)> = Vec::new();
    let mut preamble: Vec<&str> = Vec::new();
    let mut summary = false;
    for line in stderr.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if line == "ERRORS:" || line == "WARNINGS:" {
            summary = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("ERROR: ") {
            // "ERROR: <message> : <file>" names the file it stopped on;
            // "ERROR: <path>" is the archive itself, and what follows
            // the line says what happened to it.
            summary = false;
            match rest.rsplit_once(" : ") {
                Some((message, file)) => {
                    entries.push((file.to_string(), vec![message.to_string()]))
                }
                None => entries.push((rest.to_string(), Vec::new())),
            }
        } else if summary {
            // One of the category lines of the summary block.
        } else if let Some((_, message)) = entries.last_mut() {
            message.push(line.to_string());
        } else {
            // Banner talk before the first error is not about the work.
            preamble.push(line);
        }
    }
    if entries.is_empty() {
        // Nothing the engine framed as an error: its whole account is
        // the entry.
        let text = preamble.join("\n");
        if !text.is_empty() {
            entries.push((String::new(), vec![text]));
        }
    }
    entries
}

/// One numbered entry per failure of `stderr` in the record of `ui`.
fn record_failures(ui: &ExtractWindow, archive: &Path, stderr: &str) {
    for (file, message) in split_failures(stderr) {
        let file = if file.is_empty() {
            archive.display().to_string()
        } else {
            file
        };
        ui.log_error(&file, &message.join("\n"));
    }
}

/// Asks what to do with the files that already exist.  The menu mode
/// has no application object to route the answer through, so a nested
/// main loop keeps the dialog alive until one of its buttons is pressed.
fn ask_conflicts(
    parent: &gtk4::Window,
    conflicts: Vec<String>,
) -> Option<Vec<(String, crate::jobs::ConflictAction)>> {
    type Answer = Option<Vec<(String, crate::jobs::ConflictAction)>>;
    let answer: std::rc::Rc<std::cell::RefCell<Answer>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let loop_handle = gtk4::glib::MainLoop::new(None, false);
    let answer_for = answer.clone();
    let loop_for = loop_handle.clone();
    let loop_cancel = loop_handle.clone();
    crate::dialogs::show_conflict_dialog_ui(
        parent,
        conflicts,
        move |actions| {
            *answer_for.borrow_mut() = Some(actions);
            loop_for.quit();
        },
        move || loop_cancel.quit(),
    );
    loop_handle.run();
    let answer = answer.borrow_mut().take();
    // Let the dialog finish closing before the extraction starts.
    while gtk4::glib::MainContext::default().iteration(false) {}
    answer
}

/// Extracts one archive into `target`, keeping the folder structure.
///
/// In menu mode the whole run happens behind the processing window:
/// the window opens before the work starts, and its record lists what
/// fails the way the progress window of the Windows program does.  A
/// password is asked for in a box over the window when the archive
/// needs one; the box closes the moment the user confirms - right or
/// wrong - so it never covers what happens next.  Files that already
/// exist are listed in a dialog first, one answer per file, and a skip
/// is reported in the record when the run is over.
fn extract_into(
    engine: &Engine,
    archive: &Path,
    target: &Path,
    password: &mut String,
    operation: Option<&ExtractWindow>,
    produced: &mut Vec<PathBuf>,
) -> Attempt {
    if !archive.is_file() {
        return record_or_fail(
            operation,
            archive,
            format!("zipbox: no such file: {}", archive.display()),
        );
    }
    if let Err(error) = std::fs::create_dir_all(target) {
        return record_or_fail(
            operation,
            archive,
            format!("zipbox: cannot create {}: {error}", target.display()),
        );
    }

    let Some(ui) = operation else {
        // The command line: no windows, the caller reports the result.
        let mut request = ExtractRequest::new(archive, target);
        request.restore_paths = true;
        request.overwrite = OverwriteMode::Overwrite;
        request.password = password.clone();
        let line = format!("{} -> {}", archive.display(), target.display());
        return match engine.extract(&request, &mut |_update| (), &Default::default()) {
            Ok(report) if report.output.exit_code == 0 => Attempt::Done(format!("{line}\n  done")),
            Ok(report) => match classify(&report.output.stderr) {
                Attempt::NeedsPassword => Attempt::NeedsPassword,
                _ => Attempt::Failed(format!("{line}\n{}", report.output.stderr.trim())),
            },
            Err(error) => match classify(&error.to_string()) {
                Attempt::NeedsPassword => Attempt::NeedsPassword,
                _ => Attempt::Failed(format!("{line}\n{error}")),
            },
        };
    };

    // The window opens with what is known about the archive; the size
    // inside it follows when the listing can read it.
    let display = archive.display().to_string();
    let mut listing = probe(engine, archive, password);
    let size = std::fs::metadata(archive)
        .map(|meta| meta.len())
        .unwrap_or(0);
    ui.start_archive(
        &middle_elided(&display, 40),
        if listing.total > 0 {
            listing.total
        } else {
            size
        },
    );

    // The archive needs a password: the box over the window takes it
    // and closes the moment the user confirms - right or wrong - and
    // the work goes on with what was typed.
    if listing.needs_password {
        match ask_password("", Some(&ui.window)) {
            Some(answer) => {
                *password = answer;
                listing = probe(engine, archive, password);
                if listing.total > 0 {
                    ui.set_total(listing.total);
                }
            }
            None => return Attempt::Cancelled,
        }
    }

    // Files that are already there: the menu cannot overwrite them
    // silently.  The per-file answers build the plan of this run.
    let mut plan = crate::jobs::ExtractPlan::default();
    let conflicts: Vec<String> = listing
        .files
        .iter()
        .filter(|entry| target.join(entry.as_str()).exists())
        .cloned()
        .collect();
    let mut skipped: Vec<PathBuf> = Vec::new();
    if !conflicts.is_empty() {
        let Some(actions) = ask_conflicts(&ui.window, conflicts) else {
            return Attempt::Cancelled;
        };
        plan = crate::jobs::plan_extraction(&listing.files, &listing.dirs, &actions, None);
        skipped = plan
            .skipped
            .iter()
            .map(|entry| target.join(entry))
            .collect();
    }

    // What is written is remembered so the file manager can be raised
    // with the files selected when the work is done.
    let cancel = ui.token();
    let mut written: Vec<PathBuf> = Vec::new();
    let mut last_file = String::new();
    let result = {
        let mut request = ExtractRequest::new(archive, target);
        request.restore_paths = true;
        request.overwrite = OverwriteMode::Overwrite;
        request.password = password.clone();

        let mut on_progress = |progress: &zs_engine::progress::Progress| {
            if progress.file != last_file {
                last_file = progress.file.clone();
                let name = progress.file.split('/').next().unwrap_or("");
                if !name.is_empty() {
                    let path = target.join(name);
                    if !written.contains(&path) {
                        written.push(path);
                    }
                }
            }
            ui.progress(progress.percent, &progress.file);
            if ui.was_cancelled() {
                cancel.cancel();
            }
        };
        crate::jobs::run_plan(engine, &request, &plan, &mut on_progress, &cancel)
    };

    if ui.was_cancelled() {
        return Attempt::Cancelled;
    }

    match result {
        Ok(()) => {
            // The file manager is asked to select everything that was
            // written: every top-level entry the listing announced, or
            // what the progress reports named when the listing could
            // not be read.
            if listing.roots.is_empty() {
                produced.extend(written);
            } else {
                produced.extend(listing.roots.iter().map(|root| target.join(root)));
            }
            if !skipped.is_empty() && crate::config::Config::load().warn_skipped {
                ui.log_info(&skipped);
            }
            Attempt::Done(String::new())
        }
        Err(error) => {
            // The record gets what the engine said about the files of
            // this run - the decorated error around it only repeats that
            // in other words and reads like a leftover.
            let raw = match &error {
                zs_engine::EngineError::CommandFailed { stderr, .. } => stderr.clone(),
                zs_engine::EngineError::OpenFailed(msg) => msg.clone(),
                zs_engine::EngineError::PasswordRequired(text) => text.clone(),
                other => other.to_string(),
            };
            record_failures(ui, archive, &raw);
            if !skipped.is_empty() && crate::config::Config::load().warn_skipped {
                ui.log_info(&skipped);
            }
            Attempt::Failed(t("The extraction finished with errors"))
        }
    }
}

/// Tests an archive and reports the result.
fn test(engine: &Engine, archive: &Path, password: &str) -> Attempt {
    if !archive.is_file() {
        return Attempt::Failed(format!("zipbox: no such file: {}", archive.display()));
    }
    let request = SimpleRequest {
        archive: archive.to_path_buf(),
        password: password.to_string(),
        ..SimpleRequest::default()
    };
    let line = format!("testing {} ... ", archive.display());
    match engine.test(&request) {
        Ok(output) => {
            if output.exit_code == 0 {
                Attempt::Done(format!("{line}OK"))
            } else {
                match classify(&output.stderr) {
                    Attempt::NeedsPassword => Attempt::NeedsPassword,
                    _ => Attempt::Failed(format!("{line}\n{}", output.stderr.trim())),
                }
            }
        }
        Err(error) => match classify(&error.to_string()) {
            Attempt::NeedsPassword => Attempt::NeedsPassword,
            _ => Attempt::Failed(format!("{line}\n{error}")),
        },
    }
}

/// Whether a failure is the archive asking for its password.
fn classify(text: &str) -> Attempt {
    let lower = text.to_ascii_lowercase();
    if lower.contains("password") || lower.contains("encrypted") {
        Attempt::NeedsPassword
    } else {
        Attempt::Failed(text.to_string())
    }
}

/// The request behind an add: the paths packed relative to the deepest
/// folder they share, the archive next to the first and named after it
/// the way the Windows shell menu names its quick archives.
fn add_request(format: &str, paths: &[PathBuf]) -> Option<zs_engine::CompressRequest> {
    let first = paths.first()?;
    let stem = first
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| first.to_string_lossy().into_owned());
    let folder = common_parent(paths)?;
    let mut request = zs_engine::CompressRequest::new(folder.join(format!("{stem}.{format}")));
    request.items = paths
        .iter()
        .filter_map(|path| {
            path.strip_prefix(&folder)
                .ok()
                .map(|relative| relative.to_string_lossy().into_owned())
        })
        .collect();
    request.working_dir = Some(folder);
    Some(request)
}

/// The deepest folder all the paths are in.
fn common_parent(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut common = paths.first()?.parent()?.to_path_buf();
    for path in &paths[1..] {
        let parent = path.parent().unwrap_or(path);
        while !parent.starts_with(&common) {
            common = common.parent()?.to_path_buf();
        }
    }
    Some(common)
}

/// Runs one confirmed add.
fn compress_add(engine: &Engine, request: &zs_engine::CompressRequest) -> Attempt {
    let line = format!(
        "compressing {} item(s) into {}",
        request.items.len(),
        request.archive.display()
    );
    match engine.compress(request, &mut |_update| (), &Default::default()) {
        Ok(_) => Attempt::Done(format!("{line}\n  done")),
        Err(error) => Attempt::Failed(format!("{line}\n{error}")),
    }
}

/// "Add to archive...": the dialog of the program over the paths, then
/// the compression it was confirmed with.  Cancelled, nothing happens.
fn add_dialog(paths: &[PathBuf], menu_ui: bool) -> i32 {
    let Some(request) = add_request("7z", paths) else {
        finish("zipbox: nothing to add", true, menu_ui);
        return 1;
    };
    if gtk4::init().is_err() {
        eprintln!("zipbox: cannot open the display");
        return 1;
    }

    let chosen: std::rc::Rc<std::cell::RefCell<Option<zs_engine::CompressRequest>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let loop_handle = gtk4::glib::MainLoop::new(None, false);
    let dialog = crate::compress_dialog::show_compress_dialog(
        None,
        request,
        std::rc::Rc::new({
            let chosen = chosen.clone();
            move |request| {
                *chosen.borrow_mut() = Some(request);
            }
        }),
    );
    {
        let loop_handle = loop_handle.clone();
        dialog.connect_close_request(move |_| {
            loop_handle.quit();
            gtk4::glib::Propagation::Proceed
        });
    }
    center(&dialog);
    loop_handle.run();

    // The dialog closes the moment it has served its purpose.
    dialog.set_visible(false);
    dialog.close();
    while gtk4::glib::MainContext::default().iteration(false) {}

    let Some(request) = chosen.borrow_mut().take() else {
        return 0;
    };
    let engine = match Engine::detect() {
        Ok(engine) => engine,
        Err(error) => {
            finish(&error.to_string(), true, menu_ui);
            return 1;
        }
    };
    match compress_add(&engine, &request) {
        Attempt::Done(text) => {
            if menu_ui {
                select_in_file_manager(std::slice::from_ref(&request.archive));
            } else {
                println!("{}", text.trim());
            }
            0
        }
        Attempt::Failed(text) => {
            finish(&text, true, menu_ui);
            1
        }
        // A compression never asks for a password: the dialog has its
        // own field for one.
        Attempt::NeedsPassword => 1,
        Attempt::Cancelled => 0,
    }
}

/// Computes and reports the hash of a file.
fn crc(engine: &Engine, method: &str, path: &Path) -> Attempt {
    if !path.is_file() {
        return Attempt::Failed(format!("zipbox: no such file: {}", path.display()));
    }
    let args: Vec<std::ffi::OsString> = vec![
        "h".into(),
        // 26.05 wants the method attached directly: -scrcSHA256.
        format!("-scrc{method}").into(),
        path.display().to_string().into(),
    ];
    let mut stdout = Vec::new();
    match engine.run_in(path.parent(), &args, |chunk| {
        stdout.extend_from_slice(chunk)
    }) {
        Ok(output) => {
            // 7-Zip prints a banner and a table; keep the lines that
            // carry the hash: a long run of hex digits.
            let stdout = String::from_utf8_lossy(&stdout);
            let mut hashes = String::new();
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let first = trimmed.split_whitespace().next().unwrap_or("");
                let is_hash = first.len() >= 8
                    && first.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
                    && first.chars().any(|c| c.is_ascii_alphanumeric());
                if is_hash {
                    hashes.push_str(trimmed);
                    hashes.push('\n');
                }
            }
            if output.exit_code == 0 && !hashes.is_empty() {
                Attempt::Done(hashes.trim_end().to_string())
            } else {
                Attempt::Failed(format!("zipbox: cannot hash {}", path.display()))
            }
        }
        Err(error) => Attempt::Failed(format!("zipbox: {}: {error}", path.display())),
    }
}

/// The hash of a file as `7zz h` prints it, or None.
fn hash_of(engine: &Engine, method: &str, path: &Path) -> Option<String> {
    // The engine runs in the folder of the file; a bare name has no
    // folder and would point the working directory nowhere.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let args: Vec<std::ffi::OsString> = vec![
        "h".into(),
        // 26.05 wants the method attached directly: -scrcSHA256.
        format!("-scrc{method}").into(),
        path.display().to_string().into(),
    ];
    let mut stdout = Vec::new();
    let output = engine.run_in(path.parent(), &args, |chunk| {
        stdout.extend_from_slice(chunk)
    });
    let output = output.ok()?;
    if output.exit_code != 0 {
        return None;
    }
    // 7-Zip prints a banner and a table; the hash is the first word of
    // the line that is a long run of hex digits.
    let stdout = String::from_utf8_lossy(&stdout);
    for line in stdout.lines() {
        let first = line.split_whitespace().next().unwrap_or("");
        let is_hash = first.len() >= 8
            && first.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            && first.chars().any(|c| c.is_ascii_alphanumeric());
        if is_hash {
            return Some(first.to_string());
        }
    }
    None
}

/// The file extension of a hash file: SHA256 -> .sha256, and so on.
fn hash_ext(method: &str) -> String {
    format!(".{}", method.to_ascii_lowercase().replace('-', ""))
}

/// The method a hash file extension stands for, if any.
fn method_for_ext(extension: &str) -> Option<&'static str> {
    match extension
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "sha256" => Some("SHA256"),
        "sha1" => Some("SHA1"),
        "sha384" => Some("SHA384"),
        "sha512" => Some("SHA512"),
        "md5" => Some("MD5"),
        "crc32" => Some("CRC32"),
        "crc64" => Some("CRC64"),
        "xxh64" => Some("XXH64"),
        "blake2sp" => Some("BLAKE2sp"),
        "sha3256" | "sha3" => Some("SHA3-256"),
        _ => None,
    }
}

/// "SHA-256 -> file.sha256": writes `<hash> *<name>`, the format the
/// common checksum tools use.
fn crc_save(engine: &Engine, method: &str, path: &Path) -> Attempt {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !path.is_file() {
        return Attempt::Failed(format!("zipbox: no such file: {}", path.display()));
    }
    let Some(hash) = hash_of(engine, method, &path) else {
        return Attempt::Failed(format!("zipbox: cannot hash {}", path.display()));
    };
    let file = PathBuf::from(format!("{}{}", path.display(), hash_ext(method)));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let line = format!("{hash} *{name}\n");
    match std::fs::write(&file, line) {
        Ok(()) => Attempt::Done(format!("{} {}", file.display(), hash)),
        Err(error) => Attempt::Failed(format!("zipbox: cannot write {}: {error}", file.display())),
    }
}

/// "Checksum : Test": every hash file next to `path` is recomputed and
/// compared.  A file with no hash file beside it reports that.
fn crc_check(engine: &Engine, path: &Path) -> Attempt {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !path.is_file() {
        return Attempt::Failed(format!("zipbox: no such file: {}", path.display()));
    }
    let mut checked = false;
    let mut ok = true;
    let mut out = String::new();
    if let Some(parent) = path.parent() {
        let base = path.file_name().map(|n| n.to_string_lossy().into_owned());
        if let (Some(base), Ok(reader)) = (base, std::fs::read_dir(parent)) {
            for entry in reader.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix(&base) else {
                    continue;
                };
                let Some(extension) = rest.strip_prefix('.') else {
                    continue;
                };
                let Some(method) = method_for_ext(extension) else {
                    continue;
                };
                checked = true;
                let expected = std::fs::read_to_string(entry.path())
                    .ok()
                    .and_then(|text| {
                        text.split_whitespace()
                            .next()
                            .map(|word| word.to_ascii_lowercase())
                    })
                    .unwrap_or_default();
                let found = hash_of(engine, method, &path)
                    .unwrap_or_default()
                    .to_lowercase();
                if found == expected && !expected.is_empty() {
                    out.push_str(&format!("{} {}: OK\n", path.display(), method));
                } else {
                    out.push_str(&format!("{} {}: FAILED\n", path.display(), method));
                    ok = false;
                }
            }
        }
    }
    if !checked {
        return Attempt::Failed(format!("zipbox: no checksum file for {}", path.display()));
    }
    if ok {
        Attempt::Done(out.trim_end().to_string())
    } else {
        Attempt::Failed(out.trim_end().to_string())
    }
}

/// A password prompt in a window of its own, laid out like the box of
/// the Windows program: the entry, the "show password" check box, OK
/// and Cancel.
///
/// The box has one job - to take the password.  The moment there is an
/// answer, or the user backs out, its window is closed before this
/// returns: the work behind it must never be covered by a box that has
/// already served its purpose.
fn ask_password(message: &str, parent: Option<&gtk4::Window>) -> Option<String> {
    gtk4::init().ok()?;

    let window = gtk4::Window::builder()
        .title(t("Enter password"))
        .default_width(380)
        .default_height(176)
        .resizable(false)
        .build();
    // The box of the Windows program has a fixed size: neither the text
    // nor the check box may stretch it.
    window.set_size_request(380, 176);
    if let Some(parent) = parent {
        window.set_transient_for(Some(parent));
        window.set_modal(true);
    }

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let text = if message.trim().is_empty() {
        t("Enter password:")
    } else {
        message.to_string()
    };
    let label = gtk4::Label::new(Some(&text));
    label.set_xalign(0.0);
    // The label wraps instead of widening the box.
    label.set_wrap(true);
    label.set_max_width_chars(34);
    outer.append(&label);

    let entry = gtk4::Entry::new();
    entry.set_visibility(false);
    // A fixed column count: without it the entry sizes itself after the
    // text in it, and the box is a different width with every answer.
    entry.set_width_chars(24);
    entry.set_activates_default(true);
    outer.append(&entry);

    // "Show password (S)": the check box of the Windows box.
    let show = gtk4::CheckButton::with_label(&t("Show password (S)"));
    {
        let entry = entry.clone();
        show.connect_toggled(move |button| entry.set_visibility(button.is_active()));
    }
    outer.append(&show);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::Center);
    let ok = gtk4::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    buttons.append(&ok);
    buttons.append(&cancel);
    outer.append(&buttons);
    window.set_child(Some(&outer));
    window.set_default_widget(Some(&ok));

    let answer: std::rc::Rc<std::cell::RefCell<Option<String>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let loop_handle = gtk4::glib::MainLoop::new(None, false);
    {
        // OK, or the Enter key: whatever was typed is the answer.
        let answer = answer.clone();
        let done = done.clone();
        let loop_handle = loop_handle.clone();
        let entry = entry.clone();
        ok.connect_clicked(move |_| {
            // An empty password says nothing: the box stays for a real
            // one, and Cancel is how the user gets out.
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                *answer.borrow_mut() = Some(text);
                done.set(true);
                loop_handle.quit();
            }
        });
    }
    {
        let answer = answer.clone();
        let done = done.clone();
        let loop_handle = loop_handle.clone();
        cancel.connect_clicked(move |_| {
            *answer.borrow_mut() = None;
            done.set(true);
            loop_handle.quit();
        });
    }
    {
        let answer = answer.clone();
        let done = done.clone();
        let loop_handle = loop_handle.clone();
        window.connect_close_request(move |_| {
            if !done.get() {
                *answer.borrow_mut() = None;
                loop_handle.quit();
            }
            gtk4::glib::Propagation::Proceed
        });
    }

    window.present();
    entry.grab_focus();
    center(&window);
    loop_handle.run();

    // The box closes the moment it has served its purpose - it must not
    // stand over the window of the work while the work goes on.
    window.set_visible(false);
    window.close();
    while gtk4::glib::MainContext::default().iteration(false) {}

    let taken = answer.borrow_mut().take();
    taken
}

/// The result of a menu action, in a window of its own.
fn show_message(text: &str, error: bool) {
    if gtk4::init().is_err() {
        eprintln!("zipbox: {text}");
        return;
    }

    let title = if error {
        crate::i18n::t("zipbox failed")
    } else {
        "zipbox".to_string()
    };
    let window = gtk4::Window::builder()
        .title(&title)
        .default_width(520)
        .resizable(false)
        .build();

    window.set_default_size(520, -1);

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    let label = gtk4::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_selectable(true);
    outer.append(&label);

    let ok = gtk4::Button::with_label(&crate::i18n::t("OK"));
    ok.set_halign(gtk4::Align::End);
    ok.add_css_class("suggested-action");
    outer.append(&ok);
    window.set_child(Some(&outer));
    window.set_default_widget(Some(&ok));

    let loop_handle = gtk4::glib::MainLoop::new(None, false);
    {
        let loop_handle = loop_handle.clone();
        ok.connect_clicked(move |_| loop_handle.quit());
    }
    {
        let loop_handle = loop_handle.clone();
        window.connect_close_request(move |_| {
            loop_handle.quit();
            gtk4::glib::Propagation::Proceed
        });
    }

    window.present();
    center(&window);
    loop_handle.run();
}

#[cfg(test)]
mod tests {
    use super::{split_failures, top_level_roots};

    #[test]
    fn every_extracted_root_is_selected_once() {
        let roots = top_level_roots(
            [
                "src1/a.txt",
                "src1/b.txt",
                "src2/c.txt",
                "plain.txt",
                "./nested/d.txt",
                "../escape",
                "/absolute/e.txt",
                "src1/",
            ]
            .into_iter(),
        );
        assert_eq!(
            roots,
            vec!["src1", "src2", "plain.txt", "nested", "absolute"]
        );
    }

    #[test]
    fn wrong_password_names_the_archive_and_says_password() {
        // The account of a wrong password on an encrypted header: the
        // entry names the archive and keeps what the user can act on.
        let raw = "ERROR: big.7z\nCannot open encrypted archive. Wrong password?\n\nERRORS:\nHeaders Error\n";
        let entries = split_failures(raw);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "big.7z");
        assert_eq!(
            entries[0].1,
            vec!["Cannot open encrypted archive. Wrong password?"]
        );
    }

    #[test]
    fn the_summary_block_is_not_part_of_the_record() {
        // "Headers Error" and friends are the engine's error classes,
        // not words for the user.
        let raw =
            "ERROR: a.7z\nSomething went wrong.\n\nERRORS:\nHeaders Error\nSub items Errors: 2\n";
        let entries = split_failures(raw);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1, vec!["Something went wrong."]);
    }

    #[test]
    fn every_failed_file_gets_an_entry_of_its_own() {
        let raw = "ERROR: Data Error in encrypted file. Wrong password? : a.txt\nERROR: Data Error in encrypted file. Wrong password? : b.txt\n";
        let entries = split_failures(raw);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "a.txt");
        assert_eq!(entries[1].0, "b.txt");
    }

    #[test]
    fn banner_talk_before_the_first_error_is_dropped() {
        let raw = "Scanning the drive for archives:\n1 file, 270 bytes\n\nERROR: m.7z\nCannot open encrypted archive. Wrong password?\n";
        let entries = split_failures(raw);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "m.7z");
    }

    #[test]
    fn without_any_error_line_the_account_is_one_entry() {
        let entries = split_failures("Everything went wrong,\nand not one line said ERROR.");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "");
        assert_eq!(
            entries[0].1,
            vec!["Everything went wrong,\nand not one line said ERROR."]
        );
    }
}
