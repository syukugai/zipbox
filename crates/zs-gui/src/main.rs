//! zipbox - a 7-Zip File Manager clone for Linux.
//!
//! The compression engine is the official 7-Zip command line tool; this
//! binary is the interface around it.

use std::path::PathBuf;

mod app;
mod background;
mod cli;
mod compress_dialog;
mod config;
mod diagnostics;
mod dialogs;
mod drag;
mod extract_dialog;
mod file_item;
mod fmenus;
mod help;
mod i18n;
mod jobs;
mod menu;
mod ops;
mod password;
mod speed;
mod update;

use relm4::prelude::*;

fn main() {
    // Record a panic before anything else starts: a crash in the toolkit
    // or in a callback must leave something behind to read.
    diagnostics::install_panic_hook();

    // File manager menus pass an action: run it and exit, with no
    // window and no display.  This comes before the toolkit starts, so
    // a command line action never touches the graphics stack (and never
    // reports its warnings as part of the result).
    let args: Vec<String> = std::env::args().skip(1).collect();

    // --help and --version are answered here: they must also work on a
    // machine without a display.  (-h is taken: it is the checksum
    // action of the file manager menus.)
    if args.iter().any(|arg| arg == "--help") {
        print!("{}", USAGE.replace("{version}", env!("CARGO_PKG_VERSION")));
        return;
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("zipbox {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // The settings choose the interface language, and every window
    // speaks through `t` as it is built: read them first, so the choice
    // reaches the command line actions as well as the GUI.
    i18n::init(&config::Config::load().language);

    if let Some((action, password, menu_ui)) = cli::parse(&args) {
        std::process::exit(cli::run(action, &password, menu_ui));
    }

    // RelmApp::run panics when GTK cannot reach a display; say what is
    // wrong instead of dumping a backtrace.
    if let Err(error) = gtk4::init() {
        eprintln!("zipbox: cannot open the display: {error}");
        eprintln!("zipbox: set DISPLAY (or WAYLAND_DISPLAY) and try again.");
        std::process::exit(1);
    }

    // A path on the command line opens it at start-up, like 7zFM does.
    //
    // The argument is handed to the component through `init` rather than
    // through the application's argument list: GApplication would treat a
    // file name as an "open" request and refuse to show the window.
    let initial = std::env::args().nth(1).map(PathBuf::from);

    let app = RelmApp::new("com.github.syukugai.ZipBox");
    // Two instances may run at once (one per window the user opens).
    app.allow_multiple_instances(true);
    // Nothing is handed to GApplication as a file to open: the path goes
    // to the component through `init` instead.
    // Pass just the program name as argv: GApplication would otherwise
    // read the real arguments and treat a file name as an "open" request,
    // which suppresses the activate handler that shows the window.
    app.with_args(vec!["zipbox".to_string()])
        .run::<app::AppModel>(initial);
}

/// The `--help` text.  English, like the command line actions' own
/// output: terminals are read while the GUI language may be Chinese.
const USAGE: &str = "\
zipbox {version} - the 7-Zip File Manager for Linux

USAGE:
    zipbox [PATH...]                    open the window, a path is opened at once
    zipbox [--password PW] ACTION [PATH...]

ACTIONS:
    --extract-here PATHS                extract into the folder the archive sits in
    --extract-to-name PATHS             extract each archive into a folder of its own
    --extract-dialog PATHS              extract with the dialog
    --test PATHS                        test the archives
    --add-dialog PATHS                  open \"Add to Archive\" over PATHS
    --add-quick 7z|zip PATHS            compress into PATHS[0].7z or .zip
    --open PATH                         show PATH in the window
    --crc METHOD PATHS                  print the checksums
    --crc-save METHOD PATHS             write <file>.<method> next to each file
    --crc-check PATHS                   verify the .sha256/.md5 files in PATHS
    --menu                              the dialogs of a file manager menu
    --help                              this text
    --version                           print the version

METHODS:
    CRC32 CRC64 XXH64 MD5 SHA1 SHA256 SHA384 SHA512 SHA3-256 BLAKE2sp

EXAMPLES:
    zipbox ~/Downloads/photo.7z
    zipbox --extract-here ~/Downloads/*.7z
    zipbox --crc SHA256 ~/Downloads/photo.7z

ENVIRONMENT:
    SEVENZIP_GUI_BINARY   the 7-Zip binary to use
    ZS_LANG               de, en, es, fi, fr, it, ja, ko, nl, pl, pt, ru, sv, vi, zh_CN, zh_HK or zh_TW; overrides the settings
    ZS_CRASH_LOG          where an unexpected crash is written (~/.cache/zipbox/crash.log)
    XDG_CONFIG_HOME       where the settings live (~/.config/zipbox)

F1 opens the help window; Tools > Options holds the settings.
";
