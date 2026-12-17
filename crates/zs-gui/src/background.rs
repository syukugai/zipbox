//! Runs work on a thread and hands the result back to the main loop.
//!
//! GTK may only be touched from the main thread, so the widgets never
//! travel to the worker; the result does.

use std::sync::mpsc::{self, TryRecvError};

/// Runs `work` on a thread and `done` on the main loop with its result.
pub fn run<T, Work, Done>(work: Work, done: Done)
where
    T: Send + 'static,
    Work: FnOnce() -> T + Send + 'static,
    Done: FnOnce(T) + 'static,
{
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    // The receiver polls until the answer arrives; `done` runs once.
    let mut done = Some(done);
    let _ =
        gtk4::glib::timeout_add_local(
            std::time::Duration::from_millis(100),
            move || match receiver.try_recv() {
                Ok(value) => {
                    if let Some(done) = done.take() {
                        done(value);
                    }
                    gtk4::glib::ControlFlow::Break
                }
                Err(TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => gtk4::glib::ControlFlow::Break,
            },
        );
}
