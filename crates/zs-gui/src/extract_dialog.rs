//! The Extract and Compress dialogs.
//!
//! These are the dialogs F5 and F7 open.  Each builds a window, fills it
//! with the controls for its options, and sends the request back through
//! the component's message channel when the user presses OK.

use gtk4::prelude::*;
use relm4::ComponentSender;

use zs_engine::{ExtractRequest, OverwriteMode};

use crate::app::Msg;
use crate::i18n::t;

/// What the Extract dialog returns.
#[derive(Debug, Clone)]
pub struct ExtractChoice {
    pub request: ExtractRequest,
}

/// Opens the Extract dialog.  `request` carries the archive, the items
/// and the password already known; the dialog lets the user change the
/// target and the overwrite behaviour.
pub fn show_extract_dialog(
    parent: &gtk4::ApplicationWindow,
    request: ExtractRequest,
    sender: ComponentSender<crate::app::AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Extract"))
        .default_width(480)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    // ---- target folder ------------------------------------------------
    let target_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let target_label = gtk4::Label::new(Some(&t("Extract to:")));
    target_label.set_xalign(0.0);
    target_label.set_width_chars(12);
    let target_entry = gtk4::Entry::new();
    target_entry.set_hexpand(true);
    target_entry.set_text(&request.output_dir.to_string_lossy());
    let browse = gtk4::Button::with_label(&t("Browse..."));
    target_row.append(&target_label);
    target_row.append(&target_entry);
    target_row.append(&browse);
    outer.append(&target_row);

    {
        let entry = target_entry.clone();
        let dialog = dialog.clone();
        browse.connect_clicked(move |_| {
            let chooser = gtk4::FileDialog::builder()
                .title(t("Extract to:"))
                .modal(true)
                .build();
            let entry = entry.clone();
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

    // ---- overwrite mode -----------------------------------------------
    let overwrite_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let overwrite_label = gtk4::Label::new(Some(&t("If the file exists:")));
    overwrite_label.set_xalign(0.0);
    overwrite_label.set_width_chars(12);
    let overwrite = gtk4::DropDown::from_strings(&[
        &t("Overwrite"),
        &t("Skip"),
        &t("Auto rename"),
        &t("Auto rename existing"),
    ]);
    overwrite.set_hexpand(true);
    overwrite.set_selected(match request.overwrite {
        OverwriteMode::Overwrite => 0,
        OverwriteMode::Skip => 1,
        OverwriteMode::AutoRenameExtracting => 2,
        OverwriteMode::AutoRenameExisting => 3,
    });
    overwrite_row.append(&overwrite_label);
    overwrite_row.append(&overwrite);
    outer.append(&overwrite_row);

    // ---- path mode ----------------------------------------------------
    let restore_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let restore_label = gtk4::Label::new(Some(&t("Path mode:")));
    restore_label.set_xalign(0.0);
    restore_label.set_width_chars(12);
    let restore = gtk4::CheckButton::with_label(&t("Restore full paths"));
    restore.set_active(request.restore_paths);
    restore_row.append(&restore_label);
    restore_row.append(&restore);
    outer.append(&restore_row);

    // ---- password -----------------------------------------------------
    let password_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let password_label = gtk4::Label::new(Some(&t("Password:")));
    password_label.set_xalign(0.0);
    password_label.set_width_chars(12);
    let password = gtk4::PasswordEntry::new();
    password.set_hexpand(true);
    password.set_show_peek_icon(true);
    password.set_text(&request.password);
    password_row.append(&password_label);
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

    // ---- behaviour ----------------------------------------------------
    {
        let dialog_for_cb = dialog.clone();
        let sender_for_cb = sender.clone();
        let target_entry_for_cb = target_entry.clone();
        let overwrite_for_cb = overwrite.clone();
        let restore_for_cb = restore.clone();
        let password_for_cb = password.clone();
        let request_for_cb = request.clone();
        ok.connect_clicked(move |_| {
            let mut request = request_for_cb.clone();
            request.output_dir = std::path::PathBuf::from(target_entry_for_cb.text().as_str());
            request.overwrite = match overwrite_for_cb.selected() {
                0 => OverwriteMode::Overwrite,
                1 => OverwriteMode::Skip,
                2 => OverwriteMode::AutoRenameExtracting,
                _ => OverwriteMode::AutoRenameExisting,
            };
            request.restore_paths = restore_for_cb.is_active();
            request.password = password_for_cb.text().to_string();
            sender_for_cb.input(Msg::ExtractChosen(Box::new(ExtractChoice { request })));
            dialog_for_cb.close();
        });
    }

    {
        let dialog_for_cb = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog_for_cb.close();
        });
    }

    // Enter accepts, Escape cancels - on the window, so it works no
    // matter which widget has focus.
    {
        let dialog_for_cb = dialog.clone();
        let sender_for_cb = sender.clone();
        let target_entry_for_cb = target_entry.clone();
        let overwrite_for_cb = overwrite.clone();
        let restore_for_cb = restore.clone();
        let password_for_cb = password.clone();
        let request_for_cb = request.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _code, _state| match key {
            gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                let mut request = request_for_cb.clone();
                request.output_dir = std::path::PathBuf::from(target_entry_for_cb.text().as_str());
                request.overwrite = match overwrite_for_cb.selected() {
                    0 => OverwriteMode::Overwrite,
                    1 => OverwriteMode::Skip,
                    2 => OverwriteMode::AutoRenameExtracting,
                    _ => OverwriteMode::AutoRenameExisting,
                };
                request.restore_paths = restore_for_cb.is_active();
                request.password = password_for_cb.text().to_string();
                sender_for_cb.input(Msg::ExtractChosen(Box::new(ExtractChoice { request })));
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            gtk4::gdk::Key::Escape => {
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            _ => gtk4::glib::Propagation::Proceed,
        });
        dialog.add_controller(keys);
    }

    dialog.present();
}
