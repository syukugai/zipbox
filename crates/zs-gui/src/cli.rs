//! Command line actions for the file manager menus.
//!
//! The Dolphin service menu and the Nautilus extension call the binary
//! with `--extract-here`, `--test` and friends.  These run without a
//! window: they talk to the 7-Zip engine directly and report on the
//! terminal, which is what the file manager shows in its own output.

use std::path::{Path, PathBuf};
use zs_engine::job::Engine;
use zs_engine::{EngineError, ExtractRequest, OverwriteMode, SimpleRequest};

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
pub fn parse(args: &[String]) -> Option<(Action, String)> {
    let mut password = String::new();
    let mut rest_all: &[String] = args;
    if let Some(first) = args.first() {
        if first == "--password" {
            password = args.get(1)?.clone();
            rest_all = &args[2..];
        }
    }
    let action = parse_action(rest_all)?;
    Some((action, password))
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
pub fn run(action: Action, password: &str) -> i32 {
    // The dialogs need no engine; the prompt prints to stdout.
    match action {
        Action::AskPassword(message) => {
            return match ask_password(&message) {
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

    let engine = match Engine::detect() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("7zipShell: {error}");
            return 1;
        }
    };

    let mut failed = false;
    match action {
        Action::ExtractHere(archives) => {
            for archive in &archives {
                if !extract_here(&engine, archive, password) {
                    failed = true;
                }
            }
        }
        Action::ExtractDialog(archives) => {
            // No GUI dialog from here: extract each archive where it is,
            // which is what the file manager's "Extract to..." means.
            for archive in &archives {
                if !extract_here(&engine, archive, password) {
                    failed = true;
                }
            }
        }
        Action::ExtractToName(archives) => {
            for archive in &archives {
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
                if !extract_into(&engine, archive, &target, password) {
                    failed = true;
                }
            }
        }
        Action::Test(archives) => {
            for archive in &archives {
                if !test(&engine, archive, password) {
                    failed = true;
                }
            }
        }
        Action::Add { archive, paths } => {
            if !add(&engine, &archive, &paths) {
                failed = true;
            }
        }
        Action::Open(path) => {
            // Hand the path to the GUI by running it again without the
            // action: the GUI is a separate process.
            let gui = std::env::current_exe().unwrap_or_else(|_| "7zipShell".into());
            let _ = std::process::Command::new(gui).arg(&path).spawn();
        }
        Action::Crc { method, paths } => {
            for path in &paths {
                if !crc(&engine, &method, path) {
                    failed = true;
                }
            }
        }
        Action::CrcSave { method, paths } => {
            for path in &paths {
                if !crc_save(&engine, &method, path) {
                    failed = true;
                }
            }
        }
        Action::CrcCheck(paths) => {
            for path in &paths {
                if !crc_check(&engine, path) {
                    failed = true;
                }
            }
        }
        // Handled before the engine is needed.
        Action::AskPassword(_) | Action::Report { .. } => {}
    }

    if failed {
        1
    } else {
        0
    }
}

/// Extracts an archive into the folder that holds it.
fn extract_here(engine: &Engine, archive: &Path, password: &str) -> bool {
    if !archive.is_file() {
        eprintln!("7zipShell: no such file: {}", archive.display());
        return false;
    }
    let Some(parent) = archive.parent() else {
        eprintln!("7zipShell: cannot find a folder for {}", archive.display());
        return false;
    };
    extract_into(engine, archive, parent, password)
}

/// Extracts one archive into `target`, keeping the folder structure and
/// overwriting silently - the same as 7-Zip's own shell extension.
fn extract_into(engine: &Engine, archive: &Path, target: &Path, password: &str) -> bool {
    if !archive.is_file() {
        eprintln!("7zipShell: no such file: {}", archive.display());
        return false;
    }
    if let Err(error) = std::fs::create_dir_all(target) {
        eprintln!("7zipShell: cannot create {}: {error}", target.display());
        return false;
    }

    let mut request = ExtractRequest::new(archive, target);
    request.restore_paths = true;
    request.overwrite = OverwriteMode::Overwrite;
    request.password = password.to_string();

    println!("{} -> {}", archive.display(), target.display());
    match engine.extract(&request, &mut |_update| (), &Default::default()) {
        Ok(report) => {
            if report.output.exit_code == 0 {
                println!("  done");
                true
            } else {
                eprintln!("{}", report.output.stderr);
                false
            }
        }
        Err(error) => {
            report(&error, archive);
            false
        }
    }
}

/// Tests an archive and reports the result.
fn test(engine: &Engine, archive: &Path, password: &str) -> bool {
    if !archive.is_file() {
        eprintln!("7zipShell: no such file: {}", archive.display());
        return false;
    }
    let request = SimpleRequest {
        archive: archive.to_path_buf(),
        password: password.to_string(),
        ..SimpleRequest::default()
    };
    print!("testing {} ... ", archive.display());
    match engine.test(&request) {
        Ok(output) => {
            if output.exit_code == 0 {
                println!("OK");
                true
            } else {
                println!("FAILED");
                eprintln!("{}", output.stderr);
                false
            }
        }
        Err(error) => {
            println!();
            report(&error, archive);
            false
        }
    }
}

/// Prints the checksum of a file, like 7-Zip's `h` command.
fn crc(engine: &Engine, method: &str, path: &Path) -> bool {
    if !path.is_file() {
        eprintln!("7zipShell: no such file: {}", path.display());
        return false;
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
            // 7-Zip prints a table; keep the hash lines and drop the rest.
            // 7-Zip prints a banner and a table.  Keep the lines that
            // carry the hash: a long run of hex digits.
            let stdout = String::from_utf8_lossy(&stdout);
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
                    println!("{trimmed}");
                }
            }
            output.exit_code == 0
        }
        Err(error) => {
            report(&error, path);
            false
        }
    }
}

/// Compresses the given paths into one archive.
fn add(engine: &Engine, archive: &Path, paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        eprintln!("7zipShell: nothing to compress");
        return false;
    }
    let mut request = zs_engine::CompressRequest::new(archive);
    request.items = paths
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    request.working_dir = paths
        .first()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    println!(
        "compressing {} item(s) into {}",
        paths.len(),
        archive.display()
    );
    match engine.compress(&request, &mut |_update| (), &Default::default()) {
        Ok(_) => {
            println!("  done");
            true
        }
        Err(error) => {
            report(&error, archive);
            false
        }
    }
}

fn report(error: &EngineError, path: &Path) {
    if matches!(error, EngineError::PasswordRequired) {
        eprintln!(
            "7zipShell: {} needs a password; open it in 7zipShell to enter one",
            path.display()
        );
    } else {
        eprintln!("7zipShell: {}: {error}", path.display());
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
fn crc_save(engine: &Engine, method: &str, path: &Path) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !path.is_file() {
        eprintln!("7zipShell: no such file: {}", path.display());
        return false;
    }
    let Some(hash) = hash_of(engine, method, &path) else {
        eprintln!("7zipShell: cannot hash {}", path.display());
        return false;
    };
    let file = PathBuf::from(format!("{}{}", path.display(), hash_ext(method)));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let line = format!("{hash} *{name}\n");
    match std::fs::write(&file, line) {
        Ok(()) => {
            println!("{} {}", file.display(), hash);
            true
        }
        Err(error) => {
            eprintln!("7zipShell: cannot write {}: {error}", file.display());
            false
        }
    }
}

/// "Checksum : Test": every hash file next to `path` is recomputed and
/// compared.  A file with no hash file beside it reports that.
fn crc_check(engine: &Engine, path: &Path) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !path.is_file() {
        eprintln!("7zipShell: no such file: {}", path.display());
        return false;
    }
    let mut checked = false;
    let mut ok = true;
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
                    println!("{} {}: OK", path.display(), method);
                } else {
                    println!("{} {}: FAILED", path.display(), method);
                    ok = false;
                }
            }
        }
    }
    if !checked {
        eprintln!("7zipShell: no checksum file for {}", path.display());
        return false;
    }
    ok
}

/// A password prompt in a window of its own.
///
/// The file manager menus call this instead of a system dialog tool:
/// the window is a proper application window, so the window manager
/// brings it to the front instead of leaving it behind whatever else is
/// on screen.  `message` is shown above the entry - a wrong password on
/// the previous try says so here.  The answer goes to stdout; an empty
/// answer or a closed window means the user cancelled.
fn ask_password(message: &str) -> Option<String> {
    use gtk4::prelude::*;

    gtk4::init().ok()?;

    let window = gtk4::Window::builder()
        .title("7zipShell")
        .default_width(420)
        .resizable(false)
        .build();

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
            *answer.borrow_mut() = Some(entry.text().to_string());
            loop_handle.quit();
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
    loop_handle.run();
}
