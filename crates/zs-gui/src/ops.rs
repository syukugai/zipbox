//! Local file system operations.
//!
//! Everything here blocks, so the component runs it on a worker thread
//! through [`crate::jobs::local`].  The archive side of the same commands
//! goes to the 7-Zip engine instead (`rn`, `d`, `x`); this module is only
//! for plain files and folders, which is also why the errors are plain
//! strings wrapped in [`EngineError::Other`].

use std::path::{Path, PathBuf};

use gtk4::gio;
use gtk4::gio::prelude::*;
use zs_engine::EngineError;

type OpResult = Result<String, EngineError>;

fn other(error: impl std::fmt::Display) -> EngineError {
    EngineError::Other(error.to_string())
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

/// Copies files and folders into `target`, one level of naming per item.
pub fn copy_items(paths: &[PathBuf], target: &Path) -> OpResult {
    let mut count = 0usize;
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| other(format!("no name: {}", path.display())))?;
        copy_one(path, &target.join(name))?;
        count += 1;
    }
    Ok(crate::i18n::format(
        "Copied %1 item(s) to %2",
        &[&count.to_string(), &target.display().to_string()],
    ))
}

fn copy_one(from: &Path, to: &Path) -> Result<(), EngineError> {
    let meta = std::fs::metadata(from).map_err(other)?;
    if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(other)?;
        for entry in std::fs::read_dir(from).map_err(other)? {
            let entry = entry.map_err(other)?;
            copy_one(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(from, to).map_err(other)?;
    }
    Ok(())
}

/// Moves files and folders into `target`: a rename when the volumes
/// allow it, a copy and remove otherwise.
pub fn move_items(paths: &[PathBuf], target: &Path) -> OpResult {
    let mut count = 0usize;
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| other(format!("no name: {}", path.display())))?;
        let to = target.join(name);
        if to.exists() {
            return Err(other(format!("{} already exists", to.display())));
        }
        if std::fs::rename(path, &to).is_err() {
            copy_one(path, &to)?;
            remove_one(path)?;
        }
        count += 1;
    }
    Ok(crate::i18n::format(
        "Moved %1 item(s) to %2",
        &[&count.to_string(), &target.display().to_string()],
    ))
}

/// Deletes files and folders: to the trash can, or straight away when
/// `permanent` (Shift+Delete in 7zFM).
pub fn remove_items(paths: &[PathBuf], permanent: bool) -> OpResult {
    let mut count = 0usize;
    for path in paths {
        if permanent {
            remove_one(path)?;
        } else {
            gio::File::for_path(path)
                .trash(None::<&gio::Cancellable>)
                .map_err(other)?;
        }
        count += 1;
    }
    Ok(crate::i18n::format(
        "Deleted %1 item(s)",
        &[&count.to_string()],
    ))
}

fn remove_one(path: &Path) -> Result<(), EngineError> {
    let meta = std::fs::symlink_metadata(path).map_err(other)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(path).map_err(other)?;
    } else {
        std::fs::remove_file(path).map_err(other)?;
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

/// Splits a file into `.001`, `.002`, ... volumes, like 7zFM's
/// "Split file".
pub fn split_file(path: &Path, volume_size: u64) -> OpResult {
    if volume_size == 0 {
        return Err(other("the volume size is zero"));
    }
    use std::io::{Read, Write};

    let mut input = std::fs::File::open(path).map_err(other)?;
    let mut index = 1u32;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut remaining = volume_size;
    let mut volume = new_volume(path, index)?;
    loop {
        let take = std::cmp::min(remaining as usize, buffer.len());
        let read = input.read(&mut buffer[..take]).map_err(other)?;
        if read == 0 {
            break;
        }
        volume.write_all(&buffer[..read]).map_err(other)?;
        remaining -= read as u64;
        if remaining == 0 {
            index += 1;
            volume = new_volume(path, index)?;
            remaining = volume_size;
        }
    }
    Ok(crate::i18n::format(
        "Split %1 into %2 volume(s)",
        &[&path.display().to_string(), &index.to_string()],
    ))
}

fn new_volume(path: &Path, index: u32) -> Result<std::fs::File, EngineError> {
    let name = format!("{}.{index:03}", path.display());
    std::fs::File::create(name).map_err(other)
}

/// Joins `first.001`, `first.002`, ... back into one file.  `first` is
/// the first volume (`name.001`); the output keeps the base name.
pub fn combine(first: &Path, output: &Path) -> OpResult {
    use std::io::{Read, Write};

    let base = first.with_extension("");
    let mut out = std::fs::File::create(output).map_err(other)?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut index = 1u32;
    loop {
        let volume = format!("{}.{index:03}", base.display());
        let Ok(mut file) = std::fs::File::open(&volume) else {
            break;
        };
        loop {
            let read = file.read(&mut buffer).map_err(other)?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).map_err(other)?;
        }
        index += 1;
    }
    if index == 1 {
        return Err(other(format!("no volumes next to {}", first.display())));
    }
    Ok(crate::i18n::format(
        "Combined %1 volume(s) into %2",
        &[&(index - 1).to_string(), &output.display().to_string()],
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
}
