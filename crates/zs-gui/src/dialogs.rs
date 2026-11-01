//! The small dialogs of the File menu: Rename, Copy To, Move To,
//! Create File, Link, Split, Combine, Properties and the file viewer.
//!
//! They follow the field lists of `docs/7ZIP-FM-SPEC.md` §6.3.  Each one
//! hands its answer back as a [`Msg`], the way the Extract and Compress
//! dialogs do.

use gtk4::prelude::*;
use relm4::ComponentSender;

use crate::app::{AppModel, Msg};
use crate::i18n::t;

/// The values the Options dialog edits.
#[derive(Debug, Clone, Default)]
pub struct OptionsState {
    pub editor: String,
    pub work_dir: String,
    pub language: String,
    pub show_parent: bool,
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

/// Options (Tools ▸ Options): the six pages of the Windows dialog.
/// System and 7-Zip describe the integration, Folders and Editor edit
/// paths, Settings has the list switches, Language picks the interface
/// language (the program speaks it in new windows when this dialog
/// closes).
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
        .default_height(420)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    // The page list on the left, the pages on the right.
    let pages = gtk4::Stack::new();
    pages.set_hexpand(true);
    pages.set_vexpand(true);

    let names = [
        ("system", t("System")),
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
        pages.add_named(&page_for(id, &state, &sender, &dialog), Some(id));
    }

    {
        let pages = pages.clone();
        sidebar.connect_row_selected(move |_, row| {
            if let Some(row) = row {
                pages.set_visible_child_name(row.widget_name().as_str());
            }
        });
    }

    outer.append(&sidebar);
    outer.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    outer.append(&pages);
    dialog.set_child(Some(&outer));
    escape_closes(&dialog);
    {
        // The language lives in the windows themselves, so the program
        // hears of a change only when this dialog closes.
        let sender = sender.clone();
        dialog.connect_close_request(move |_| {
            sender.input(Msg::OptionsClosed);
            gtk4::glib::Propagation::Proceed
        });
    }
    dialog.present();
}

/// One page of the Options dialog.  The path pages edit their value
/// directly through the sender, so closing the dialog with OK is not
/// required - the value is taken as it is typed and saved at exit.
fn page_for(
    id: &str,
    state: &OptionsState,
    sender: &ComponentSender<AppModel>,
    dialog: &gtk4::Window,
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

    match id {
        "system" => {
            outer.append(&text(&t(
                "Archive files are opened with 7zipShell when it is the default program for them.",
            )));
            outer.append(&text(&t(
                "Set the default program in the file manager, or with xdg-mime.",
            )));
        }
        "sevenzip" => {
            outer.append(&text(&t(
                "The file manager context menus (Extract Here, Add to archive, ...) come with a later version.",
            )));
        }
        "folders" => {
            outer.append(&text(&t(
                "Work folder: 7-Zip keeps the temporary files of an update here.",
            )));
            outer.append(&path_row(&state.work_dir, "work", sender, dialog));
        }
        "editor" => {
            outer.append(&text(&t(
                "Editor:  the program F4 opens a file with. Empty = the default application.",
            )));
            outer.append(&path_row(&state.editor, "editor", sender, dialog));
        }
        "settings" => {
            let check = gtk4::CheckButton::with_label(&t("Show \"..\" in the lists"));
            check.set_active(state.show_parent);
            let sender = sender.clone();
            check.connect_toggled(move |button| {
                sender.input(Msg::OptionsChanged(crate::app::OptionsUpdate::ShowParent(
                    button.is_active(),
                )));
            });
            outer.append(&check);
        }
        _ => {
            // Language
            outer.append(&text(&t(
                "Language (takes effect when this window closes):",
            )));
            let choices = gtk4::DropDown::from_strings(&["English", "中文"]);
            choices.set_selected(if state.language.starts_with("zh") {
                1
            } else {
                0
            });
            let sender = sender.clone();
            choices.connect_selected_notify(move |drop| {
                let language = if drop.selected() == 1 { "zh_CN" } else { "en" };
                sender.input(Msg::OptionsChanged(crate::app::OptionsUpdate::Language(
                    language.to_string(),
                )));
            });
            outer.append(&choices);
        }
    }

    outer.upcast()
}

/// An editable path with a Browse button; changes go to the model as
/// they happen.
fn path_row(
    value: &str,
    which: &'static str,
    sender: &ComponentSender<AppModel>,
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
        let sender = sender.clone();
        entry.connect_changed(move |entry| {
            let value = entry.text().to_string();
            sender.input(Msg::OptionsChanged(match which {
                "editor" => crate::app::OptionsUpdate::Editor(value),
                _ => crate::app::OptionsUpdate::WorkDir(value),
            }));
        });
    }
    {
        let entry = entry.clone();
        let dialog = dialog.clone();
        browse.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::new();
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

    row.upcast()
}

/// "Ask before overwrite": the target already holds some of the files.
/// The engine cannot ask per file from a GUI, so the whole extraction
/// gets one policy - the same answers the Windows dialog offers, given
/// once (Yes to All, No to All, Auto Rename, or stop).
pub fn show_overwrite_dialog(
    parent: &gtk4::ApplicationWindow,
    conflicts: usize,
    request: zs_engine::ExtractRequest,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Confirm file replace"))
        .default_width(480)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let message = gtk4::Label::new(Some(&crate::i18n::format(
        "%1 file(s) already exist in the target folder",
        &[&conflicts.to_string()],
    )));
    message.set_xalign(0.0);
    message.set_wrap(true);
    outer.append(&message);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));

    let add = |label: &str, mode: zs_engine::OverwriteMode| {
        let button = gtk4::Button::with_label(label);
        let dialog = dialog.clone();
        let sender = sender.clone();
        let base = request.clone();
        button.connect_clicked(move |_| {
            let mut request = base.clone();
            request.overwrite = mode;
            sender.input(Msg::ExtractChosen(Box::new(
                crate::extract_dialog::ExtractChoice {
                    request: request.clone(),
                    ask: false,
                },
            )));
            dialog.close();
        });
        buttons.append(&button);
    };
    add(&t("Overwrite all"), zs_engine::OverwriteMode::Overwrite);
    add(&t("Skip all"), zs_engine::OverwriteMode::Skip);
    add(
        &t("Auto rename all"),
        zs_engine::OverwriteMode::AutoRenameExtracting,
    );
    buttons.append(&cancel);
    outer.append(&buttons);

    dialog.set_child(Some(&outer));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    escape_closes(&dialog);
    dialog.present();
}
