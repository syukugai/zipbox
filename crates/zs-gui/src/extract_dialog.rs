//! The Extract dialog (F5).
//!
//! The field list follows `GUI/ExtractDialog.rc` of the Windows 7-Zip
//! File Manager (see `docs/7ZIP-FM-SPEC.md` §6.1): the target with its
//! name placeholder, the path mode, `-spe`, the five overwrite modes and
//! the password.  "Restore file security" is NTFS-only and is left out.

use gtk4::prelude::*;
use relm4::ComponentSender;

use zs_engine::{ExtractRequest, OverwriteMode, PathMode};

use crate::app::Msg;
use crate::i18n::t;

/// What the Extract dialog returns.
#[derive(Debug, Clone)]
pub struct ExtractChoice {
    pub request: ExtractRequest,
    /// "Ask before overwrite" was picked: the caller checks for
    /// conflicts and asks before starting the engine.
    pub ask: bool,
}

/// Opens the Extract dialog.  `request` carries the archive, the items
/// and the password already known; the dialog lets the user change the
/// rest.
pub fn show_extract_dialog(
    parent: &gtk4::ApplicationWindow,
    request: ExtractRequest,
    sender: ComponentSender<crate::app::AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Extract"))
        .default_width(520)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let caption = |what: &str| {
        let label = gtk4::Label::new(Some(what));
        label.set_xalign(0.0);
        label
    };

    // ---- target folder ------------------------------------------------
    outer.append(&caption(&t("Extract to:")));
    let target_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let target_entry = gtk4::Entry::new();
    target_entry.set_hexpand(true);
    target_entry.set_text(&request.output_dir.to_string_lossy());
    let browse = gtk4::Button::with_label("...");
    browse.set_tooltip_text(Some(&t("Browse...")));
    target_row.append(&target_entry);
    target_row.append(&browse);
    outer.append(&target_row);

    {
        let entry = target_entry.clone();
        let dialog = dialog.clone();
        browse.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::new();
            chooser.set_title(&t("Extract to:"));
            let entry = entry.clone();
            let dialog = dialog.clone();
            chooser.select_folder(
                Some(&dialog),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if let Ok(folder) = result {
                        if let Some(path) = folder.path() {
                            entry.set_text(&path.to_string_lossy());
                        }
                    }
                },
            );
        });
    }

    // ---- the name of the folder to create ------------------------------
    // The Windows dialog carries "*" for "the name of the archive".
    outer.append(&caption(&t("Create a new folder:")));
    let name_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let name_enable = gtk4::CheckButton::new();
    let name_entry = gtk4::Entry::new();
    name_entry.set_hexpand(true);
    name_entry.set_text("*");
    name_row.append(&name_enable);
    name_row.append(&name_entry);
    outer.append(&name_row);
    {
        let entry = name_entry.clone();
        name_enable.connect_toggled(move |button| {
            entry.set_sensitive(button.is_active());
        });
        name_entry.set_sensitive(false);
    }

    // ---- path mode ----------------------------------------------------
    let path_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    path_row.append(&caption(&t("Path mode:")));
    let path_mode = gtk4::DropDown::from_strings(&[
        &t("Full pathnames"),
        &t("No pathnames"),
        &t("Absolute pathnames"),
        &t("Relative pathnames"),
    ]);
    path_mode.set_hexpand(true);
    path_mode.set_selected(match request.path_mode {
        PathMode::Full => 0,
        PathMode::NoPaths => 1,
        PathMode::Absolute => 2,
        PathMode::Relative => 3,
    });
    path_row.append(&path_mode);
    outer.append(&path_row);

    // ---- -spe ---------------------------------------------------------
    let eliminate = gtk4::CheckButton::with_label(&t("Eliminate duplication of root folder"));
    eliminate.set_active(request.eliminate_root_duplication);
    outer.append(&eliminate);

    // ---- overwrite mode -----------------------------------------------
    let overwrite_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    overwrite_row.append(&caption(&t("Overwrite mode:")));
    let overwrite = gtk4::DropDown::from_strings(&[
        &t("Ask before overwrite"),
        &t("Overwrite without prompt"),
        &t("Skip existing files"),
        &t("Auto rename"),
        &t("Auto rename existing files"),
    ]);
    overwrite.set_hexpand(true);
    // "Ask" is the friendly default; the engine never sees it.
    overwrite.set_selected(0);
    overwrite_row.append(&overwrite);
    outer.append(&overwrite_row);

    // ---- password -----------------------------------------------------
    let password_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    password_row.append(&caption(&t("Password:")));
    let password = gtk4::PasswordEntry::new();
    password.set_hexpand(true);
    password.set_show_peek_icon(true);
    password.set_text(&request.password);
    password_row.append(&password);
    outer.append(&password_row);

    // ---- buttons ------------------------------------------------------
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

    // ---- behaviour ----------------------------------------------------
    {
        let dialog = dialog.clone();
        let base = request;
        let target_entry = target_entry.clone();
        let sender = sender.clone();
        ok.connect_clicked(move |_| {
            let mut request = base.clone();
            // The name of the folder to create: "*" is the archive name.
            let mut target = std::path::PathBuf::from(target_entry.text().to_string());
            if name_enable.is_active() {
                let name = name_entry.text().to_string();
                let name = name.trim();
                if !name.is_empty() {
                    let stem = base
                        .archive
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    target = target.join(name.replace('*', &stem));
                }
            }
            request.output_dir = target;
            request.password = password.text().to_string();
            request.eliminate_root_duplication = eliminate.is_active();
            request.path_mode = match path_mode.selected() {
                1 => PathMode::NoPaths,
                2 => PathMode::Absolute,
                3 => PathMode::Relative,
                _ => PathMode::Full,
            };
            request.restore_paths = request.path_mode != PathMode::NoPaths;
            let (ask, overwrite_mode) = match overwrite.selected() {
                1 => (false, OverwriteMode::Overwrite),
                2 => (false, OverwriteMode::Skip),
                3 => (false, OverwriteMode::AutoRenameExtracting),
                4 => (false, OverwriteMode::AutoRenameExisting),
                _ => (true, OverwriteMode::Overwrite),
            };
            request.overwrite = overwrite_mode;
            sender.input(Msg::ExtractChosen(Box::new(ExtractChoice { request, ask })));
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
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

    target_entry.grab_focus();
    dialog.present();
}
