//! The Compress dialog, opened by F7.
//!
//! Mirrors 7-Zip's own Compress dialog: the archive name and format,
//! the compression level, the solid mode, an optional password and an
//! optional volume size.  Enter accepts, Escape cancels.

use gtk4::prelude::*;

use zs_engine::CompressRequest;

use crate::i18n::t;

/// What the Compress dialog returns.
#[derive(Debug, Clone)]
pub struct CompressChoice {
    pub request: CompressRequest,
}

/// Opens the Compress dialog.  `request` carries the archive name and
/// the items already chosen; the dialog lets the user set the rest.
/// What the user confirms goes to `on_ok` - the window of the program
/// turns it into a job, the command line of a file manager menu runs it
/// itself.  The dialog is returned so a caller without a window of its
/// own can watch it close.
pub fn show_compress_dialog(
    parent: Option<&gtk4::Window>,
    request: CompressRequest,
    on_ok: std::rc::Rc<dyn Fn(CompressRequest)>,
) -> gtk4::Window {
    let dialog = gtk4::Window::builder()
        .title(t("Compress"))
        .default_width(480)
        .build();
    if let Some(parent) = parent {
        dialog.set_transient_for(Some(parent));
        dialog.set_modal(true);
    }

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
    const FORMATS: [&str; 7] = ["7z", "zip", "tar", "wim", "gzip", "bzip2", "xz"];
    let format = gtk4::DropDown::from_strings(&FORMATS);
    format.set_hexpand(true);
    format.set_selected(
        FORMATS
            .iter()
            .position(|name| *name == request.format)
            .unwrap_or(0) as u32,
    );
    format_row.append(&format_label);
    format_row.append(&format);
    outer.append(&format_row);

    // ---- method -------------------------------------------------------
    let method_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let method_label = gtk4::Label::new(Some(&t("Compression method:")));
    method_label.set_xalign(0.0);
    method_label.set_width_chars(12);
    let method = gtk4::DropDown::from_strings(&["-"]);
    method.set_hexpand(true);
    method_row.append(&method_label);
    method_row.append(&method);
    outer.append(&method_row);

    let methods_for = |format: &str| -> Vec<&'static str> {
        match format {
            "zip" => vec!["Deflate", "Deflate64", "BZip2", "LZMA", "PPMd", "Copy"],
            "tar" => vec!["Copy"],
            "gzip" => vec!["Deflate"],
            "bzip2" => vec!["BZip2"],
            "xz" => vec!["LZMA2"],
            "wim" => vec!["LZMS", "Copy"],
            _ => vec![
                "LZMA2",
                "LZMA",
                "PPMd",
                "BZip2",
                "Deflate",
                "Deflate64",
                "Copy",
            ],
        }
    };
    {
        // The methods follow the format, the way the Windows dialog
        // redraws its combos when the format changes.
        let method = method.clone();
        let fill = move |format: &str| {
            let names = methods_for(format);
            method.set_model(Some(&gtk4::StringList::new(&names)));
            method.set_selected(0);
        };
        fill(&request.format);
        let fill = fill.clone();
        format.connect_selected_notify(move |drop| {
            fill(FORMATS[drop.selected() as usize]);
        });
    }

    // ---- dictionary / word size ---------------------------------------
    let dict_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let dict_label = gtk4::Label::new(Some(&t("Dictionary size:")));
    dict_label.set_xalign(0.0);
    dict_label.set_width_chars(12);
    let dictionary = gtk4::Entry::new();
    dictionary.set_hexpand(true);
    dictionary.set_placeholder_text(Some("e.g. 64m"));
    dictionary.set_text(&request.dictionary);
    dict_row.append(&dict_label);
    dict_row.append(&dictionary);
    outer.append(&dict_row);

    let word_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let word_label = gtk4::Label::new(Some(&t("Word size:")));
    word_label.set_xalign(0.0);
    word_label.set_width_chars(12);
    let word_size = gtk4::Entry::new();
    word_size.set_hexpand(true);
    word_size.set_text(&request.word_size);
    word_row.append(&word_label);
    word_row.append(&word_size);
    outer.append(&word_row);

    // ---- threads ------------------------------------------------------
    let threads_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let threads_label = gtk4::Label::new(Some(&t("Number of CPU threads:")));
    threads_label.set_xalign(0.0);
    threads_label.set_width_chars(12);
    let threads = gtk4::SpinButton::with_range(0.0, 256.0, 1.0);
    threads.set_value(request.threads as f64);
    threads.set_tooltip_text(Some(&t("0 lets the engine decide")));
    threads_row.append(&threads_label);
    threads_row.append(&threads);
    outer.append(&threads_row);

    // ---- update mode --------------------------------------------------
    let update_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let update_label = gtk4::Label::new(Some(&t("Update mode:")));
    update_label.set_xalign(0.0);
    update_label.set_width_chars(12);
    let update_mode = gtk4::DropDown::from_strings(&[
        &t("Add and replace files"),
        &t("Update and add files"),
        &t("Freshen existing files"),
        &t("Synchronize files"),
    ]);
    update_mode.set_hexpand(true);
    update_mode.set_selected(match request.update_mode {
        zs_engine::UpdateMode::Add => 0,
        zs_engine::UpdateMode::Update => 1,
        zs_engine::UpdateMode::Freshen => 2,
        zs_engine::UpdateMode::Synchronize => 3,
    });
    update_row.append(&update_label);
    update_row.append(&update_mode);
    outer.append(&update_row);

    // ---- path mode ----------------------------------------------------
    let path_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let path_label = gtk4::Label::new(Some(&t("Path mode:")));
    path_label.set_xalign(0.0);
    path_label.set_width_chars(12);
    let path_mode = gtk4::DropDown::from_strings(&[
        &t("Full pathnames"),
        &t("Relative pathnames"),
        &t("No pathnames"),
        &t("Absolute pathnames"),
    ]);
    path_mode.set_hexpand(true);
    path_mode.set_selected(match request.path_mode {
        zs_engine::PathMode::Full => 0,
        zs_engine::PathMode::Relative => 1,
        zs_engine::PathMode::NoPaths => 2,
        zs_engine::PathMode::Absolute => 3,
    });
    path_row.append(&path_label);
    path_row.append(&path_mode);
    outer.append(&path_row);

    // ---- options of the update ----------------------------------------
    let flags_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let delete_after = gtk4::CheckButton::with_label(&t("Delete files after compression"));
    delete_after.set_active(request.delete_after);
    let encrypt_names = gtk4::CheckButton::with_label(&t("Encrypt file names"));
    encrypt_names.set_active(request.encrypt_names);
    flags_row.append(&delete_after);
    flags_row.append(&encrypt_names);
    outer.append(&flags_row);

    // ---- parameters ---------------------------------------------------
    let extra_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let extra_label = gtk4::Label::new(Some(&t("Parameters:")));
    extra_label.set_xalign(0.0);
    extra_label.set_width_chars(12);
    let extra = gtk4::Entry::new();
    extra.set_hexpand(true);
    extra.set_text(&request.extra.join(" "));
    extra_row.append(&extra_label);
    extra_row.append(&extra);
    outer.append(&extra_row);

    // ---- Compress Options sub-dialog ----------------------------------
    // The switches the NTFS and Time groups of the Windows dialog carry;
    // only the ones that mean something on Linux are offered.
    let time_options: std::rc::Rc<std::cell::RefCell<Vec<String>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    {
        let dialog = dialog.clone();
        let options_button = gtk4::Button::with_label(&t("Options..."));
        let time_options = time_options.clone();
        options_button.connect_clicked(move |_| {
            show_compress_options(&dialog, &time_options);
        });
        outer.append(&options_button);
    }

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

    // A password set means "this archive asks for it before it shows
    // anything": the names go under the password too, the way the check
    // box follows what is typed in the Windows dialog - until the user
    // moves the box by hand.
    let names_touched = std::rc::Rc::new(std::cell::Cell::new(false));
    let applying = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let names_touched = names_touched.clone();
        let applying = applying.clone();
        encrypt_names.connect_toggled(move |_| {
            if !applying.get() {
                names_touched.set(true);
            }
        });
    }
    encrypt_names.set_sensitive(format.selected() == 0);
    {
        let encrypt_names = encrypt_names.clone();
        let names_touched = names_touched.clone();
        let applying = applying.clone();
        let format = format.clone();
        password.connect_changed(move |entry| {
            if names_touched.get() || format.selected() != 0 {
                return;
            }
            applying.set(true);
            encrypt_names.set_active(!entry.text().is_empty());
            applying.set(false);
        });
    }
    {
        // Only the 7z format can hide its names.
        let encrypt_names = encrypt_names.clone();
        let names_touched = names_touched.clone();
        let applying = applying.clone();
        let password = password.clone();
        format.connect_selected_notify(move |drop| {
            let is_seven_zip = drop.selected() == 0;
            encrypt_names.set_sensitive(is_seven_zip);
            if is_seven_zip && !names_touched.get() && !password.text().is_empty() {
                applying.set(true);
                encrypt_names.set_active(true);
                applying.set(false);
            }
        });
    }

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
        let method = method.clone();
        let dictionary = dictionary.clone();
        let word_size = word_size.clone();
        let threads = threads.clone();
        let level = level.clone();
        let solid = solid.clone();
        let password = password.clone();
        let volume_entry = volume_entry.clone();
        let update_mode = update_mode.clone();
        let path_mode = path_mode.clone();
        let delete_after = delete_after.clone();
        let encrypt_names = encrypt_names.clone();
        let extra = extra.clone();
        let time_options = time_options.clone();
        let base = request.clone();
        move || {
            let mut request = base.clone();
            request.archive = std::path::PathBuf::from(name_entry.text().as_str());
            request.format = FORMATS[format.selected() as usize].to_string();
            request.method = method
                .selected_item()
                .and_downcast::<gtk4::StringObject>()
                .map(|item| item.string().to_string())
                .unwrap_or_default();
            request.dictionary = dictionary.text().to_string();
            request.word_size = word_size.text().to_string();
            request.threads = threads.value() as u32;
            request.level = level.value() as u8;
            request.solid = solid.is_active();
            request.password = password.text().to_string();
            request.volume_size = volume_entry.text().to_string();
            request.update_mode = match update_mode.selected() {
                1 => zs_engine::UpdateMode::Update,
                2 => zs_engine::UpdateMode::Freshen,
                3 => zs_engine::UpdateMode::Synchronize,
                _ => zs_engine::UpdateMode::Add,
            };
            request.path_mode = match path_mode.selected() {
                1 => zs_engine::PathMode::Relative,
                2 => zs_engine::PathMode::NoPaths,
                3 => zs_engine::PathMode::Absolute,
                _ => zs_engine::PathMode::Full,
            };
            request.delete_after = delete_after.is_active();
            request.encrypt_names = encrypt_names.is_active();
            request.extra = extra
                .text()
                .split_whitespace()
                .map(|word| word.to_string())
                .collect();
            request.extra.extend(time_options.borrow().iter().cloned());
            request
        }
    };

    {
        let dialog_for_cb = dialog.clone();
        let on_ok = on_ok.clone();
        let collect = collect.clone();
        ok.connect_clicked(move |_| {
            let request = collect();
            on_ok(request);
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
        let collect = collect.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _code, _state| match key {
            gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                let request = collect();
                on_ok(request);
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
    dialog
}

/// The Compress Options sub-dialog: the Time and NTFS groups that make
/// sense on Linux, as 7-Zip switches kept for the update.
fn show_compress_options(
    parent: &gtk4::Window,
    switches: &std::rc::Rc<std::cell::RefCell<Vec<String>>>,
) {
    let dialog = gtk4::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Compress options"))
        .default_width(420)
        .build();

    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    // (label, switch) - the switch is added when the box is checked.
    let labels = [
        t("Store creation time"),
        t("Store access time"),
        t("Do not store modification time"),
        t("Set archive time to the latest file time"),
        t("Store symbolic links"),
    ];
    let switches_for = ["-mtc=on", "-mta=on", "-mtm=off", "-stl", "-snl"];
    let mut checks = Vec::new();
    for (label, switch) in labels.iter().zip(switches_for) {
        let check = gtk4::CheckButton::with_label(label);
        let active = switches.borrow().iter().any(|item| item == switch);
        check.set_active(active);
        outer.append(&check);
        checks.push((check, switch));
    }

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label(&t("Cancel"));
    let ok = gtk4::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    {
        let dialog = dialog.clone();
        let switches = switches.clone();
        ok.connect_clicked(move |_| {
            let mut collected = Vec::new();
            for (check, switch) in &checks {
                if check.is_active() {
                    collected.push((*switch).to_string());
                }
            }
            *switches.borrow_mut() = collected;
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }

    dialog.present();
}
