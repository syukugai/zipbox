//! The Compress dialog, opened by F7.
//!
//! Mirrors 7-Zip's own Compress dialog: the archive name and format,
//! the compression level, the solid mode, an optional password and an
//! optional volume size.  Enter accepts, Escape cancels.

use gtk4::prelude::*;
use relm4::ComponentSender;

use zs_engine::CompressRequest;

use crate::app::Msg;
use crate::i18n::t;

/// What the Compress dialog returns.
#[derive(Debug, Clone)]
pub struct CompressChoice {
    pub request: CompressRequest,
}

/// Opens the Compress dialog.  `request` carries the archive name and
/// the items already chosen; the dialog lets the user set the rest.
pub fn show_compress_dialog(
    parent: &gtk4::ApplicationWindow,
    request: CompressRequest,
    sender: ComponentSender<crate::app::AppModel>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Compress"))
        .default_width(480)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    // ---- archive name -------------------------------------------------
    let name_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let name_label = gtk4::Label::new(Some(&t("Archive name:")));
    name_label.set_xalign(0.0);
    name_label.set_width_chars(12);
    let name_entry = gtk4::Entry::new();
    name_entry.set_hexpand(true);
    name_entry.set_text(&request.archive.to_string_lossy());
    name_row.append(&name_label);
    name_row.append(&name_entry);
    outer.append(&name_row);

    // ---- format -------------------------------------------------------
    let format_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let format_label = gtk4::Label::new(Some(&t("Format:")));
    format_label.set_xalign(0.0);
    format_label.set_width_chars(12);
    let format = gtk4::DropDown::from_strings(&["7z", "zip", "tar"]);
    format.set_hexpand(true);
    format.set_selected(match request.format.as_str() {
        "zip" => 1,
        "tar" => 2,
        _ => 0,
    });
    format_row.append(&format_label);
    format_row.append(&format);
    outer.append(&format_row);

    // ---- level --------------------------------------------------------
    let level_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let level_label = gtk4::Label::new(Some(&t("Level:")));
    level_label.set_xalign(0.0);
    level_label.set_width_chars(12);
    let level = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, 0.0, 9.0, 1.0);
    level.set_hexpand(true);
    level.set_value(request.level as f64);
    level.set_draw_value(true);
    level_row.append(&level_label);
    level_row.append(&level);
    outer.append(&level_row);

    // ---- solid --------------------------------------------------------
    let solid_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let solid_label = gtk4::Label::new(Some(""));
    solid_label.set_width_chars(12);
    let solid = gtk4::CheckButton::with_label(&t("Solid archive"));
    solid.set_active(request.solid);
    solid_row.append(&solid_label);
    solid_row.append(&solid);
    outer.append(&solid_row);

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

    // ---- volumes ------------------------------------------------------
    let volume_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let volume_label = gtk4::Label::new(Some(&t("Split to volumes:")));
    volume_label.set_xalign(0.0);
    volume_label.set_width_chars(12);
    let volume_entry = gtk4::Entry::new();
    volume_entry.set_hexpand(true);
    volume_entry.set_placeholder_text(Some("e.g. 100m"));
    volume_entry.set_text(&request.volume_size);
    volume_row.append(&volume_label);
    volume_row.append(&volume_entry);
    outer.append(&volume_row);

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

    // ---- collect the values -------------------------------------------
    let collect = {
        let name_entry = name_entry.clone();
        let format = format.clone();
        let level = level.clone();
        let solid = solid.clone();
        let password = password.clone();
        let volume_entry = volume_entry.clone();
        let base = request.clone();
        move || {
            let mut request = base.clone();
            request.archive = std::path::PathBuf::from(name_entry.text().as_str());
            request.format = match format.selected() {
                1 => "zip".to_string(),
                2 => "tar".to_string(),
                _ => "7z".to_string(),
            };
            request.level = level.value() as u8;
            request.solid = solid.is_active();
            request.password = password.text().to_string();
            request.volume_size = volume_entry.text().to_string();
            request
        }
    };

    {
        let dialog_for_cb = dialog.clone();
        let sender_for_cb = sender.clone();
        let collect = collect.clone();
        ok.connect_clicked(move |_| {
            let request = collect();
            sender_for_cb.input(Msg::CompressChosen(Box::new(CompressChoice { request })));
            dialog_for_cb.close();
        });
    }

    {
        let dialog_for_cb = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog_for_cb.close();
        });
    }

    // Enter accepts, Escape cancels - on the window, so it works
    // wherever the focus is.
    {
        let dialog_for_cb = dialog.clone();
        let sender_for_cb = sender.clone();
        let collect = collect.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _code, _state| match key {
            gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                let request = collect();
                sender_for_cb.input(Msg::CompressChosen(Box::new(CompressChoice { request })));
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
