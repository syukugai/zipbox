//! 7zipShell - a 7-Zip File Manager clone for Linux.
//!
//! The compression engine is the official 7-Zip command line tool; this
//! binary is the interface around it.

use std::path::PathBuf;

mod app;
mod file_item;
mod i18n;
mod jobs;
mod password;

use relm4::prelude::*;

fn main() {
    // RelmApp::run panics when GTK cannot reach a display; say what is
    // wrong instead of dumping a backtrace.
    if let Err(error) = gtk4::init() {
        eprintln!("7zipShell: cannot open the display: {error}");
        eprintln!("7zipShell: set DISPLAY (or WAYLAND_DISPLAY) and try again.");
        std::process::exit(1);
    }

    // A path on the command line opens it at start-up, like 7zFM does.
    let initial = std::env::args().nth(1).map(PathBuf::from);

    let app = RelmApp::new("com.github.syukugai.SevenZipShell");
    app.run::<app::AppModel>(initial);
}
