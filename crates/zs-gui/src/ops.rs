//! Local file system operations.
//!
//! Everything here blocks, so the component runs it on a worker thread
//! through [`crate::jobs::local`] or [`crate::jobs::local_with_progress`].
//! The archive side of the same commands goes to the 7-Zip engine instead
//! (`rn`, `d`, `x`); this module is only for plain files and folders,
//! which is also why the errors are plain strings wrapped in
//! [`EngineError::Other`].

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gtk4::gio;
use gtk4::gio::prelude::*;
use zs_engine::job::CancelToken;
use zs_engine::EngineError;

use crate::jobs::ConflictAction;

type OpResult = Result<String, EngineError>;

/// A progress report from a local file operation.
#[derive(Debug, Clone)]
pub enum OpUpdate {
    /// Total bytes the operation will process, sent once before the
    /// percentage reports so the window can show a speed.
    Total(u64),
    /// Percentage (0..100) and the item being worked on.
    Progress { percent: i32, file: String },
}

fn other(error: impl std::fmt::Display) -> EngineError {
    EngineError::Other(error.to_string())
}

/// Stops a local operation when Cancel was pressed, and waits while the
/// progress window is paused.
fn checkpoint(cancel: &CancelToken) -> Result<(), EngineError> {
    loop {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if !cancel.is_paused() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Turns processed bytes into throttled progress updates.
struct Monitor<'a> {
    emit: &'a mut dyn FnMut(OpUpdate),
    total: u64,
    done: u64,
    last_percent: i32,
    last_file: String,
    last_emit: Option<Instant>,
}

impl<'a> Monitor<'a> {
    fn new(emit: &'a mut dyn FnMut(OpUpdate)) -> Self {
        Self {
            emit,
            total: 0,
            done: 0,
            last_percent: -1,
            last_file: String::new(),
            last_emit: None,
        }
    }

    /// Shows the window while a large tree is still being measured.
    fn start(&mut self, file: &str) {
        self.last_percent = 0;
        self.last_file = file.to_string();
        self.last_emit = Some(Instant::now());
        (self.emit)(OpUpdate::Progress {
            percent: 0,
            file: self.last_file.clone(),
        });
    }

    fn set_total(&mut self, bytes: u64) {
        self.total = bytes;
        (self.emit)(OpUpdate::Total(bytes));
    }

    fn report(&mut self, file: &str, force: bool) {
        let percent = self
            .done
            .min(self.total)
            .saturating_mul(100)
            .checked_div(self.total)
            .map(|value| value as i32)
            .unwrap_or(100);
        let now = Instant::now();
        if !force {
            if let Some(last) = self.last_emit {
                if now.duration_since(last) < Duration::from_millis(50) {
                    return;
                }
            }
        }
        if !force
            && percent == self.last_percent
            && file == self.last_file
            && self.last_emit.is_some()
        {
            return;
        }
        self.last_percent = percent;
        self.last_file = file.to_string();
        self.last_emit = Some(now);
        (self.emit)(OpUpdate::Progress {
            percent,
            file: self.last_file.clone(),
        });
    }

    fn advance(&mut self, bytes: u64, file: &str, force: bool) {
        self.done = self.done.saturating_add(bytes);
        self.report(file, force);
    }

    fn finish(&mut self, file: &str) {
        if self.total > 0 {
            self.done = self.done.max(self.total);
        }
        self.report(file, true);
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Bytes a copy or a cross-volume move will read.  Follows symlinks the
/// same way the copy does.
fn measure_copy(path: &Path, cancel: &CancelToken) -> Result<u64, EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::metadata(path).map_err(other)?;
    if meta.is_dir() {
        let mut total = 0u64;
        for entry in std::fs::read_dir(path).map_err(other)? {
            checkpoint(cancel)?;
            let entry = entry.map_err(other)?;
            total = total.saturating_add(measure_copy(&entry.path(), cancel)?);
        }
        Ok(total)
    } else {
        Ok(meta.len())
    }
}

/// Bytes a deletion will remove.  Does not follow symlinks, matching
/// what `remove_one` deletes.
fn measure_remove(path: &Path, cancel: &CancelToken) -> Result<u64, EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::symlink_metadata(path).map_err(other)?;
    if meta.is_dir() {
        let mut total = 0u64;
        for entry in std::fs::read_dir(path).map_err(other)? {
            checkpoint(cancel)?;
            let entry = entry.map_err(other)?;
            total = total.saturating_add(measure_remove(&entry.path(), cancel)?);
        }
        Ok(total)
    } else {
        Ok(meta.len())
    }
}

/// Renames one entry of a folder.
pub fn rename(folder: &Path, old: &str, new: &str) -> OpResult {
    let new = new.trim();
    if new.is_empty() {
        return Err(other("the name is empty"));
    }
    if new.contains('/') {
        return Err(other("the name must not contain '/'"));
    }
    let from = folder.join(old);
    let to = folder.join(new);
    if to.exists() {
        return Err(other(format!("{new} already exists")));
    }
    std::fs::rename(&from, &to).map_err(other)?;
    Ok(crate::i18n::format("Renamed %1 to %2", &[old, new]))
}

/// What the conflict dialog answered for each local item that would
/// replace one already in the target folder.
#[derive(Debug, Clone, Default)]
pub struct ConflictPlan {
    actions: HashMap<String, ConflictAction>,
}

impl ConflictPlan {
    /// Builds a plan from the answers of the conflict dialog.  A path
    /// with no answer keeps the old overwrite behaviour.
    pub fn from_answers(actions: &[(String, ConflictAction)]) -> Self {
        Self {
            actions: actions.iter().cloned().collect(),
        }
    }

    fn action(&self, relative: &str) -> ConflictAction {
        self.actions
            .get(relative)
            .copied()
            .unwrap_or(ConflictAction::Overwrite)
    }
}

/// A normalized path for comparisons: resolves symlinks and relative
/// parts when the path exists, and otherwise resolves its parent.
fn normalized(path: &Path) -> PathBuf {
    if let Ok(path) = std::fs::canonicalize(path) {
        return path;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(parent) = std::fs::canonicalize(parent) {
            return parent.join(name);
        }
    }
    path.to_path_buf()
}

fn same_path(first: &Path, second: &Path) -> bool {
    first == second || normalized(first) == normalized(second)
}

fn reject_inside(paths: &[PathBuf], target: &Path) -> Result<(), EngineError> {
    let target_path = normalized(target);
    for path in paths {
        let is_dir = std::fs::metadata(path)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        if is_dir && target_path.starts_with(normalized(path)) {
            return Err(other(crate::i18n::format(
                "Cannot move %1 into itself.",
                &[&path.display().to_string()],
            )));
        }
    }
    Ok(())
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Drops the paths that already sit in `target` or are `target` itself
/// before a move starts: moving them would only collide with themselves.
pub fn move_sources(paths: Vec<PathBuf>, target: &Path) -> Vec<PathBuf> {
    let target_path = normalized(target);
    paths
        .into_iter()
        .filter(|path| {
            let path_in_target =
                path.parent().map(normalized).as_deref() == Some(target_path.as_path());
            !path_in_target && normalized(path) != target_path
        })
        .collect()
}

/// Lists the items that already exist in `target`, named relative to
/// it.  Folders that only merge into existing folders are not conflicts
/// themselves; the files that collide inside them are.
pub fn conflicts(
    paths: &[PathBuf],
    target: &Path,
    cancel: &CancelToken,
) -> Result<Vec<String>, EngineError> {
    reject_inside(paths, target)?;
    let mut found = Vec::new();
    for path in paths {
        checkpoint(cancel)?;
        let Some(name) = path.file_name() else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        let dest = target.join(name.as_str());
        collect_conflicts(path, &dest, &name, cancel, &mut found)?;
    }
    Ok(found)
}

fn collect_conflicts(
    from: &Path,
    to: &Path,
    relative: &str,
    cancel: &CancelToken,
    found: &mut Vec<String>,
) -> Result<(), EngineError> {
    checkpoint(cancel)?;
    let Ok(dest_meta) = std::fs::symlink_metadata(to) else {
        return Ok(());
    };
    if same_path(from, to) {
        found.push(relative.to_string());
        return Ok(());
    }
    let from_meta = std::fs::metadata(from).map_err(other)?;
    if from_meta.is_dir() && dest_meta.file_type().is_dir() {
        for entry in std::fs::read_dir(from).map_err(other)? {
            checkpoint(cancel)?;
            let entry = entry.map_err(other)?;
            let child = entry.file_name().to_string_lossy().into_owned();
            let child_relative = format!("{relative}/{child}");
            collect_conflicts(
                &entry.path(),
                &to.join(entry.file_name()),
                &child_relative,
                cancel,
                found,
            )?;
        }
    } else {
        found.push(relative.to_string());
    }
    Ok(())
}

/// A free name in `parent` for a conflicting item: `name (1).ext`,
/// `name (2).ext`, ...  `reserved` keeps two renamed items apart even
/// before either file exists on disk.
fn unique_dest_path(parent: &Path, name: &str, reserved: &mut HashSet<PathBuf>) -> PathBuf {
    let candidate = parent.join(name);
    if !exists(&candidate) && !reserved.contains(&candidate) {
        reserved.insert(candidate.clone());
        return candidate;
    }
    let path = Path::new(name);
    let (stem, extension) = match path.extension() {
        Some(extension) => (
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.to_string()),
            format!(".{}", extension.to_string_lossy()),
        ),
        None => (name.to_string(), String::new()),
    };
    for index in 1u64.. {
        let candidate = parent.join(format!("{stem} ({index}){extension}"));
        if !exists(&candidate) && !reserved.contains(&candidate) {
            reserved.insert(candidate.clone());
            return candidate;
        }
    }
    unreachable!()
}

fn remove_existing(path: &Path) -> Result<(), EngineError> {
    let meta = std::fs::symlink_metadata(path).map_err(other)?;
    if meta.file_type().is_dir() {
        std::fs::remove_dir_all(path).map_err(other)
    } else {
        std::fs::remove_file(path).map_err(other)
    }
}

/// Copies files and folders into `target`, one level of naming per item.
pub fn copy_items(paths: &[PathBuf], target: &Path) -> OpResult {
    let cancel = CancelToken::new();
    copy_items_with_progress(paths, target, &cancel, &mut |_| {})
}

/// Copies files and folders with progress and cancellation.
pub fn copy_items_with_progress(
    paths: &[PathBuf],
    target: &Path,
    cancel: &CancelToken,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    let plan = ConflictPlan::default();
    copy_items_with_plan(paths, target, cancel, &plan, emit)
}

/// Copies files and folders with progress, cancellation and the
/// overwrite / rename answers of the conflict dialog.
pub fn copy_items_with_plan(
    paths: &[PathBuf],
    target: &Path,
    cancel: &CancelToken,
    plan: &ConflictPlan,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    reject_inside(paths, target)?;
    let mut monitor = Monitor::new(emit);
    let first = paths
        .first()
        .map(|path| display_name(path))
        .unwrap_or_default();
    monitor.start(&first);
    let mut total = 0u64;
    for path in paths {
        total = total.saturating_add(measure_copy(path, cancel)?);
    }
    monitor.set_total(total);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut reserved = HashSet::new();
    let mut count = 0usize;
    let mut last = first;
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| other(format!("no name: {}", path.display())))?;
        let label = name.to_string_lossy().into_owned();
        let to = target.join(name);
        checkpoint(cancel)?;
        if copy_entry_plan(
            path,
            &to,
            &label,
            cancel,
            plan,
            &mut reserved,
            &mut monitor,
            &mut buffer,
        )? {
            count += 1;
        }
        last = label;
    }
    monitor.finish(&last);
    Ok(crate::i18n::format(
        "Copied %1 item(s) to %2",
        &[&count.to_string(), &target.display().to_string()],
    ))
}

#[allow(clippy::too_many_arguments)]
fn copy_entry_plan(
    from: &Path,
    to: &Path,
    relative: &str,
    cancel: &CancelToken,
    plan: &ConflictPlan,
    reserved: &mut HashSet<PathBuf>,
    monitor: &mut Monitor<'_>,
    buffer: &mut [u8],
) -> Result<bool, EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::metadata(from).map_err(other)?;
    let from_is_dir = meta.is_dir();
    let Ok(dest_meta) = std::fs::symlink_metadata(to) else {
        copy_one(from, to, relative, cancel, monitor, buffer)?;
        return Ok(true);
    };
    if same_path(from, to) {
        return match plan.action(relative) {
            ConflictAction::Overwrite => {
                monitor.report(relative, false);
                Ok(true)
            }
            ConflictAction::Rename => {
                let parent = to.parent().unwrap_or_else(|| Path::new("."));
                let name = display_name(to);
                let renamed = unique_dest_path(parent, &name, reserved);
                copy_one(from, &renamed, relative, cancel, monitor, buffer)?;
                Ok(true)
            }
            ConflictAction::Skip => {
                monitor.report(relative, false);
                Ok(false)
            }
        };
    }
    if from_is_dir && dest_meta.file_type().is_dir() {
        monitor.report(relative, false);
        for entry in std::fs::read_dir(from).map_err(other)? {
            checkpoint(cancel)?;
            let entry = entry.map_err(other)?;
            let child = entry.file_name().to_string_lossy().into_owned();
            let child_relative = format!("{relative}/{child}");
            copy_entry_plan(
                &entry.path(),
                &to.join(entry.file_name()),
                &child_relative,
                cancel,
                plan,
                reserved,
                monitor,
                buffer,
            )?;
        }
        return Ok(true);
    }
    match plan.action(relative) {
        ConflictAction::Skip => {
            monitor.report(relative, false);
            Ok(false)
        }
        ConflictAction::Rename => {
            let parent = to.parent().unwrap_or_else(|| Path::new("."));
            let name = display_name(to);
            let renamed = unique_dest_path(parent, &name, reserved);
            copy_one(from, &renamed, relative, cancel, monitor, buffer)?;
            Ok(true)
        }
        ConflictAction::Overwrite => {
            remove_existing(to)?;
            copy_one(from, to, relative, cancel, monitor, buffer)?;
            Ok(true)
        }
    }
}

fn copy_one(
    from: &Path,
    to: &Path,
    label: &str,
    cancel: &CancelToken,
    monitor: &mut Monitor<'_>,
    buffer: &mut [u8],
) -> Result<(), EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::metadata(from).map_err(other)?;
    if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(other)?;
        for entry in std::fs::read_dir(from).map_err(other)? {
            let entry = entry.map_err(other)?;
            let child = entry.file_name().to_string_lossy().into_owned();
            let child_label = format!("{label}/{child}");
            copy_one(
                &entry.path(),
                &to.join(entry.file_name()),
                &child_label,
                cancel,
                monitor,
                buffer,
            )?;
        }
    } else {
        monitor.report(label, false);
        let mut input = std::fs::File::open(from).map_err(other)?;
        let mut output = std::fs::File::create(to).map_err(other)?;
        loop {
            checkpoint(cancel)?;
            let read = input.read(buffer).map_err(other)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read]).map_err(other)?;
            monitor.advance(read as u64, label, false);
        }
        output.flush().map_err(other)?;
        let permissions = meta.permissions();
        std::fs::set_permissions(to, permissions).map_err(other)?;
    }
    Ok(())
}

#[allow(dead_code)]
/// Moves files and folders into `target`: a rename when the volumes
/// allow it, a copy and remove otherwise.
pub fn move_items(paths: &[PathBuf], target: &Path) -> OpResult {
    let cancel = CancelToken::new();
    move_items_with_progress(paths, target, &cancel, &mut |_| {})
}

/// Moves files and folders with progress and cancellation.  A same-volume
/// move is a rename and finishes at once; a move across volumes copies
/// with progress and then removes the source.
pub fn move_items_with_progress(
    paths: &[PathBuf],
    target: &Path,
    cancel: &CancelToken,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    let plan = ConflictPlan::default();
    move_items_with_plan(paths, target, cancel, &plan, emit)
}

/// Moves files and folders with progress, cancellation and the
/// overwrite / rename answers of the conflict dialog.
pub fn move_items_with_plan(
    paths: &[PathBuf],
    target: &Path,
    cancel: &CancelToken,
    plan: &ConflictPlan,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    reject_inside(paths, target)?;
    let mut monitor = Monitor::new(emit);
    let first = paths
        .first()
        .map(|path| display_name(path))
        .unwrap_or_default();
    monitor.start(&first);
    let mut sizes = Vec::with_capacity(paths.len());
    let mut total = 0u64;
    for path in paths {
        let bytes = measure_copy(path, cancel)?;
        sizes.push(bytes);
        total = total.saturating_add(bytes);
    }
    monitor.set_total(total);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut reserved = HashSet::new();
    let mut count = 0usize;
    let mut last = first;
    for (path, size) in paths.iter().zip(sizes) {
        let name = path
            .file_name()
            .ok_or_else(|| other(format!("no name: {}", path.display())))?;
        let label = name.to_string_lossy().into_owned();
        let to = target.join(name);
        checkpoint(cancel)?;
        if move_entry_plan(
            path,
            &to,
            &label,
            Some(size),
            cancel,
            plan,
            &mut reserved,
            &mut monitor,
            &mut buffer,
        )? {
            count += 1;
        }
        last = label;
    }
    monitor.finish(&last);
    Ok(crate::i18n::format(
        "Moved %1 item(s) to %2",
        &[&count.to_string(), &target.display().to_string()],
    ))
}

#[allow(clippy::too_many_arguments)]
fn move_entry_plan(
    from: &Path,
    to: &Path,
    relative: &str,
    size_hint: Option<u64>,
    cancel: &CancelToken,
    plan: &ConflictPlan,
    reserved: &mut HashSet<PathBuf>,
    monitor: &mut Monitor<'_>,
    buffer: &mut [u8],
) -> Result<bool, EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::metadata(from).map_err(other)?;
    let from_is_dir = meta.is_dir();
    let Ok(dest_meta) = std::fs::symlink_metadata(to) else {
        move_new(from, to, relative, size_hint, cancel, monitor, buffer)?;
        return Ok(true);
    };
    if same_path(from, to) {
        return match plan.action(relative) {
            ConflictAction::Overwrite => {
                monitor.report(relative, false);
                Ok(true)
            }
            ConflictAction::Rename => {
                let parent = to.parent().unwrap_or_else(|| Path::new("."));
                let name = display_name(to);
                let renamed = unique_dest_path(parent, &name, reserved);
                move_new(from, &renamed, relative, size_hint, cancel, monitor, buffer)?;
                Ok(true)
            }
            ConflictAction::Skip => {
                monitor.report(relative, false);
                Ok(false)
            }
        };
    }
    if from_is_dir && dest_meta.file_type().is_dir() {
        let mut left_any = false;
        for entry in std::fs::read_dir(from).map_err(other)? {
            checkpoint(cancel)?;
            let entry = entry.map_err(other)?;
            let child = entry.file_name().to_string_lossy().into_owned();
            let child_relative = format!("{relative}/{child}");
            if !move_entry_plan(
                &entry.path(),
                &to.join(entry.file_name()),
                &child_relative,
                None,
                cancel,
                plan,
                reserved,
                monitor,
                buffer,
            )? {
                left_any = true;
            }
        }
        if !left_any {
            checkpoint(cancel)?;
            std::fs::remove_dir(from).map_err(other)?;
        }
        monitor.report(relative, false);
        return Ok(true);
    }
    match plan.action(relative) {
        ConflictAction::Skip => {
            monitor.report(relative, false);
            Ok(false)
        }
        ConflictAction::Rename => {
            let parent = to.parent().unwrap_or_else(|| Path::new("."));
            let name = display_name(to);
            let renamed = unique_dest_path(parent, &name, reserved);
            move_new(from, &renamed, relative, size_hint, cancel, monitor, buffer)?;
            Ok(true)
        }
        ConflictAction::Overwrite => {
            remove_existing(to)?;
            move_new(from, to, relative, size_hint, cancel, monitor, buffer)?;
            Ok(true)
        }
    }
}

fn move_new(
    from: &Path,
    to: &Path,
    label: &str,
    size_hint: Option<u64>,
    cancel: &CancelToken,
    monitor: &mut Monitor<'_>,
    buffer: &mut [u8],
) -> Result<(), EngineError> {
    checkpoint(cancel)?;
    let size = match size_hint {
        Some(size) => size,
        None => measure_copy(from, cancel)?,
    };
    if std::fs::rename(from, to).is_ok() {
        monitor.advance(size, label, false);
    } else {
        copy_one(from, to, label, cancel, monitor, buffer)?;
        remove_one_control(from, cancel, &mut |_, _| {})?;
    }
    Ok(())
}

#[allow(dead_code)]
/// Deletes files and folders: to the trash can, or straight away when
/// `permanent` (Shift+Delete in 7zFM).
pub fn remove_items(paths: &[PathBuf], permanent: bool) -> OpResult {
    let cancel = CancelToken::new();
    remove_items_with_progress(paths, permanent, &cancel, &mut |_| {})
}

/// Deletes files and folders with progress and cancellation.
pub fn remove_items_with_progress(
    paths: &[PathBuf],
    permanent: bool,
    cancel: &CancelToken,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    let mut monitor = Monitor::new(emit);
    let first = paths
        .first()
        .map(|path| display_name(path))
        .unwrap_or_default();
    monitor.start(&first);
    let mut weights = Vec::with_capacity(paths.len());
    let mut total = 0u64;
    for path in paths {
        let bytes = measure_remove(path, cancel)?;
        weights.push(bytes);
        total = total.saturating_add(bytes);
    }
    monitor.set_total(total);
    let mut count = 0usize;
    let mut last = first;
    for (path, bytes) in paths.iter().zip(weights) {
        checkpoint(cancel)?;
        let label = display_name(path);
        if permanent {
            let mut advance = |bytes: u64, name: &str| monitor.advance(bytes, name, false);
            remove_one_control(path, cancel, &mut advance)?;
            // Empty files and folders carry no byte count; still name the
            // item in the status line.
            monitor.report(&label, false);
        } else {
            gio::File::for_path(path)
                .trash(None::<&gio::Cancellable>)
                .map_err(other)?;
            monitor.advance(bytes, &label, true);
        }
        last = label;
        count += 1;
    }
    monitor.finish(&last);
    Ok(crate::i18n::format(
        "Deleted %1 item(s)",
        &[&count.to_string()],
    ))
}

/// Removes one file or folder tree, calling `on_file` for every file so
/// a deletion can update its progress.  Symlinks are removed themselves,
/// never followed.
fn remove_one_control(
    path: &Path,
    cancel: &CancelToken,
    on_file: &mut dyn FnMut(u64, &str),
) -> Result<(), EngineError> {
    checkpoint(cancel)?;
    let meta = std::fs::symlink_metadata(path).map_err(other)?;
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).map_err(other)? {
            let entry = entry.map_err(other)?;
            remove_one_control(&entry.path(), cancel, on_file)?;
        }
        checkpoint(cancel)?;
        std::fs::remove_dir(path).map_err(other)?;
    } else {
        std::fs::remove_file(path).map_err(other)?;
        on_file(meta.len(), &display_name(path));
    }
    Ok(())
}

/// Creates an empty file.
pub fn create_file(folder: &Path, name: &str) -> OpResult {
    let name = name.trim();
    if name.is_empty() || name.contains('/') {
        return Err(other("the name is not a plain file name"));
    }
    let path = folder.join(name);
    if path.exists() {
        return Err(other(format!("{name} already exists")));
    }
    std::fs::write(&path, b"").map_err(other)?;
    Ok(crate::i18n::format(
        "Created %1",
        &[&path.display().to_string()],
    ))
}

/// Creates a symbolic or hard link.
pub fn create_link(link: &Path, target: &str, hard: bool) -> OpResult {
    let target = target.trim();
    if target.is_empty() {
        return Err(other("the link target is empty"));
    }
    if link.exists() {
        return Err(other(format!("{} already exists", link.display())));
    }
    if hard {
        std::fs::hard_link(target, link).map_err(other)?;
    } else {
        std::os::unix::fs::symlink(target, link).map_err(other)?;
    }
    Ok(crate::i18n::format(
        "Created %1",
        &[&link.display().to_string()],
    ))
}

#[allow(dead_code)]
/// Splits a file into `.001`, `.002`, ... volumes, like 7zFM's
/// "Split file".
pub fn split_file(path: &Path, volume_size: u64) -> OpResult {
    let cancel = CancelToken::new();
    split_file_with_progress(path, volume_size, &cancel, &mut |_| {})
}

/// Splits a file with progress and cancellation.
pub fn split_file_with_progress(
    path: &Path,
    volume_size: u64,
    cancel: &CancelToken,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    if volume_size == 0 {
        return Err(other("the volume size is zero"));
    }
    let length = std::fs::metadata(path).map_err(other)?.len();
    let label = display_name(path);
    let mut monitor = Monitor::new(emit);
    monitor.start(&label);
    monitor.set_total(length);
    let mut input = std::fs::File::open(path).map_err(other)?;
    let mut index = 1u32;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut remaining = volume_size;
    let mut volume = new_volume(path, index)?;
    loop {
        checkpoint(cancel)?;
        let take = std::cmp::min(remaining as usize, buffer.len());
        let read = input.read(&mut buffer[..take]).map_err(other)?;
        if read == 0 {
            break;
        }
        volume.write_all(&buffer[..read]).map_err(other)?;
        monitor.advance(read as u64, &label, false);
        remaining -= read as u64;
        if remaining == 0 {
            index += 1;
            volume = new_volume(path, index)?;
            remaining = volume_size;
        }
    }
    volume.flush().map_err(other)?;
    monitor.finish(&label);
    Ok(crate::i18n::format(
        "Split %1 into %2 volume(s)",
        &[&path.display().to_string(), &index.to_string()],
    ))
}

fn new_volume(path: &Path, index: u32) -> Result<std::fs::File, EngineError> {
    let name = format!("{}.{index:03}", path.display());
    std::fs::File::create(name).map_err(other)
}

#[allow(dead_code)]
/// Joins `first.001`, `first.002`, ... back into one file.  `first` is
/// the first volume (`name.001`); the output keeps the base name.
pub fn combine(first: &Path, output: &Path) -> OpResult {
    let cancel = CancelToken::new();
    combine_with_progress(first, output, &cancel, &mut |_| {})
}

fn combine_volumes(base: &Path, cancel: &CancelToken) -> Result<Vec<PathBuf>, EngineError> {
    let mut volumes = Vec::new();
    let mut index = 1u32;
    loop {
        checkpoint(cancel)?;
        let volume = PathBuf::from(format!("{}.{index:03}", base.display()));
        if !volume.is_file() {
            break;
        }
        volumes.push(volume);
        index += 1;
    }
    if volumes.is_empty() {
        return Err(other(format!("no volumes next to {}", base.display())));
    }
    Ok(volumes)
}

/// Combines split volumes with progress and cancellation.
pub fn combine_with_progress(
    first: &Path,
    output: &Path,
    cancel: &CancelToken,
    emit: &mut dyn FnMut(OpUpdate),
) -> OpResult {
    let label = display_name(output);
    let mut monitor = Monitor::new(emit);
    monitor.start(&label);
    let base = first.with_extension("");
    let volumes = combine_volumes(&base, cancel)?;
    let mut total = 0u64;
    for volume in &volumes {
        total = total.saturating_add(std::fs::metadata(volume).map_err(other)?.len());
    }
    monitor.set_total(total);
    let mut out = std::fs::File::create(output).map_err(other)?;
    let mut buffer = vec![0u8; 1024 * 1024];
    for volume in &volumes {
        let mut file = std::fs::File::open(volume).map_err(other)?;
        loop {
            checkpoint(cancel)?;
            let read = file.read(&mut buffer).map_err(other)?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).map_err(other)?;
            monitor.advance(read as u64, &label, false);
        }
    }
    out.flush().map_err(other)?;
    monitor.finish(&label);
    Ok(crate::i18n::format(
        "Combined %1 volume(s) into %2",
        &[&volumes.len().to_string(), &output.display().to_string()],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zs-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rename_moves_the_file() {
        let dir = scratch("rename");
        std::fs::write(dir.join("old.txt"), b"x").unwrap();
        let message = rename(&dir, "old.txt", "new.txt").unwrap();
        assert!(dir.join("new.txt").exists(), "{message}");
        assert!(!dir.join("old.txt").exists());
    }

    #[test]
    fn rename_refuses_a_slash() {
        let dir = scratch("rename-slash");
        assert!(rename(&dir, "old.txt", "a/b").is_err());
    }

    #[test]
    fn copy_and_move_and_remove() {
        let dir = scratch("copymove");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(source.join("a.txt"), b"hello").unwrap();

        copy_items(&[source.join("a.txt")], &target).unwrap();
        assert_eq!(std::fs::read(target.join("a.txt")).unwrap(), b"hello");

        move_items(&[source.join("a.txt")], &target.join("sub")).unwrap_err(); // no such folder
        std::fs::create_dir_all(target.join("sub")).unwrap();
        move_items(&[source.join("a.txt")], &target.join("sub")).unwrap();
        assert!(!source.join("a.txt").exists());

        remove_items(&[target.join("sub")], true).unwrap();
        assert!(!target.join("sub").exists());
    }

    #[test]
    fn create_file_and_link() {
        let dir = scratch("create");
        create_file(&dir, "plain.txt").unwrap();
        assert!(dir.join("plain.txt").exists());
        create_file(&dir, "plain.txt").unwrap_err(); // already there

        create_link(&dir.join("the-link"), "plain.txt", false).unwrap();
        assert!(std::fs::symlink_metadata(dir.join("the-link"))
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn split_and_combine_round_trip() {
        let dir = scratch("split");
        let path = dir.join("data.bin");
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();

        split_file(&path, 300).unwrap();
        for index in 1..=4 {
            let volume = format!("{}.{index:03}", path.display());
            assert!(std::fs::metadata(&volume).is_ok(), "{volume}");
        }

        let output = dir.join("joined.bin");
        combine(&dir.join("data.bin.001"), &output).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), data);
    }

    #[test]
    fn copy_reports_total_and_finishes_at_full_progress() {
        let dir = scratch("copy-progress");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(source.join("big.bin"), vec![7u8; 600 * 1024]).unwrap();
        let mut updates = Vec::new();
        let token = CancelToken::new();
        copy_items_with_progress(&[source.join("big.bin")], &target, &token, &mut |u| {
            updates.push(u)
        })
        .unwrap();
        assert!(updates.iter().any(|u| matches!(u, OpUpdate::Total(614400))));
        assert!(updates.iter().any(|u| matches!(
            u,
            OpUpdate::Progress { percent: 100, file } if file == "big.bin"
        )));
    }

    #[test]
    fn cancelled_copy_stops_before_writing() {
        let dir = scratch("copy-cancel");
        let target = dir.join("target");
        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        std::fs::create_dir_all(&target).unwrap();
        let token = CancelToken::new();
        token.cancel();
        let result = copy_items_with_progress(&[dir.join("a.txt")], &target, &token, &mut |_| {});
        assert!(matches!(result, Err(EngineError::Cancelled)));
        assert!(!target.join("a.txt").exists());
    }

    #[test]
    fn conflicts_lists_existing_target_files() {
        let dir = scratch("conflicts");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(source.join("folder")).unwrap();
        std::fs::create_dir_all(target.join("folder")).unwrap();
        std::fs::write(source.join("a.txt"), b"new").unwrap();
        std::fs::write(source.join("folder/b.txt"), b"new").unwrap();
        std::fs::write(source.join("folder/c.txt"), b"new").unwrap();
        std::fs::write(target.join("a.txt"), b"old").unwrap();
        std::fs::write(target.join("folder/b.txt"), b"old").unwrap();

        let token = CancelToken::new();
        let found = conflicts(
            &[source.join("a.txt"), source.join("folder")],
            &target,
            &token,
        )
        .unwrap();
        assert_eq!(found, vec!["a.txt".to_string(), "folder/b.txt".to_string()]);

        let plan = ConflictPlan::from_answers(&[
            ("a.txt".to_string(), ConflictAction::Rename),
            ("folder/b.txt".to_string(), ConflictAction::Overwrite),
        ]);
        copy_items_with_plan(
            &[source.join("a.txt"), source.join("folder")],
            &target,
            &token,
            &plan,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("folder/b.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("folder/c.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("a.txt")).unwrap(), b"old");
        assert_eq!(std::fs::read(target.join("a (1).txt")).unwrap(), b"new");
    }

    #[test]
    fn conflicts_refuses_a_target_inside_the_source() {
        let dir = scratch("conflicts-inside");
        let source = dir.join("source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("a.txt"), b"x").unwrap();
        let token = CancelToken::new();
        let error = conflicts(
            std::slice::from_ref(&source),
            &source.join("nested"),
            &token,
        )
        .unwrap_err();
        assert!(matches!(error, EngineError::Other(message) if !message.is_empty()));
        let moved = move_items_with_plan(
            std::slice::from_ref(&source),
            &source.join("nested"),
            &token,
            &ConflictPlan::default(),
            &mut |_| {},
        );
        assert!(moved.is_err());
    }

    #[test]
    fn move_sources_skips_items_already_in_the_target_folder() {
        let dir = scratch("move-sources");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(source.join("folder")).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        let same = target.join("already.txt");
        std::fs::write(&same, b"old").unwrap();
        let other = source.join("folder");
        let kept = move_sources(vec![same.clone(), target.clone(), other.clone()], &target);
        assert_eq!(kept, vec![other]);
    }

    #[test]
    fn copy_plan_overwrites_or_renames() {
        let dir = scratch("copy-plan");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(source.join("a.txt"), b"new").unwrap();
        std::fs::write(target.join("a.txt"), b"old").unwrap();
        let token = CancelToken::new();

        let overwrite =
            ConflictPlan::from_answers(&[("a.txt".to_string(), ConflictAction::Overwrite)]);
        copy_items_with_plan(
            std::slice::from_ref(&source.join("a.txt")),
            &target,
            &token,
            &overwrite,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("a.txt")).unwrap(), b"new");

        std::fs::write(target.join("a.txt"), b"old").unwrap();
        let rename = ConflictPlan::from_answers(&[("a.txt".to_string(), ConflictAction::Rename)]);
        copy_items_with_plan(
            std::slice::from_ref(&source.join("a.txt")),
            &target,
            &token,
            &rename,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("a.txt")).unwrap(), b"old");
        assert_eq!(std::fs::read(target.join("a (1).txt")).unwrap(), b"new");
    }

    #[test]
    fn move_plan_overwrites_renames_and_merges() {
        let dir = scratch("move-plan");
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::create_dir_all(source.join("folder")).unwrap();
        std::fs::create_dir_all(target.join("folder")).unwrap();
        std::fs::write(source.join("folder/a.txt"), b"new").unwrap();
        std::fs::write(source.join("folder/b.txt"), b"move").unwrap();
        std::fs::write(target.join("folder/a.txt"), b"old").unwrap();
        std::fs::write(target.join("folder/keep.txt"), b"keep").unwrap();
        let token = CancelToken::new();

        let plan =
            ConflictPlan::from_answers(&[("folder/a.txt".to_string(), ConflictAction::Overwrite)]);
        move_items_with_plan(
            &[source.join("folder")],
            &target,
            &token,
            &plan,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("folder/a.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("folder/b.txt")).unwrap(), b"move");
        assert_eq!(
            std::fs::read(target.join("folder/keep.txt")).unwrap(),
            b"keep"
        );
        assert!(!source.join("folder").exists());

        // A top-level file conflict: Rename keeps the old file and moves
        // the new one to a free name.
        std::fs::write(source.join("single.txt"), b"new").unwrap();
        std::fs::write(target.join("single.txt"), b"old").unwrap();
        let rename =
            ConflictPlan::from_answers(&[("single.txt".to_string(), ConflictAction::Rename)]);
        move_items_with_plan(
            std::slice::from_ref(&source.join("single.txt")),
            &target,
            &token,
            &rename,
            &mut |_| {},
        )
        .unwrap();
        assert!(!source.join("single.txt").exists());
        assert_eq!(std::fs::read(target.join("single.txt")).unwrap(), b"old");
        assert_eq!(
            std::fs::read(target.join("single (1).txt")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn remove_reports_progress_and_removes_tree() {
        let dir = scratch("remove-progress");
        let source = dir.join("source");
        std::fs::create_dir_all(source.join("sub")).unwrap();
        std::fs::write(source.join("sub/a.txt"), b"hello").unwrap();
        let mut updates = Vec::new();
        let token = CancelToken::new();
        remove_items_with_progress(std::slice::from_ref(&source), true, &token, &mut |u| {
            updates.push(u)
        })
        .unwrap();
        assert!(!source.exists());
        assert!(updates.iter().any(|u| matches!(u, OpUpdate::Total(5))));
        assert!(updates
            .iter()
            .any(|u| matches!(u, OpUpdate::Progress { percent: 100, .. })));
    }
}
