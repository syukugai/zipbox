//! 7zipShell - a 7-Zip File Manager clone for Linux.
//!
//! The compression engine is the official 7-Zip command line tool; this
//! binary is the interface around it.

mod app;
mod file_item;
mod i18n;
mod jobs;
mod password;

use relm4::prelude::*;

fn main() {
    let app = RelmApp::new("com.github.syukugai.SevenZipShell");
    app.run::<app::AppModel>(());
}
