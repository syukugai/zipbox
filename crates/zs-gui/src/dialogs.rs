//! The small dialogs of the File menu: Rename, Copy To, Move To,
//! Create File, Link, Split, Combine, Properties and the file viewer.
//!
//! They follow the field lists of `docs/7ZIP-FM-SPEC.md` §6.3.  Each one
//! hands its answer back as a [`Msg`], the way the Extract and Compress
//! dialogs do.

use gtk4::prelude::*;
use relm4::ComponentSender;

use crate::app::{AppModel, Msg};
use crate::i18n::{format as tr_format, t};

/// The values the Options dialog edits.  The dialog works on a copy:
/// only OK or Apply hands it back to the model.
#[derive(Debug, Clone, Default)]
pub struct OptionsState {
    pub editor: String,
    pub work_dir: String,
    pub language: String,
    pub show_parent: bool,
    pub auto_refresh: bool,
    pub check_updates: bool,
    pub warn_skipped: bool,
    /// The engine the program found at start-up, for the 7-Zip page.
    pub engine_path: String,
    pub engine_version: String,
}

/// One label/value row of the Properties dialog.
pub type PropertyRow = (String, String);

/// A one-line prompt with OK/Cancel; `on_accept` gets the text.
fn prompt(
    parent: &gtk4::ApplicationWindow,
    title: &str,
    label: &str,
    default: &str,
    accept: &str,
    on_accept: impl Fn(String) + 'static,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(420)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let caption = gtk4::Label::new(Some(label));
    caption.set_xalign(0.0);
    outer.append(&caption);

    let entry = gtk4::Entry::new();
    entry.set_text(default);
    entry.set_hexpand(true);
    entry.set_activates_default(true);
    outer.append(&entry);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let ok = gtk4::Button::with_label(accept);
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let dialog = dialog.clone();
        let entry = entry.clone();
        ok.connect_clicked(move |_| {
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                on_accept(text);
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    entry.select_region(0, -1);
    entry.grab_focus();
    dialog.present();
}

fn escape_closes(dialog: &gtk4::Window) {
    let closer = dialog.clone();
    let keys = gtk4::EventControllerKey::new();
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

/// The first-run welcome page: how to open an archive and the two
/// shortcuts newcomers need most.
pub fn show_welcome_dialog(parent: &gtk4::ApplicationWindow, sender: ComponentSender<AppModel>) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Welcome to zipbox"))
        .default_width(520)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let title = gtk4::Label::new(None);
    title.set_markup(&format!(
        "<big><b>{}</b></big>",
        gtk4::glib::markup_escape_text(&t("Welcome to zipbox"))
    ));
    title.set_xalign(0.0);
    outer.append(&title);

    let why = gtk4::Label::new(Some(&t(
        "zipbox was made for Linux users tired of typing 7z commands: open an encrypted archive, enter its password and extract it in a familiar graphical window. The official 7-Zip engine handles AES-256 encryption, encrypted file names and encrypted archives nested inside other archives.",
    )));
    why.set_xalign(0.0);
    why.set_wrap(true);
    why.set_max_width_chars(60);
    outer.append(&why);

    let body = gtk4::Label::new(Some(&t(
        "Open an archive with File > Open... (Ctrl+O) or drag it onto the window. F5 copies and F6 moves to the other panel; Help (F1) explains the shortcuts.",
    )));
    body.set_xalign(0.0);
    body.set_wrap(true);
    body.set_max_width_chars(60);
    outer.append(&body);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    buttons.set_margin_top(6);
    let help = gtk4::Button::with_label(&t("Contents..."));
    let close = gtk4::Button::with_label(&t("Close"));
    let open = gtk4::Button::with_label(&t("Open..."));
    open.add_css_class("suggested-action");
    buttons.append(&help);
    buttons.append(&close);
    buttons.append(&open);
    outer.append(&buttons);

    {
        let dialog = dialog.clone();
        close.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let parent = parent.clone();
        help.connect_clicked(move |_| {
            dialog.close();
            crate::help::show_help(&parent);
        });
    }
    {
        let dialog = dialog.clone();
        open.connect_clicked(move |_| {
            dialog.close();
            sender.input(Msg::Command(crate::menu::Command::OpenDialog));
        });
    }

    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&open));
    escape_closes(&dialog);
    dialog.present();
}

/// A yes/no confirmation: `accept` is the destructive button, and
/// `on_accept` runs once the dialog is gone.
pub fn show_confirm_dialog(
    parent: &gtk4::ApplicationWindow,
    title: &str,
    body: &str,
    accept: &str,
    on_accept: impl Fn() + 'static,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(460)
        .resizable(false)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let label = gtk4::Label::new(Some(body));
    label.set_xalign(0.0);
    label.set_wrap(true);
    outer.append(&label);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let ok = gtk4::Button::with_label(accept);
    ok.add_css_class("destructive-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| {
            on_accept();
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    dialog.present();
}

/// Select / Deselect: a wildcard mask ("*.txt") that adds or removes
/// the matching rows from the selection.
pub fn show_mask_dialog(
    parent: &gtk4::ApplicationWindow,
    add: bool,
    sender: ComponentSender<AppModel>,
) {
    let title = if add {
        t("Select...")
    } else {
        t("Deselect...")
    };
    prompt(parent, &title, &t("Mask:"), "*.*", &t("OK"), move |mask| {
        sender.input(Msg::SelectOp(crate::app::SelectOp::Mask(mask, add)))
    });
}

/// Rename: one line with the current name (7zFM renames in place; the
/// prompt is the portable equivalent).
pub fn show_rename_dialog(
    parent: &gtk4::ApplicationWindow,
    current: &str,
    sender: ComponentSender<AppModel>,
) {
    prompt(
        parent,
        &t("Rename"),
        &t("New name:"),
        current,
        &t("OK"),
        move |name| sender.input(Msg::RenameTo(name)),
    );
}

/// Create File: the same shape as Create Folder (F7).
pub fn show_create_file_dialog(
    parent: &gtk4::ApplicationWindow,
    sender: ComponentSender<AppModel>,
) {
    prompt(
        parent,
        &t("Create File"),
        &t("File name:"),
        &t("New File"),
        &t("OK"),
        move |name| sender.input(Msg::CreateFile(name)),
    );
}

/// Copy To / Move To: the target folder with a Browse button.
pub fn show_copy_dialog(
    parent: &gtk4::ApplicationWindow,
    moving: bool,
    default_target: &str,
    sender: ComponentSender<AppModel>,
) {
    let title = if moving {
        t("Move To...")
    } else {
        t("Copy To...")
    };
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(520)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let caption = gtk4::Label::new(Some(&t("Target folder:")));
    caption.set_xalign(0.0);
    outer.append(&caption);

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let entry = gtk4::Entry::new();
    entry.set_text(default_target);
    entry.set_hexpand(true);
    entry.set_activates_default(true);
    let browse = gtk4::Button::with_label("...");
    browse.set_tooltip_text(Some(&t("Browse...")));
    row.append(&entry);
    row.append(&browse);
    outer.append(&row);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let accept_label = if moving { t("Move") } else { t("Copy") };
    let ok = gtk4::Button::with_label(&accept_label);
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let entry = entry.clone();
        let dialog = dialog.clone();
        browse.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::new();
            chooser.set_title(&t("Browse..."));
            let entry = entry.clone();
            let dialog = dialog.clone();
            chooser.select_folder(
                Some(&dialog),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if let Ok(folder) = result {
                        if let Some(path) = folder.path() {
                            entry.set_text(&path.display().to_string());
                        }
                    }
                },
            );
        });
    }
    {
        let dialog = dialog.clone();
        let entry = entry.clone();
        let sender = sender.clone();
        ok.connect_clicked(move |_| {
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                let target = std::path::PathBuf::from(text.trim());
                if moving {
                    sender.input(Msg::MoveTo(target));
                } else {
                    sender.input(Msg::CopyTo(target));
                }
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    entry.select_region(0, -1);
    entry.grab_focus();
    dialog.present();
}

/// Folders History: the folders the address bars remember, newest
/// first.  A double click (or Enter) goes there, the way 7zFM's dialog
/// does.
pub fn show_history_dialog(
    parent: &gtk4::ApplicationWindow,
    side: crate::jobs::Side,
    entries: &[String],
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Folders History"))
        .default_width(560)
        .default_height(380)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::Single);
    list.add_css_class("boxed-list");
    for entry in entries {
        let label = gtk4::Label::new(Some(entry));
        label.set_xalign(0.0);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        label.set_margin_top(6);
        label.set_margin_bottom(6);
        label.set_margin_start(8);
        label.set_margin_end(8);
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&label));
        list.append(&row);
    }
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_vexpand(true);
    outer.append(&scroll);

    let close = gtk4::Button::with_label(&t("Close"));
    close.set_halign(gtk4::Align::End);
    outer.append(&close);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&close));

    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        list.connect_row_activated(move |_, row| {
            if let Some(label) = row.child().and_downcast::<gtk4::Label>() {
                sender.input(Msg::NavigatePathBar(side, label.text().to_string()));
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        close.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    dialog.present();
}

/// Link: the link name, the target and the two link types.
pub fn show_link_dialog(
    parent: &gtk4::ApplicationWindow,
    default_name: &str,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Link..."))
        .default_width(520)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let name_label = gtk4::Label::new(Some(&t("Link name:")));
    name_label.set_xalign(0.0);
    outer.append(&name_label);
    let name = gtk4::Entry::new();
    name.set_text(default_name);
    outer.append(&name);

    let target_label = gtk4::Label::new(Some(&t("Link to:")));
    target_label.set_xalign(0.0);
    outer.append(&target_label);
    let target = gtk4::Entry::new();
    outer.append(&target);

    let kind = gtk4::DropDown::from_strings(&[&t("Symbolic link"), &t("Hard link")]);
    outer.append(&kind);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let ok = gtk4::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let dialog = dialog.clone();
        let name = name.clone();
        let target = target.clone();
        let kind = kind.clone();
        let sender = sender.clone();
        ok.connect_clicked(move |_| {
            let (name, target) = (name.text().to_string(), target.text().to_string());
            if !name.trim().is_empty() && !target.trim().is_empty() {
                sender.input(Msg::MakeLink {
                    name,
                    target,
                    hard: kind.selected() == 1,
                });
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    name.grab_focus();
    dialog.present();
}

/// Split file: the volume size with a unit, like the Windows dialog.
pub fn show_split_dialog(
    parent: &gtk4::ApplicationWindow,
    file_name: &str,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Split file..."))
        .default_width(420)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let caption = gtk4::Label::new(Some(&crate::i18n::format(
        "Split %1 to volumes of:",
        &[file_name],
    )));
    caption.set_xalign(0.0);
    caption.set_wrap(true);
    outer.append(&caption);

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let size = gtk4::Entry::new();
    size.set_text("100m");
    size.set_hexpand(true);
    size.set_activates_default(true);
    let unit = gtk4::DropDown::from_strings(&["b", "k", "m", "g"]);
    unit.set_selected(2);
    row.append(&size);
    row.append(&unit);
    outer.append(&row);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let ok = gtk4::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));

    {
        let dialog = dialog.clone();
        let size = size.clone();
        let unit = unit.clone();
        let sender = sender.clone();
        ok.connect_clicked(move |_| {
            if let Some(bytes) = parse_size(&size.text(), unit.selected()) {
                sender.input(Msg::SplitFile(bytes));
            }
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);

    size.select_region(0, -1);
    size.grab_focus();
    dialog.present();
}

/// `100` + `m` -> 100 MiB; the text may also carry its own unit.
fn parse_size(text: &str, unit: u32) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    let (number, suffix) = match text.find(|c: char| c.is_ascii_alphabetic()) {
        Some(index) => text.split_at(index),
        None => (text.as_str(), ""),
    };
    let number: u64 = number.trim().parse().ok()?;
    let multiplier = match suffix {
        "b" | "" if unit == 0 => 1,
        "k" | "" if unit == 1 => 1024,
        "m" | "" if unit == 2 => 1024 * 1024,
        "g" | "" if unit == 3 => 1024 * 1024 * 1024,
        "b" => 1,
        "k" => 1024,
        "m" => 1024 * 1024,
        "g" => 1024 * 1024 * 1024,
        _ => return None,
    };
    Some(number * multiplier)
}

/// Combine files: the output name.
pub fn show_combine_dialog(
    parent: &gtk4::ApplicationWindow,
    default_output: &str,
    sender: ComponentSender<AppModel>,
) {
    prompt(
        parent,
        &t("Combine files..."),
        &t("Combine to:"),
        default_output,
        &t("OK"),
        move |name| sender.input(Msg::CombineTo(std::path::PathBuf::from(name))),
    );
}

/// Properties: a read-only table of what is known about the item.
pub fn show_properties(parent: &gtk4::ApplicationWindow, rows: &[PropertyRow]) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Properties"))
        .default_width(520)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    for (key, value) in rows {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let name = gtk4::Label::new(Some(key));
        name.set_xalign(0.0);
        name.set_width_chars(14);
        name.add_css_class("dim-label");
        let text = gtk4::Label::new(Some(value));
        text.set_xalign(0.0);
        text.set_selectable(true);
        text.set_wrap(true);
        text.set_hexpand(true);
        row.append(&name);
        row.append(&text);
        outer.append(&row);
    }

    let ok = gtk4::Button::with_label(&t("OK"));
    ok.set_halign(gtk4::Align::End);
    ok.add_css_class("suggested-action");
    let closer = dialog.clone();
    ok.connect_clicked(move |_| closer.close());
    outer.append(&ok);

    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));
    escape_closes(&dialog);
    dialog.present();
}

/// The file viewer (F3): the text of a file, read-only.
pub fn show_viewer(parent: &gtk4::ApplicationWindow, title: &str, content: &str) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(760)
        .default_height(560)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(8);
    outer.set_margin_bottom(8);
    outer.set_margin_start(8);
    outer.set_margin_end(8);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    let text = gtk4::TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.buffer().set_text(content);
    scroll.set_child(Some(&text));
    outer.append(&scroll);

    let ok = gtk4::Button::with_label(&t("Close"));
    ok.set_halign(gtk4::Align::End);
    let closer = dialog.clone();
    ok.connect_clicked(move |_| closer.close());
    outer.append(&ok);

    dialog.set_child(Some(&outer));
    escape_closes(&dialog);
    dialog.present();
}

/// The live benchmark window: it opens before the first measurement and
/// keeps the report, the progress and the Stop button of the run.
pub struct BenchmarkView {
    pub window: gtk4::Window,
    pub buffer: gtk4::TextBuffer,
    pub text: gtk4::TextView,
    pub progress: gtk4::ProgressBar,
    pub stop: gtk4::Button,
    /// True while the benchmark job is running; closing the window then
    /// cancels the engine process.
    pub running: std::cell::Cell<bool>,
}

impl BenchmarkView {
    /// Clear the previous run and show the window again.
    pub fn reset(&self) {
        self.buffer.set_text("");
        self.set_percent(0);
        self.stop.set_sensitive(true);
        self.running.set(true);
        self.window.present();
    }

    /// Append one finished dictionary block and keep the view at the end.
    pub fn append(&self, text: &str) {
        let mut end = self.buffer.end_iter();
        self.buffer.insert(&mut end, text);
        // The new lines reach the scroll adjustment only after the next
        // layout; scrolling now would clamp to the old bottom.
        let view = self.text.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            let mut end = view.buffer().end_iter();
            view.scroll_to_iter(&mut end, 0.0, true, 0.0, 1.0);
        });
    }

    pub fn set_percent(&self, percent: i32) {
        let percent = percent.clamp(0, 100);
        self.progress.set_fraction(percent as f64 / 100.0);
        self.progress.set_text(Some(&format!("{percent}%")));
    }

    /// The job is over: Stop goes quiet and the window stays for reading.
    pub fn finish(&self, cancelled: bool) {
        self.stop.set_sensitive(false);
        self.running.set(false);
        if cancelled {
            self.append(&format!("\n{}\n", t("Operation cancelled.")));
        } else {
            self.set_percent(100);
        }
    }
}

/// Opens the benchmark window immediately.  The caller starts the job and
/// feeds the blocks through the messages, so the run never waits for the
/// window to appear.
pub fn show_benchmark(
    parent: &gtk4::ApplicationWindow,
    sender: ComponentSender<AppModel>,
) -> BenchmarkView {
    let window = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Benchmark"))
        .default_width(760)
        .default_height(560)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(10);
    outer.set_margin_bottom(10);
    outer.set_margin_start(10);
    outer.set_margin_end(10);

    let progress = gtk4::ProgressBar::new();
    progress.set_show_text(true);
    progress.set_fraction(0.0);
    progress.set_text(Some("0%"));
    outer.append(&progress);

    let text = gtk4::TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.set_cursor_visible(false);
    let buffer = text.buffer();
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&text));
    outer.append(&scroll);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let stop = gtk4::Button::with_label(&t("Stop"));
    let close = gtk4::Button::with_label(&t("Close"));
    buttons.append(&stop);
    buttons.append(&close);
    outer.append(&buttons);

    window.set_child(Some(&outer));
    window.set_default_widget(Some(&close));

    {
        let sender = sender.clone();
        stop.connect_clicked(move |button| {
            button.set_sensitive(false);
            sender.input(Msg::BenchmarkStop);
        });
    }
    {
        let weak = window.downgrade();
        close.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        });
    }
    {
        let sender = sender.clone();
        window.connect_close_request(move |_| {
            sender.input(Msg::BenchmarkWindowClosed);
            gtk4::glib::Propagation::Proceed
        });
    }
    escape_closes(&window);

    let view = BenchmarkView {
        window,
        buffer,
        text,
        progress,
        stop,
        running: std::cell::Cell::new(false),
    };
    view.reset();
    view
}

/// A volume of the set is missing: say which one and let the user pick
/// the first volume by hand.
pub fn show_missing_volume_dialog(
    parent: &gtk4::ApplicationWindow,
    side: crate::jobs::Side,
    missing: &str,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr_format("Missing volume: %1", &[missing]))
        .default_width(420)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    let label = gtk4::Label::new(Some(&tr_format("Missing volume: %1", &[missing])));
    label.set_xalign(0.0);
    label.set_wrap(true);
    outer.append(&label);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let open = gtk4::Button::with_label(&t("Open Archive..."));
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    buttons.append(&cancel);
    buttons.append(&open);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let sender = sender.clone();
        let dialog = dialog.clone();
        open.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::new();
            let sender = sender.clone();
            let closer = dialog.clone();
            let chosen = move |result: Result<gtk4::gio::File, gtk4::glib::Error>| {
                if let Ok(file) = result {
                    if let Some(path) = file.path() {
                        sender.input(Msg::OpenExactArchive(side, path));
                    }
                }
                closer.close();
            };
            chooser.open(Some(&dialog), None::<&gtk4::gio::Cancellable>, chosen);
        });
    }
    dialog.set_default_widget(Some(&open));
    escape_closes(&dialog);
    dialog.present();
}

/// The modal report of a failed operation (the extraction window of
/// 7zFM keeps its errors in the window; here they wait until the work is
/// over and then stand in front of the main window until dismissed).
pub fn show_error_dialog(parent: &gtk4::ApplicationWindow, message: &str) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .title(t("zipbox failed"))
        .default_width(560)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    let label = gtk4::Label::new(Some(message));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    // The text can be long (one line per failed archive): a scroll keeps
    // the dialog usable and the whole report copyable.
    label.set_selectable(true);
    label.set_max_width_chars(70);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&label));
    scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    scroll.set_max_content_height(320);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_width(560);
    outer.append(&scroll);

    let ok = gtk4::Button::with_label(&t("OK"));
    ok.set_halign(gtk4::Align::End);
    ok.add_css_class("suggested-action");
    {
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| dialog.close());
    }
    outer.append(&ok);

    dialog.set_child(Some(&outer));
    escape_closes(&dialog);
    // Presenting a modal transient window raises it above the main
    // window, which is where the pointer still is after the operation.
    dialog.present();
    ok.grab_focus();
}

/// Options (Tools ▸ Options): the six pages of the Windows dialog.
///
/// The controls edit a draft.  Cancel closes the window and discards
/// it; Apply hands the draft to the model and writes the settings file
/// at once; OK does the same and closes.
pub fn show_options(
    parent: &gtk4::ApplicationWindow,
    state: OptionsState,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Options..."))
        .default_width(640)
        .default_height(440)
        .build();

    let draft = std::rc::Rc::new(std::cell::RefCell::new(state));

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let body = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    body.set_vexpand(true);

    // The page list on the left, the pages on the right.
    let pages = gtk4::Stack::new();
    pages.set_hexpand(true);
    pages.set_vexpand(true);

    let names = [
        ("system", t("System")),
        ("filemanagers", t("File manager")),
        ("sevenzip", "7-Zip".to_string()),
        ("folders", t("Folders")),
        ("editor", t("Editor")),
        ("settings", t("Settings")),
        ("language", t("Language")),
    ];
    let sidebar = gtk4::ListBox::new();
    sidebar.set_selection_mode(gtk4::SelectionMode::Single);
    sidebar.set_width_request(120);
    for (id, label) in &names {
        let row = gtk4::ListBoxRow::new();
        let text = gtk4::Label::new(Some(label));
        text.set_xalign(0.0);
        text.set_margin_top(6);
        text.set_margin_bottom(6);
        text.set_margin_start(8);
        row.set_child(Some(&text));
        row.set_widget_name(id);
        sidebar.append(&row);
        pages.add_named(&page_for(id, &draft, &dialog, &sender), Some(id));
    }

    {
        let pages = pages.clone();
        sidebar.connect_row_selected(move |_, row| {
            if let Some(row) = row {
                pages.set_visible_child_name(row.widget_name().as_str());
            }
        });
    }
    if let Some(row) = sidebar.row_at_index(0) {
        sidebar.select_row(Some(&row));
    }

    body.append(&sidebar);
    body.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    body.append(&pages);
    outer.append(&body);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);

    let cancel = gtk4::Button::with_label(&t("Cancel"));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    let apply = gtk4::Button::with_label(&t("Apply"));
    {
        let draft = draft.clone();
        let sender = sender.clone();
        apply.connect_clicked(move |_| {
            sender.input(Msg::OptionsApplied(Box::new(draft.borrow().clone())));
        });
    }
    let ok = gtk4::Button::with_label(&t("OK"));
    {
        let draft = draft.clone();
        let sender = sender.clone();
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| {
            sender.input(Msg::OptionsApplied(Box::new(draft.borrow().clone())));
            dialog.close();
        });
    }

    buttons.append(&cancel);
    buttons.append(&apply);
    buttons.append(&ok);
    outer.append(&buttons);

    dialog.set_child(Some(&outer));
    // Esc and the window's own close button are a Cancel: the draft is
    // dropped and the model already has the old values.
    escape_closes(&dialog);
    dialog.present();
}

/// One page of the Options dialog.  Every control edits the shared
/// draft; nothing reaches the model until the dialog is applied.
fn page_for(
    id: &str,
    draft: &std::rc::Rc<std::cell::RefCell<OptionsState>>,
    dialog: &gtk4::Window,
    sender: &ComponentSender<AppModel>,
) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(8);
    outer.set_margin_bottom(8);
    outer.set_margin_start(8);
    outer.set_margin_end(8);

    let text = |what: &str| {
        let label = gtk4::Label::new(Some(what));
        label.set_xalign(0.0);
        label.set_wrap(true);
        label
    };

    let state = draft.borrow().clone();
    match id {
        "system" => {
            let exe = std::env::current_exe()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|_| t("unknown"));
            outer.append(&value_row(&t("Program"), "zipbox"));
            outer.append(&value_row(&t("Version"), env!("CARGO_PKG_VERSION")));
            outer.append(&value_row(&t("Program file"), &exe));
            outer.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            outer.append(&text(&t(
                "Archive files are opened with zipbox when it is the default program for them.",
            )));
            outer.append(&text(&t(
                "Set the default program in the file manager, or with xdg-mime.",
            )));
        }
        "filemanagers" => {
            file_manager_page(&outer);
        }
        "sevenzip" => {
            let path = if state.engine_path.trim().is_empty() {
                t("7-Zip engine not found")
            } else {
                state.engine_path.clone()
            };
            let version = if state.engine_version.trim().is_empty() {
                t("unknown")
            } else {
                state.engine_version.clone()
            };
            outer.append(&value_row(&t("Program file"), &path));
            outer.append(&value_row(&t("Version"), &version));
            outer.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            outer.append(&text(&t(
                "All archive operations of the program run through this engine.",
            )));
        }
        "folders" => {
            outer.append(&text(&t(
                "Work folder: 7-Zip keeps the temporary files of an update here.",
            )));
            outer.append(&text(&t("Empty = the system temporary folder.")));
            let draft = draft.clone();
            outer.append(&path_row(
                &state.work_dir,
                true,
                move |value| draft.borrow_mut().work_dir = value,
                dialog,
            ));
        }
        "editor" => {
            outer.append(&text(&t(
                "Editor:  the program F4 opens a file with. Empty = the default application.",
            )));
            let draft = draft.clone();
            outer.append(&path_row(
                &state.editor,
                false,
                move |value| draft.borrow_mut().editor = value,
                dialog,
            ));
        }
        "settings" => {
            let check = gtk4::CheckButton::with_label(&t("Show \"..\" in the lists"));
            check.set_active(state.show_parent);
            {
                let draft = draft.clone();
                check.connect_toggled(move |button| {
                    draft.borrow_mut().show_parent = button.is_active();
                });
            }
            outer.append(&check);

            let auto = gtk4::CheckButton::with_label(&t("Auto Refresh"));
            auto.set_active(state.auto_refresh);
            {
                let draft = draft.clone();
                auto.connect_toggled(move |button| {
                    draft.borrow_mut().auto_refresh = button.is_active();
                });
            }
            outer.append(&auto);
            outer.append(&text(&t(
                "Auto Refresh reloads a folder when it changes on disk.",
            )));

            let skipped = gtk4::CheckButton::with_label(&t(
                "Warn when files are skipped because they already exist",
            ));
            skipped.set_active(state.warn_skipped);
            {
                let draft = draft.clone();
                skipped.connect_toggled(move |button| {
                    draft.borrow_mut().warn_skipped = button.is_active();
                });
            }
            outer.append(&skipped);
            outer.append(&text(&t(
                "After extraction, list the files that were skipped because the target folder already has them.",
            )));

            outer.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            let updates = gtk4::CheckButton::with_label(&t("Check for updates at start-up"));
            updates.set_active(state.check_updates);
            {
                let draft = draft.clone();
                updates.connect_toggled(move |button| {
                    draft.borrow_mut().check_updates = button.is_active();
                });
            }
            outer.append(&updates);
            outer.append(&text(&t(
                "At most once a day, zipbox asks the project page for a newer release. \
                 Nothing is downloaded or installed without your consent.",
            )));

            outer.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            let recent_title = gtk4::Label::new(None);
            recent_title.set_markup(&format!(
                "<b>{}</b>",
                gtk4::glib::markup_escape_text(&t("Recent Archives"))
            ));
            recent_title.set_xalign(0.0);
            outer.append(&recent_title);
            outer.append(&text(&t(
                "Clears File > Recent Archives and the recent files shown in the Open dialog.",
            )));
            let clear_recent = gtk4::Button::with_label(&t("Clear Recent Archives"));
            clear_recent.set_halign(gtk4::Align::Start);
            {
                let sender = sender.clone();
                let button = clear_recent.clone();
                clear_recent.connect_clicked(move |_| {
                    sender.input(Msg::ClearRecentArchives);
                    button.set_sensitive(false);
                });
            }
            outer.append(&clear_recent);
        }
        _ => {
            // Language
            outer.append(&text(&t(
                "Language (takes effect after OK or Apply; the program restarts):",
            )));
            let labels: Vec<&str> = crate::i18n::Language::ALL
                .iter()
                .map(|l| l.label())
                .collect();
            let choices = gtk4::DropDown::from_strings(&labels);
            let current = if state.language.is_empty() {
                crate::i18n::current()
            } else {
                crate::i18n::Language::from_code(&state.language)
            };
            let selected = crate::i18n::Language::ALL
                .iter()
                .position(|language| *language == current)
                .unwrap_or_else(|| {
                    crate::i18n::Language::ALL
                        .iter()
                        .position(|language| *language == crate::i18n::Language::En)
                        .unwrap_or(0)
                });
            choices.set_selected(selected as u32);
            {
                let draft = draft.clone();
                choices.connect_selected_notify(move |drop| {
                    let language = crate::i18n::Language::ALL[drop.selected() as usize];
                    draft.borrow_mut().language = language.code().to_string();
                });
            }
            outer.append(&choices);
        }
    }

    outer.upcast()
}

/// Options ▸ File manager: install and remove the context menus of
/// GNOME Files (Nautilus) and Dolphin (KDE).  The buttons act at once;
/// they are not part of the draft that OK or Apply hands over.
fn file_manager_page(outer: &gtk4::Box) {
    use std::rc::Rc;

    let caption = |what: &str| {
        let label = gtk4::Label::new(Some(what));
        label.set_xalign(0.0);
        label.set_wrap(true);
        label
    };

    outer.append(&caption(&t(
        "The zipbox submenu of the file manager (Extract Here, Add to archive, ...) is separate from this window.",
    )));

    let grid = gtk4::Grid::builder()
        .column_spacing(12)
        .row_spacing(6)
        .build();
    let mut checks = Vec::new();
    let mut states = Vec::new();
    for (row, manager) in crate::fmenus::Manager::ALL.iter().enumerate() {
        let check = gtk4::CheckButton::new();
        check.set_active(true);
        let name = gtk4::Label::new(Some(&manager.label()));
        name.set_xalign(0.0);
        let state = gtk4::Label::new(None);
        state.set_xalign(0.0);
        state.set_hexpand(true);
        state.add_css_class("dim-label");
        grid.attach(&check, 0, row as i32, 1, 1);
        grid.attach(&name, 1, row as i32, 1, 1);
        grid.attach(&state, 2, row as i32, 1, 1);
        checks.push(check);
        states.push(state);
    }
    outer.append(&grid);

    let hint = caption(&t(
        "GNOME Files needs the nautilus-python package to show the menu.",
    ));
    hint.add_css_class("dim-label");
    outer.append(&hint);

    let update_note = caption(&t(
        "A package update puts the system copy back; remove it again after an update.",
    ));
    update_note.add_css_class("dim-label");
    outer.append(&update_note);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_margin_top(6);
    let install = gtk4::Button::with_label(&t("Install for this user"));
    let remove_user = gtk4::Button::with_label(&t("Remove the user copy"));
    buttons.append(&install);
    buttons.append(&remove_user);
    outer.append(&buttons);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let remove_system = gtk4::Button::with_label(&t("Remove for all users..."));
    let refresh = gtk4::Button::with_label(&t("Refresh the file manager"));
    buttons.append(&remove_system);
    buttons.append(&refresh);
    outer.append(&buttons);

    let note = caption("");
    outer.append(&note);

    let flatpak = crate::fmenus::sandboxed();
    let snap = crate::fmenus::snap();
    if flatpak {
        let warning = caption(&t(
            "This copy runs in a sandbox; the file manager of the system cannot be changed from here.",
        ));
        warning.add_css_class("dim-label");
        outer.append(&warning);
        // The sandbox cannot write the host menus; the .deb package can.
        // Point at the release page where it can be downloaded.
        let release = gtk4::LinkButton::with_label(
            "https://github.com/syukugai/zipbox/releases/latest",
            &t("Release Page"),
        );
        release.set_halign(gtk4::Align::Start);
        release.set_tooltip_text(Some(&t("Open the Release Page to check it yourself.")));
        outer.append(&release);
    } else if snap {
        let hint = caption(&t(
            "Snap file manager menus need the personal-files interface. Connect it first: sudo snap connect zipbox:dot-local-share-file-managers",
        ));
        hint.add_css_class("dim-label");
        outer.append(&hint);
    }

    let selected: Rc<dyn Fn() -> Vec<crate::fmenus::Manager>> = {
        let checks = checks.clone();
        Rc::new(move || {
            crate::fmenus::Manager::ALL
                .iter()
                .enumerate()
                .filter(|(index, _)| checks[*index].is_active())
                .map(|(_, manager)| *manager)
                .collect()
        })
    };

    let reload: Rc<dyn Fn()> = {
        let selected = selected.clone();
        let states = states.clone();
        let install = install.clone();
        let remove_user = remove_user.clone();
        let remove_system = remove_system.clone();
        let refresh = refresh.clone();
        Rc::new(move || {
            let status = crate::fmenus::status();
            for (index, manager) in crate::fmenus::Manager::ALL.iter().enumerate() {
                states[index].set_text(&menu_state(status, *manager));
            }
            let managers = selected();
            let allowed = !crate::fmenus::sandboxed();
            let snap = crate::fmenus::snap();
            // A user copy underneath a system copy would only be a
            // second menu saying the same thing; leave those out.
            let installable = managers.iter().any(|manager| !status.system(*manager));
            install.set_sensitive(allowed && installable);
            remove_user.set_sensitive(allowed && status.any_user(&managers));
            remove_system.set_sensitive(allowed && !snap && status.any_system(&managers));
            refresh.set_sensitive(allowed && !snap && status.any_selected(&managers));
        })
    };
    reload();

    for check in &checks {
        let reload = reload.clone();
        check.connect_toggled(move |_| reload());
    }

    {
        let selected = selected.clone();
        let reload = reload.clone();
        let note = note.clone();
        install.connect_clicked(move |_| {
            let status = crate::fmenus::status();
            let managers: Vec<crate::fmenus::Manager> = selected()
                .into_iter()
                .filter(|manager| !status.system(*manager))
                .collect();
            if managers.is_empty() {
                return;
            }
            match crate::fmenus::install(
                crate::fmenus::Scope::User,
                &managers,
                &crate::fmenus::binary_path(),
            ) {
                Ok(()) => {
                    crate::fmenus::refresh_in_background();
                    if crate::fmenus::snap() {
                        note.set_text(&t(
                            "The menus are installed for this user. Restart the file manager to load them.",
                        ));
                    } else {
                        note.set_text(&t(
                            "The menus are installed for this user; a running file manager was restarted.",
                        ));
                    }
                }
                Err(error) => note.set_text(&error),
            }
            reload();
        });
    }
    {
        let selected = selected.clone();
        let reload = reload.clone();
        let note = note.clone();
        remove_user.connect_clicked(move |_| {
            match crate::fmenus::uninstall(crate::fmenus::Scope::User, &selected()) {
                Ok(()) => {
                    crate::fmenus::refresh_in_background();
                    note.set_text(&t("The user copy of the menus is removed."));
                }
                Err(error) => note.set_text(&error),
            }
            reload();
        });
    }
    {
        let selected = selected.clone();
        let reload = reload.clone();
        let note = note.clone();
        let button = remove_system.clone();
        remove_system.connect_clicked(move |_| {
            let files = crate::fmenus::system_files(&selected());
            if files.is_empty() {
                return;
            }
            note.set_text(&t("Deleting..."));
            button.set_sensitive(false);
            let reload = reload.clone();
            let note = note.clone();
            crate::background::run(
                move || crate::fmenus::remove_system(&files),
                move |result| {
                    match result {
                        Ok(()) => {
                            crate::fmenus::refresh_in_background();
                            note.set_text(&t("The system copy of the menus is removed."));
                        }
                        Err(error) => note.set_text(&error),
                    }
                    reload();
                },
            );
        });
    }
    {
        let note = note.clone();
        refresh.connect_clicked(move |_| {
            crate::fmenus::refresh_in_background();
            note.set_text(&t("The file manager was restarted."));
        });
    }
}

/// The state line of one file manager in Options ▸ File manager.
fn menu_state(status: crate::fmenus::Status, manager: crate::fmenus::Manager) -> String {
    match (status.user(manager), status.system(manager)) {
        (false, false) => t("Not installed"),
        (true, false) => t("Installed for this user"),
        (false, true) => t("Installed for all users"),
        (true, true) => t("Installed for all users and this user"),
    }
}

/// One name/value row of the information pages.
fn value_row(name: &str, value: &str) -> gtk4::Widget {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let name = gtk4::Label::new(Some(name));
    name.set_xalign(0.0);
    name.set_width_chars(14);
    name.add_css_class("dim-label");
    let value = gtk4::Label::new(Some(value));
    value.set_xalign(0.0);
    value.set_selectable(true);
    value.set_wrap(true);
    value.set_hexpand(true);
    row.append(&name);
    row.append(&value);
    row.upcast()
}

/// An editable path with a Browse button; changes go to the draft as
/// they happen.
fn path_row(
    value: &str,
    choose_folder: bool,
    on_change: impl Fn(String) + 'static,
    dialog: &gtk4::Window,
) -> gtk4::Widget {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let entry = gtk4::Entry::new();
    entry.set_text(value);
    entry.set_hexpand(true);
    let browse = gtk4::Button::with_label("...");
    browse.set_tooltip_text(Some(&t("Browse...")));
    row.append(&entry);
    row.append(&browse);

    {
        let on_change = std::rc::Rc::new(on_change);
        entry.connect_changed(move |entry| on_change(entry.text().to_string()));
    }
    {
        let entry = entry.clone();
        let dialog = dialog.clone();
        browse.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::new();
            let entry = entry.clone();
            let dialog = dialog.clone();
            let chosen = move |result: Result<gtk4::gio::File, gtk4::glib::Error>| {
                if let Ok(file) = result {
                    if let Some(path) = file.path() {
                        entry.set_text(&path.display().to_string());
                    }
                }
            };
            if choose_folder {
                chooser.select_folder(Some(&dialog), None::<&gtk4::gio::Cancellable>, chosen);
            } else {
                chooser.open(Some(&dialog), None::<&gtk4::gio::Cancellable>, chosen);
            }
        });
    }

    row.upcast()
}

/// "Ask before overwrite": the target already holds some of the files.
/// The dialog walks through them one at a time; a check box spreads an
/// answer over everything that is left.
#[allow(clippy::too_many_arguments)]
pub fn show_conflict_dialog(
    parent: &gtk4::ApplicationWindow,
    request: zs_engine::ExtractRequest,
    target: std::path::PathBuf,
    files: Vec<String>,
    dirs: Vec<String>,
    conflicts: Vec<String>,
    strip_root: Option<String>,
    sender: ComponentSender<AppModel>,
) {
    let plan_sender = sender.clone();
    let cancel_sender = sender.clone();
    show_conflict_dialog_ui(
        parent,
        conflicts,
        move |actions| {
            plan_sender.input(Msg::ExtractPlan {
                request: request.clone(),
                target: target.clone(),
                files: files.clone(),
                dirs: dirs.clone(),
                actions,
                strip_root: strip_root.clone(),
            });
        },
        move || cancel_sender.input(Msg::ExtractCancelled),
    );
}

/// The answers one click of the conflict dialog gives: the file at
/// `index`, and with `apply_to_rest` every file after it.  The second
/// value is the next file that still needs an answer, or the list
/// length when the click finished the dialog.
fn conflict_answers(
    conflicts: &[String],
    index: usize,
    action: crate::jobs::ConflictAction,
    apply_to_rest: bool,
) -> (Vec<(String, crate::jobs::ConflictAction)>, usize) {
    let end = if apply_to_rest {
        conflicts.len()
    } else {
        (index + 1).min(conflicts.len())
    };
    let answers = conflicts[index..end]
        .iter()
        .map(|entry| (entry.clone(), action))
        .collect();
    (answers, end)
}

/// The conflict list itself.  `on_answer` gets one answer per existing
/// file; `on_cancel` runs when the window is closed without one.  The
/// command line mode runs a main loop around this, so the extraction
/// waits for the answer just like the window does.
///
/// One file is asked at a time: the three answers take effect on the
/// spot, so there is no separate confirmation button.  The answers are
/// collected before the extraction starts, so closing the window early
/// leaves the target folder untouched.
pub fn show_conflict_dialog_ui<W, F, C>(
    parent: &W,
    conflicts: Vec<String>,
    on_answer: F,
    on_cancel: C,
) where
    W: IsA<gtk4::Window>,
    F: Fn(Vec<(String, crate::jobs::ConflictAction)>) + 'static,
    C: Fn() + 'static,
{
    show_conflict_dialog_inner(
        parent,
        conflicts,
        &t("Auto rename"),
        true,
        on_answer,
        on_cancel,
    );
}

/// The right-drag prompt: copy the dropped files into the target folder,
/// move them there, or cancel before anything is touched.
pub fn show_drop_choice_dialog(
    parent: &gtk4::ApplicationWindow,
    sender: ComponentSender<AppModel>,
) {
    use std::cell::Cell;
    use std::rc::Rc;

    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Copy or Move"))
        .default_width(460)
        .resizable(false)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let message = gtk4::Label::new(Some(&t("Copy or move the dropped items here?")));
    message.set_xalign(0.0);
    message.set_wrap(true);
    outer.append(&message);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let copy = gtk4::Button::with_label(&t("Copy here"));
    let moving = gtk4::Button::with_label(&t("Move here"));
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    buttons.append(&copy);
    buttons.append(&moving);
    buttons.append(&cancel);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    let answered = Rc::new(Cell::new(false));
    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let answered = answered.clone();
        copy.connect_clicked(move |_| {
            answered.set(true);
            sender.input(Msg::DropChoice { moving: false });
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let answered = answered.clone();
        moving.connect_clicked(move |_| {
            answered.set(true);
            sender.input(Msg::DropChoice { moving: true });
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    dialog.set_default_widget(Some(&copy));
    {
        let sender = sender.clone();
        let answered = answered.clone();
        dialog.connect_close_request(move |_| {
            if !answered.get() {
                sender.input(Msg::LocalCancelled);
            }
            gtk4::glib::Propagation::Proceed
        });
    }
    escape_closes(&dialog);
    dialog.present();
    copy.grab_focus();
}

/// The conflict dialog for a local copy or move: Overwrite, Rename or
/// Cancel.  The same file is kept on a rename; the new copy gets a free
/// name next to it.
pub fn show_local_conflict_dialog(
    parent: &gtk4::ApplicationWindow,
    conflicts: Vec<String>,
    sender: ComponentSender<AppModel>,
) {
    let plan_sender = sender.clone();
    let cancel_sender = sender;
    show_conflict_dialog_inner(
        parent,
        conflicts,
        &t("Rename"),
        false,
        move |actions| plan_sender.input(Msg::LocalPlan { actions }),
        move || cancel_sender.input(Msg::LocalCancelled),
    );
}

fn show_conflict_dialog_inner<W, F, C>(
    parent: &W,
    conflicts: Vec<String>,
    rename_label: &str,
    show_skip: bool,
    on_answer: F,
    on_cancel: C,
) where
    W: IsA<gtk4::Window>,
    F: Fn(Vec<(String, crate::jobs::ConflictAction)>) + 'static,
    C: Fn() + 'static,
{
    use crate::jobs::ConflictAction;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    if conflicts.is_empty() {
        // Nothing to ask about; the caller's default applies.
        on_answer(Vec::new());
        return;
    }

    let total = conflicts.len();
    let conflicts = Rc::new(conflicts);
    let index = Rc::new(Cell::new(0usize));
    let answers: Rc<RefCell<Vec<(String, ConflictAction)>>> = Rc::new(RefCell::new(Vec::new()));
    let answered = Rc::new(Cell::new(false));
    let on_answer = Rc::new(on_answer);
    let on_cancel = Rc::new(on_cancel);

    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Confirm file replace"))
        .default_width(if total > 1 { 430 } else { 400 })
        .default_height(if total > 1 { 230 } else { 150 })
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let message = gtk4::Label::new(None);
    message.set_xalign(0.0);
    message.set_wrap(true);
    if total == 1 {
        message.set_text(&crate::i18n::format("%1 already exists.", &[&conflicts[0]]));
    } else {
        message.set_text(&crate::i18n::format(
            "%1 file(s) already exist in the target folder",
            &[&total.to_string()],
        ));
    }
    outer.append(&message);

    // The name of the file being asked about, shown under the count.
    let name = gtk4::Label::new(None);
    name.set_xalign(0.0);
    name.set_wrap(true);
    let show_name: Rc<dyn Fn(usize)> = {
        let dialog = dialog.clone();
        let name = name.clone();
        let conflicts = conflicts.clone();
        Rc::new(move |at: usize| {
            let title = format!(
                "{} ({}/{})",
                t("Confirm file replace"),
                at + 1,
                conflicts.len()
            );
            gtk4::prelude::GtkWindowExt::set_title(&dialog, Some(&title));
            name.set_markup(&format!(
                "<b>{}</b>",
                gtk4::glib::markup_escape_text(&conflicts[at])
            ));
        })
    };

    let apply_to_rest =
        gtk4::CheckButton::with_label(&t("Use the same answer for the remaining files"));
    apply_to_rest.set_active(false);
    if total > 1 {
        outer.append(&name);
        outer.append(&apply_to_rest);
        show_name(0);
    }

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    // The window has room below the question: keep the answers at its
    // bottom edge instead of leaving the gap under them.
    buttons.set_valign(gtk4::Align::End);
    buttons.set_vexpand(true);
    let add = |label: String, action: ConflictAction, suggested: bool| {
        let button = gtk4::Button::with_label(&label);
        if suggested {
            button.add_css_class("suggested-action");
        }
        let dialog = dialog.clone();
        let conflicts = conflicts.clone();
        let index = index.clone();
        let answers = answers.clone();
        let answered = answered.clone();
        let on_answer = on_answer.clone();
        let apply_to_rest = apply_to_rest.clone();
        let show_name = show_name.clone();
        button.connect_clicked(move |_| {
            let at = index.get();
            let (decided, next) =
                conflict_answers(&conflicts, at, action, apply_to_rest.is_active());
            answers.borrow_mut().extend(decided);
            if next >= conflicts.len() {
                answered.set(true);
                let all = std::mem::take(&mut *answers.borrow_mut());
                on_answer(all);
                dialog.close();
            } else {
                index.set(next);
                show_name(next);
            }
        });
        button
    };
    let overwrite = add(t("Overwrite"), ConflictAction::Overwrite, true);
    buttons.append(&overwrite);
    buttons.append(&add(
        rename_label.to_string(),
        ConflictAction::Rename,
        false,
    ));
    if show_skip {
        buttons.append(&add(t("Skip"), ConflictAction::Skip, false));
    }
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    buttons.append(&cancel);
    outer.append(&buttons);

    dialog.set_child(Some(&outer));
    {
        let on_cancel = on_cancel.clone();
        let answered = answered.clone();
        dialog.connect_close_request(move |_| {
            if !answered.get() {
                on_cancel();
            }
            gtk4::glib::Propagation::Proceed
        });
    }
    dialog.set_default_widget(Some(&overwrite));
    escape_closes(&dialog);
    dialog.present();
    overwrite.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::conflict_answers;
    use crate::jobs::ConflictAction;

    fn names() -> Vec<String> {
        ["a.txt", "b.txt", "c.txt"]
            .iter()
            .map(|name| name.to_string())
            .collect()
    }

    #[test]
    fn one_click_answers_one_file() {
        let (answers, next) = conflict_answers(&names(), 0, ConflictAction::Overwrite, false);
        assert_eq!(
            answers,
            vec![("a.txt".to_string(), ConflictAction::Overwrite)]
        );
        assert_eq!(next, 1);
    }

    #[test]
    fn apply_to_rest_answers_the_whole_tail() {
        let (answers, next) = conflict_answers(&names(), 1, ConflictAction::Skip, true);
        assert_eq!(
            answers,
            vec![
                ("b.txt".to_string(), ConflictAction::Skip),
                ("c.txt".to_string(), ConflictAction::Skip),
            ]
        );
        assert_eq!(next, 3);
    }

    #[test]
    fn the_last_file_finishes_the_list() {
        let (answers, next) = conflict_answers(&names(), 2, ConflictAction::Rename, false);
        assert_eq!(answers, vec![("c.txt".to_string(), ConflictAction::Rename)]);
        assert_eq!(next, 3);
    }
}

/// The files an extraction left behind because they already existed in
/// the target folder.  Shown once, after the whole operation.
#[allow(clippy::items_after_test_module)]
pub fn show_skipped_files_dialog(parent: &gtk4::ApplicationWindow, skipped: &[std::path::PathBuf]) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Files not extracted"))
        .default_width(560)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let message = gtk4::Label::new(Some(&t(
        "These files were not extracted because they already exist in the target folder:",
    )));
    message.set_xalign(0.0);
    message.set_wrap(true);
    outer.append(&message);

    let view = gtk4::TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_monospace(true);
    let text = skipped
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    view.buffer().set_text(&text);
    let scrolled = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .min_content_height(140)
        .max_content_height(320)
        .build();
    scrolled.set_child(Some(&view));
    outer.append(&scrolled);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let ok = gtk4::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    {
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| dialog.close());
    }
    buttons.append(&ok);
    outer.append(&buttons);

    dialog.set_child(Some(&outer));
    dialog.set_default_widget(Some(&ok));
    escape_closes(&dialog);
    dialog.present();
}
