//! 7zipShell - a 7-Zip File Manager clone for Linux.
//!
//! The compression engine is the official 7-Zip command line tool; this
//! binary is the interface around it.

use std::path::PathBuf;

mod app;
mod cli;
mod compress_dialog;
mod config;
mod dialogs;
mod drag;
mod extract_dialog;
mod file_item;
mod i18n;
mod jobs;
mod menu;
mod ops;
mod password;

use relm4::prelude::*;

fn main() {
    // File manager menus pass an action: run it and exit, with no
    // window and no display.  This comes before the toolkit starts, so
    // a command line action never touches the graphics stack (and never
    // reports its warnings as part of the result).
    let args: Vec<String> = std::env::args().skip(1).collect();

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
        eprintln!("7zipShell: cannot open the display: {error}");
        eprintln!("7zipShell: set DISPLAY (or WAYLAND_DISPLAY) and try again.");
        std::process::exit(1);
    }

    // A path on the command line opens it at start-up, like 7zFM does.
    //
    // The argument is handed to the component through `init` rather than
    // through the application's argument list: GApplication would treat a
    // file name as an "open" request and refuse to show the window.
    let initial = std::env::args().nth(1).map(PathBuf::from);

    let app = RelmApp::new("com.github.syukugai.SevenZipShell");
    // Two instances may run at once (one per window the user opens).
    app.allow_multiple_instances(true);
    // Nothing is handed to GApplication as a file to open: the path goes
    // to the component through `init` instead.
    // Pass just the program name as argv: GApplication would otherwise
    // read the real arguments and treat a file name as an "open" request,
    // which suppresses the activate handler that shows the window.
    app.with_args(vec!["7zipShell".to_string()])
        .run::<app::AppModel>(initial);
}
