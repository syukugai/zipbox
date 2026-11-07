//! What a drag of archive entries offers to the program it lands on.
//!
//! The entries of an open archive have no files of their own: the drop
//! target - a file manager - wants `text/uri-list` of real copies.  The
//! copies are unpacked into a temporary folder while the drag travels,
//! and this provider hands the list out when the drop asks for it,
//! waiting for the unpacking to finish first.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use gtk4::gdk;
use gtk4::gdk::subclass::prelude::*;
use gtk4::glib;
use gtk4::prelude::*;

/// The copies of the dragged entries.  `None` while the unpacking runs;
/// the paths that exist afterwards, an empty list when it failed.
#[derive(Default)]
pub struct Staging {
    ready: Mutex<Option<Vec<PathBuf>>>,
}

impl Staging {
    /// Notes the copies once the unpacking has ended.
    pub fn finish(&self, paths: Vec<PathBuf>) {
        *self.ready.lock().unwrap() = Some(paths);
    }

    fn ready(&self) -> Option<Vec<PathBuf>> {
        self.ready.lock().unwrap().clone()
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct UriProvider {
        /// The unpacking of the dragged entries.
        pub staging: std::cell::RefCell<Option<Arc<Staging>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for UriProvider {
        const NAME: &'static str = "ZsDragUriProvider";
        type Type = super::UriProvider;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for UriProvider {}

    impl ContentProviderImpl for UriProvider {
        fn formats(&self) -> gdk::ContentFormats {
            gdk::ContentFormatsBuilder::new()
                .add_mime_type("text/uri-list")
                .build()
        }

        // The copies are not the drag of a file the user could paste
        // elsewhere later.
        fn storable_formats(&self) -> gdk::ContentFormats {
            gdk::ContentFormatsBuilder::new().build()
        }

        fn write_mime_type_future(
            &self,
            mime_type: &str,
            stream: &gtk4::gio::OutputStream,
            _io_priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let staging = self.staging.borrow().clone();
            let mime = mime_type.to_string();
            let stream = stream.clone();
            Box::pin(async move {
                if mime != "text/uri-list" {
                    return Err(glib::Error::new(
                        gtk4::gio::IOErrorEnum::NotSupported,
                        "unsupported drag format",
                    ));
                }
                let Some(staging) = staging else {
                    return Err(glib::Error::new(
                        gtk4::gio::IOErrorEnum::NotFound,
                        "no files behind this drag",
                    ));
                };
                // The unpacking runs while the drag travels and is
                // usually over by the time the drop asks.
                let paths = loop {
                    if let Some(paths) = staging.ready() {
                        break paths;
                    }
                    glib::timeout_future(std::time::Duration::from_millis(40)).await;
                };
                if paths.is_empty() {
                    return Err(glib::Error::new(
                        gtk4::gio::IOErrorEnum::Failed,
                        "could not unpack the dragged entries",
                    ));
                }
                let mut text: Vec<u8> = Vec::new();
                for path in paths {
                    text.extend_from_slice(gtk4::gio::File::for_path(path).uri().as_bytes());
                    text.extend_from_slice(b"\r\n");
                }
                stream.write_all(&text, None::<&gtk4::gio::Cancellable>)?;
                Ok(())
            })
        }
    }
}

glib::wrapper! {
    /// `text/uri-list` of the copies of dragged archive entries.
    pub struct UriProvider(ObjectSubclass<imp::UriProvider>)
        @extends gdk::ContentProvider;
}

impl UriProvider {
    pub fn new(staging: Arc<Staging>) -> Self {
        let provider: UriProvider = glib::Object::new();
        provider.imp().staging.replace(Some(staging));
        provider
    }
}
