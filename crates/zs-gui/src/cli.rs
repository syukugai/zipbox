//! Command line actions for the file manager menus.
//!
//! The Dolphin service menu and the Nautilus extension call the binary
//! with `--extract-here`, `--test` and friends.  These run without a
//! window: they talk to the 7-Zip engine directly and report on the
//! terminal, which is what the file manager shows in its own output.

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
    /// The file manager's "Add to archive" - compresses each path into
    /// an archive of its own.
    Add {
        archive: PathBuf,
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
        "--add-dialog" | "--add-quick" => {
            // The archive name comes from the first path.
            let (first, rest) = rest.split_first()?;
            let archive = PathBuf::from(first);
            Some(Action::Add {
                archive,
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
    use gtk4::prelude::*;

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

/// The window of one extraction: the bar, the file it is on, how long
/// it has been running and what is left of it, and a Cancel button.
/// It opens when the action starts and stays until the work is done,
/// whatever pops up in between - the password box is a window of its
/// own.  The engine runs on this thread; the window is kept alive by
/// pumping the events from the progress callback.
struct ProgressUi {
    window: gtk4::Window,
    bar: gtk4::ProgressBar,
    file: gtk4::Label,
    clock: gtk4::Label,
    started: std::time::Instant,
    cancelled: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ProgressUi {
    fn new(title: &str) -> ProgressUi {
        use gtk4::prelude::*;

        let window = gtk4::Window::builder()
            .title(title)
            .default_width(480)
            .resizable(false)
            .build();

        let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        outer.set_margin_top(12);
        outer.set_margin_bottom(12);
        outer.set_margin_start(12);
        outer.set_margin_end(12);

        let bar = gtk4::ProgressBar::new();
        bar.set_show_text(true);
        outer.append(&bar);

        let file = gtk4::Label::new(None);
        file.set_xalign(0.0);
        file.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        outer.append(&file);

        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let clock = gtk4::Label::new(None);
        clock.set_xalign(0.0);
        clock.set_hexpand(true);
        let cancel = gtk4::Button::with_label(&crate::i18n::t("Cancel"));
        row.append(&clock);
        row.append(&cancel);
        outer.append(&row);

        window.set_child(Some(&outer));

        let cancelled = std::rc::Rc::new(std::cell::Cell::new(false));
        {
            let cancelled = cancelled.clone();
            let window = window.clone();
            cancel.connect_clicked(move |_| {
                cancelled.set(true);
                window.close();
            });
        }
        window.present();
        center(&window);

        ProgressUi {
            window,
            bar,
            file,
            clock,
            started: std::time::Instant::now(),
            cancelled,
        }
    }

    /// Shows a progress report and keeps the window answering.
    fn update(&self, percent: i32, file: &str) {
        self.bar.set_fraction(percent.clamp(0, 100) as f64 / 100.0);
        self.file.set_text(file);
        let elapsed = self.started.elapsed().as_secs();
        let estimate = if percent > 0 {
            Some(elapsed.saturating_mul(100) / percent as u64)
        } else {
            None
        };
        self.clock.set_text(&match estimate {
            Some(left) => crate::i18n::format(
                "%1 elapsed, about %2 left",
                &[&clock_text(elapsed), &clock_text(left)],
            ),
            None => crate::i18n::format("%1 elapsed", &[&clock_text(elapsed)]),
        });
        while gtk4::glib::MainContext::default().iteration(false) {}
    }

    fn close(&self) {
        use gtk4::prelude::GtkWindowExt as _;
        self.window.close();
        while gtk4::glib::MainContext::default().iteration(false) {}
    }
}

/// `mm:ss` for the progress window.
fn clock_text(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// Brings the file manager to the front with `paths` selected, the way
/// `nautilus --select` does it.  Without the command the folder itself
/// is opened instead.
fn select_in_file_manager(paths: &[PathBuf]) {
    let Some(folder) = paths.first().and_then(|p| p.parent()) else {
        return;
    };
    // The file names are passed relative to the folder, which is what
    // the file manager's --select expects to find them.
    let names: Vec<&std::ffi::OsStr> = paths
        .iter()
        .filter_map(|p| p.strip_prefix(folder).ok())
        .map(|p| p.as_os_str())
        .collect();
    if !names.is_empty() {
        let mut args: Vec<&std::ffi::OsStr> = vec![std::ffi::OsStr::new("--select")];
        args.extend(names);
        let started = std::process::Command::new("nautilus")
            .current_dir(folder)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if started.is_ok() {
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
        _ => {}
    }

    // Menu mode shows windows for the progress, the password and the
    // result, so the toolkit has to be up; without a display it falls
    // back to the plain command line behaviour.
    let menu_ui = menu_ui && gtk4::init().is_ok();

    let engine = match Engine::detect() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("7zipShell: {error}");
            return 1;
        }
    };

    // The actions that can meet an encrypted archive settle the
    // password first: the box for it is alone on the screen and goes
    // away before any work starts.
    let extracts = matches!(
        action,
        Action::ExtractHere(_) | Action::ExtractToName(_) | Action::ExtractDialog(_)
    );
    let can_ask = matches!(
        action,
        Action::ExtractHere(_)
            | Action::ExtractToName(_)
            | Action::ExtractDialog(_)
            | Action::Test(_)
    );
    let archives: Vec<PathBuf> = match &action {
        Action::ExtractHere(archives)
        | Action::ExtractToName(archives)
        | Action::ExtractDialog(archives)
        | Action::Test(archives) => archives.clone(),
        _ => Vec::new(),
    };

    let mut password = password.to_string();
    if menu_ui && can_ask {
        match settle_password(&engine, &archives, password.clone()) {
            Some(answer) => password = answer,
            None => {
                return 1;
            }
        }
    }

    // Only now the work begins, in a window of its own.
    let operation = if menu_ui && extracts {
        Some(ProgressUi::new(&t("Extracting...")))
    } else {
        None
    };

    let mut asked = false;
    loop {
        match perform(&engine, &action, &password, operation.as_ref()) {
            Attempt::Done(text) => {
                if let Some(operation) = &operation {
                    operation.close();
                }
                // A working extraction is shown by the file manager
                // raising itself with the files selected; a dialog that
                // only says "done" would have nothing to add.
                if !(menu_ui && extracts) {
                    finish(&text, false, menu_ui);
                }
                return 0;
            }
            Attempt::Failed(text) => {
                if let Some(operation) = &operation {
                    operation.close();
                }
                finish(&text, true, menu_ui);
                return 1;
            }
            Attempt::NeedsPassword => {
                if !can_ask || !menu_ui {
                    eprintln!(
                        "7zipShell: the archive needs a password; run again with --password <pw>"
                    );
                    return 1;
                }
                // The box never shares the screen with the work: it
                // closes first, and the window reopens behind the next
                // attempt.
                if let Some(operation) = &operation {
                    operation.close();
                }
                let message = if asked {
                    t("Wrong password - try again")
                } else {
                    t("Enter the password")
                };
                match ask_password(&message, None) {
                    Some(answer) => {
                        password = answer;
                        asked = true;
                    }
                    None => {
                        finish(
                            &t("Cancelled: this archive needs a password."),
                            true,
                            menu_ui,
                        );
                        return 1;
                    }
                }
            }
        }
    }
}

/// What a probe of an archive found.
enum Probe {
    /// The password works, or none is needed.
    Ok,
    /// The archive needs a password, or not this one.
    NeedsPassword,
    /// Something else is wrong; the extraction itself will say what.
    Other,
}

/// Asks for the password before anything opens: the box for it is the
/// only window on the screen and goes away the moment the password is
/// typed.  Each archive is checked with a listing, which reads headers
/// only - the answer is known before the work starts.  Returns the
/// password to use, or None when the user cancelled.
fn settle_password(engine: &Engine, archives: &[PathBuf], mut password: String) -> Option<String> {
    let mut asked = false;
    'archives: for archive in archives {
        loop {
            match probe(engine, archive, &password) {
                Probe::Ok => {
                    continue 'archives;
                }
                Probe::Other => continue 'archives,
                Probe::NeedsPassword => {
                    let message = if asked {
                        t("Wrong password - try again")
                    } else {
                        t("Enter the password")
                    };
                    password = ask_password(&message, None)?;
                    asked = true;
                }
            }
        }
    }
    Some(password)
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
            if password.is_empty() && entries.iter().any(|entry| entry.encrypted) {
                Probe::NeedsPassword
            } else {
                Probe::Ok
            }
        }
        Err(error) => match classify(&error.to_string()) {
            Attempt::NeedsPassword => Probe::NeedsPassword,
            _ => Probe::Other,
        },
    }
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
        eprintln!("7zipShell: {text}");
    } else {
        println!("{text}");
    }
}

/// Runs one action once; the password loop in [`run`] retries.
fn perform(
    engine: &Engine,
    action: &Action,
    password: &str,
    operation: Option<&ProgressUi>,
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
            for archive in archives {
                let target = archive
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                match extract_into(engine, archive, &target, password, operation) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
            }
        }
        Action::ExtractToName(archives) => {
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
                match extract_into(engine, archive, &target, password, operation) {
                    Attempt::Done(text) => push!(text),
                    other => return other,
                }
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
        Action::Add { archive, paths } => match add(engine, archive, paths) {
            Attempt::Done(text) => push!(text),
            other => return other,
        },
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
            let gui = std::env::current_exe().unwrap_or_else(|_| "7zipShell".into());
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

/// Extracts one archive into `target`, keeping the folder structure and
/// overwriting silently - the same as 7-Zip's own shell extension.
fn extract_into(
    engine: &Engine,
    archive: &Path,
    target: &Path,
    password: &str,
    operation: Option<&ProgressUi>,
) -> Attempt {
    if !archive.is_file() {
        return Attempt::Failed(format!("7zipShell: no such file: {}", archive.display()));
    }
    if let Err(error) = std::fs::create_dir_all(target) {
        return Attempt::Failed(format!(
            "7zipShell: cannot create {}: {error}",
            target.display()
        ));
    }

    let mut request = ExtractRequest::new(archive, target);
    request.restore_paths = true;
    request.overwrite = OverwriteMode::Overwrite;
    request.password = password.to_string();

    let line = format!("{} -> {}", archive.display(), target.display());
    let Some(ui) = operation else {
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

    // The window of the operation shows the progress, and what is
    // written is remembered so the file manager can be raised with the
    // files selected when it is done.
    let cancel = zs_engine::job::CancelToken::new();
    let mut written: Vec<PathBuf> = Vec::new();
    let result = {
        let mut on_progress = |progress: &zs_engine::progress::Progress| {
            let name = progress.file.split('/').next().unwrap_or("");
            if !name.is_empty() {
                let path = target.join(name);
                if !written.contains(&path) {
                    written.push(path);
                }
            }
            ui.update(progress.percent, &progress.file);
            if ui.cancelled.get() {
                cancel.cancel();
            }
        };
        engine.extract(&request, &mut on_progress, &cancel)
    };

    if ui.cancelled.get() {
        return Attempt::Done(t("Cancelled"));
    }
    match result {
        Ok(report) => {
            if report.output.exit_code == 0 {
                select_in_file_manager(&written);
                Attempt::Done(format!("{line}\n  done"))
            } else {
                match classify(&report.output.stderr) {
                    Attempt::NeedsPassword => Attempt::NeedsPassword,
                    _ => Attempt::Failed(format!("{line}\n{}", report.output.stderr.trim())),
                }
            }
        }
        Err(error) => match classify(&error.to_string()) {
            Attempt::NeedsPassword => Attempt::NeedsPassword,
            _ => Attempt::Failed(format!("{line}\n{error}")),
        },
    }
}

/// Tests an archive and reports the result.
fn test(engine: &Engine, archive: &Path, password: &str) -> Attempt {
    if !archive.is_file() {
        return Attempt::Failed(format!("7zipShell: no such file: {}", archive.display()));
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

/// Adds the paths to an archive of their own.
fn add(engine: &Engine, archive: &Path, paths: &[PathBuf]) -> Attempt {
    if paths.is_empty() {
        return Attempt::Failed("7zipShell: nothing to add".to_string());
    }
    let mut request = zs_engine::CompressRequest::new(archive);
    request.items = paths
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    request.working_dir = paths
        .first()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let line = format!(
        "compressing {} item(s) into {}",
        paths.len(),
        archive.display()
    );
    match engine.compress(&request, &mut |_update| (), &Default::default()) {
        Ok(_) => Attempt::Done(format!("{line}\n  done")),
        Err(error) => Attempt::Failed(format!("{line}\n{error}")),
    }
}

/// Computes and reports the hash of a file.
fn crc(engine: &Engine, method: &str, path: &Path) -> Attempt {
    if !path.is_file() {
        return Attempt::Failed(format!("7zipShell: no such file: {}", path.display()));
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
                Attempt::Failed(format!("7zipShell: cannot hash {}", path.display()))
            }
        }
        Err(error) => Attempt::Failed(format!("7zipShell: {}: {error}", path.display())),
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
        return Attempt::Failed(format!("7zipShell: no such file: {}", path.display()));
    }
    let Some(hash) = hash_of(engine, method, &path) else {
        return Attempt::Failed(format!("7zipShell: cannot hash {}", path.display()));
    };
    let file = PathBuf::from(format!("{}{}", path.display(), hash_ext(method)));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let line = format!("{hash} *{name}\n");
    match std::fs::write(&file, line) {
        Ok(()) => Attempt::Done(format!("{} {}", file.display(), hash)),
        Err(error) => Attempt::Failed(format!(
            "7zipShell: cannot write {}: {error}",
            file.display()
        )),
    }
}

/// "Checksum : Test": every hash file next to `path` is recomputed and
/// compared.  A file with no hash file beside it reports that.
fn crc_check(engine: &Engine, path: &Path) -> Attempt {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !path.is_file() {
        return Attempt::Failed(format!("7zipShell: no such file: {}", path.display()));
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
        return Attempt::Failed(format!(
            "7zipShell: no checksum file for {}",
            path.display()
        ));
    }
    if ok {
        Attempt::Done(out.trim_end().to_string())
    } else {
        Attempt::Failed(out.trim_end().to_string())
    }
}

/// A password prompt in a window of its own.
///
/// The file manager menus call this instead of a system dialog tool:
/// the window is a proper application window, so the window manager
/// brings it to the front instead of leaving it behind whatever else is
/// on screen.  `message` is shown above the entry - a wrong password on
/// the previous try says so here.  The answer goes to stdout; an empty
/// answer or a closed window means the user cancelled.
fn ask_password(message: &str, parent: Option<&gtk4::Window>) -> Option<String> {
    use gtk4::prelude::*;

    gtk4::init().ok()?;

    let window = gtk4::Window::builder()
        .title("7zipShell")
        .default_width(420)
        .resizable(false)
        .build();

    window.set_default_size(420, -1);
    // The password box belongs to the operation window and goes away the
    // moment the password is typed.
    if let Some(parent) = parent {
        window.set_transient_for(Some(parent));
        window.set_modal(true);
    }

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    let text = if message.trim().is_empty() {
        crate::i18n::t("Enter the password")
    } else {
        message.to_string()
    };
    let label = gtk4::Label::new(Some(&text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    outer.append(&label);

    let entry = gtk4::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_activates_default(true);
    outer.append(&entry);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&crate::i18n::t("Cancel"));
    let ok = gtk4::Button::with_label(&crate::i18n::t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    window.set_child(Some(&outer));
    window.set_default_widget(Some(&ok));

    let answer: std::rc::Rc<std::cell::RefCell<Option<String>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let loop_handle = gtk4::glib::MainLoop::new(None, false);
    {
        let answer = answer.clone();
        let loop_handle = loop_handle.clone();
        let entry = entry.clone();
        ok.connect_clicked(move |_| {
            // An empty password says nothing: the box stays for a real
            // one, and Cancel is how the user gets out.
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                *answer.borrow_mut() = Some(text);
                loop_handle.quit();
            }
        });
    }
    {
        let answer = answer.clone();
        let loop_handle = loop_handle.clone();
        cancel.connect_clicked(move |_| {
            *answer.borrow_mut() = None;
            loop_handle.quit();
        });
    }
    {
        let answer = answer.clone();
        let loop_handle = loop_handle.clone();
        window.connect_close_request(move |_| {
            *answer.borrow_mut() = None;
            loop_handle.quit();
            gtk4::glib::Propagation::Proceed
        });
    }

    window.present();
    entry.grab_focus();
    center(&window);
    loop_handle.run();
    let taken = std::mem::take(&mut *answer.borrow_mut());
    taken
}

/// The result of a menu action, in a window of its own.
fn show_message(text: &str, error: bool) {
    use gtk4::prelude::*;

    if gtk4::init().is_err() {
        eprintln!("7zipShell: {text}");
        return;
    }

    let title = if error {
        crate::i18n::t("7zipShell failed")
    } else {
        "7zipShell".to_string()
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
