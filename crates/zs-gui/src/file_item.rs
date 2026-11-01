//! The row shown in a file list.
//!
//! A GTK list store holds GObjects, so the plain data of a listing is
//! wrapped in one.  The fields are plain cells with accessor methods:
//! the list view only needs to read them while filling its labels.

use std::cell::RefCell;

use gtk4::glib;
use gtk4::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FileItem {
        pub name: RefCell<String>,
        pub full_path: RefCell<String>,
        pub size: RefCell<u64>,
        pub kind: RefCell<String>,
        pub modified: RefCell<String>,
        pub is_dir: RefCell<bool>,
        pub is_parent: RefCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FileItem {
        const NAME: &'static str = "ZsFileItem";
        type Type = super::FileItem;
    }

    impl ObjectImpl for FileItem {}
}

glib::wrapper! {
    /// One row of a file list.
    pub struct FileItem(ObjectSubclass<imp::FileItem>);
}

impl FileItem {
    pub fn new(
        name: &str,
        full_path: &str,
        size: u64,
        kind: &str,
        modified: &str,
        is_dir: bool,
        is_parent: bool,
    ) -> Self {
        let item: FileItem = glib::Object::new();
        {
            let imp = item.imp();
            imp.name.replace(name.to_string());
            imp.full_path.replace(full_path.to_string());
            imp.size.replace(size);
            imp.kind.replace(kind.to_string());
            imp.modified.replace(modified.to_string());
            imp.is_dir.replace(is_dir);
            imp.is_parent.replace(is_parent);
        }
        item
    }

    /// The ".." row that leaves the current folder.
    pub fn parent_row() -> Self {
        FileItem::new("..", "", 0, &crate::i18n::t("Folder"), "", true, true)
    }

    pub fn name(&self) -> String {
        self.imp().name.borrow().clone()
    }

    pub fn full_path(&self) -> String {
        self.imp().full_path.borrow().clone()
    }

    pub fn size(&self) -> u64 {
        *self.imp().size.borrow()
    }

    pub fn kind(&self) -> String {
        self.imp().kind.borrow().clone()
    }

    pub fn modified(&self) -> String {
        self.imp().modified.borrow().clone()
    }

    pub fn is_dir(&self) -> bool {
        *self.imp().is_dir.borrow()
    }

    pub fn is_parent(&self) -> bool {
        *self.imp().is_parent.borrow()
    }
}

/// Formats a size the way 7-Zip does ("1.50 MB", "123 bytes").
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} {}", UNITS[0]);
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
}
