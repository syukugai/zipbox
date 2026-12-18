//! Formats and multi-volume sets.
//!
//! The engine can open a split archive from any volume, but the user
//! usually double clicks one part and expects the set to be found.  This
//! module resolves the naming schemes 7-Zip and WinRAR use and reports
//! the members that are missing.  File magic lives in [`crate::probe`].

use std::fs;
use std::path::{Path, PathBuf};

/// How a set of volumes is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Single,
    /// `name.001`, `name.002`, ...
    Split,
    /// `name.z01`, `name.z02`, ..., `name.zip`
    ZipSpanned,
    /// `name.part1.rar`, `name.part2.rar`, ...
    RarPart,
    /// `name.rar`, `name.r00`, `name.r01`, ...
    RarOld,
}

/// The volumes of an archive that exist, and the ones that are missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeSet {
    pub first: String,
    pub members: Vec<String>,
    pub scheme: Scheme,
    pub missing: Vec<String>,
}

impl VolumeSet {
    fn single(path: &str) -> VolumeSet {
        VolumeSet {
            first: path.to_string(),
            members: vec![path.to_string()],
            scheme: Scheme::Single,
            missing: Vec::new(),
        }
    }
}

/// Resolves any volume of a set to the first one and lists the rest.
pub fn resolve(path: &str) -> VolumeSet {
    if let Some(set) = split_set(path) {
        return set;
    }
    if let Some(set) = zip_spanned(path) {
        return set;
    }
    if let Some(set) = rar_part(path) {
        return set;
    }
    if let Some(set) = rar_old(path) {
        return set;
    }
    VolumeSet::single(path)
}

/// The first volume, kept for callers that only need that.
pub fn first_volume(path: &str) -> String {
    resolve(path).first
}

fn split_set(path: &str) -> Option<VolumeSet> {
    let (dir, name) = split_dir(path)?;
    let (stem, digits) = name.rsplit_once('.')?;
    if digits.len() != 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    if number == 0 {
        return None;
    }
    let existing = numbered(&dir, &format!("{stem}."), "", 3);
    if existing.is_empty() {
        return None;
    }
    let max = existing.iter().map(|(n, _)| *n).max()?;
    let first = path_in(&dir, format!("{stem}.001"));
    if !Path::new(&first).is_file() && number != 1 {
        return None;
    }
    Some(VolumeSet {
        first,
        members: existing.into_iter().map(|(_, p)| p).collect(),
        scheme: Scheme::Split,
        missing: (1..=max)
            .filter(|n| !dir.join(format!("{stem}.{n:03}")).is_file())
            .map(|n| path_in(&dir, format!("{stem}.{n:03}")))
            .collect(),
    })
}

fn zip_spanned(path: &str) -> Option<VolumeSet> {
    let (dir, name) = split_dir(path)?;
    let (stem, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    let is_z = extension.len() == 3
        && extension.starts_with('z')
        && extension[1..].bytes().all(|b| b.is_ascii_digit());
    if !is_z && extension != "zip" {
        return None;
    }

    let mut existing = numbered(&dir, &format!("{stem}.z"), "", 2);
    // A lone .zip is an ordinary archive, not a spanned set.
    if existing.is_empty() {
        return None;
    }
    let zip = path_in(&dir, format!("{stem}.zip"));
    if Path::new(&zip).is_file() {
        existing.push((u32::MAX, zip.clone()));
    }
    existing.sort_by_key(|(n, _)| *n);
    let z_max = existing
        .iter()
        .filter(|(n, _)| *n != u32::MAX)
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(0);
    let z01 = path_in(&dir, format!("{stem}.z01"));
    let first = if Path::new(&z01).is_file() {
        z01
    } else if Path::new(&zip).is_file() {
        zip.clone()
    } else {
        existing.first()?.1.clone()
    };
    let mut missing: Vec<String> = (1..=z_max)
        .filter(|n| !dir.join(format!("{stem}.z{n:02}")).is_file())
        .map(|n| path_in(&dir, format!("{stem}.z{n:02}")))
        .collect();
    if z_max > 0 && !Path::new(&zip).is_file() {
        missing.push(zip);
    }
    Some(VolumeSet {
        first,
        members: existing.into_iter().map(|(_, p)| p).collect(),
        scheme: Scheme::ZipSpanned,
        missing,
    })
}

fn rar_part(path: &str) -> Option<VolumeSet> {
    let (dir, name) = split_dir(path)?;
    let (stem, extension) = name.rsplit_once('.')?;
    if !extension.eq_ignore_ascii_case("rar") {
        return None;
    }
    let (prefix, part) = stem.rsplit_once(".part")?;
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let existing = numbered(&dir, &format!("{prefix}.part"), ".rar", 0);
    if existing.is_empty() {
        return None;
    }
    let max = existing.iter().map(|(n, _)| *n).max()?;
    Some(VolumeSet {
        first: path_in(&dir, format!("{prefix}.part1.rar")),
        members: existing.into_iter().map(|(_, p)| p).collect(),
        scheme: Scheme::RarPart,
        missing: (1..=max)
            .filter(|n| !dir.join(format!("{prefix}.part{n}.rar")).is_file())
            .map(|n| path_in(&dir, format!("{prefix}.part{n}.rar")))
            .collect(),
    })
}

fn rar_old(path: &str) -> Option<VolumeSet> {
    let (dir, name) = split_dir(path)?;
    let (stem, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    let is_r = extension.len() == 3
        && extension.starts_with('r')
        && extension[1..].bytes().all(|b| b.is_ascii_digit());
    if !is_r && extension != "rar" {
        return None;
    }

    let mut existing = numbered(&dir, &format!("{stem}.r"), "", 2);
    let rar = path_in(&dir, format!("{stem}.rar"));
    if Path::new(&rar).is_file() {
        existing.push((u32::MAX, rar.clone()));
    }
    if existing.is_empty() {
        return None;
    }
    existing.sort_by_key(|(n, _)| *n);
    let r_max = existing
        .iter()
        .filter(|(n, _)| *n != u32::MAX)
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(0);
    // A lone .rar is an ordinary archive, not an old-style volume set.
    if r_max == 0 {
        return None;
    }
    let first = if Path::new(&rar).is_file() {
        rar.clone()
    } else {
        existing.first()?.1.clone()
    };
    let mut missing: Vec<String> = (0..=r_max)
        .filter(|n| !dir.join(format!("{stem}.r{n:02}")).is_file())
        .map(|n| path_in(&dir, format!("{stem}.r{n:02}")))
        .collect();
    if r_max > 0 && !Path::new(&rar).is_file() {
        missing.push(rar);
    }
    Some(VolumeSet {
        first,
        members: existing.into_iter().map(|(_, p)| p).collect(),
        scheme: Scheme::RarOld,
        missing,
    })
}

fn path_in(dir: &Path, name: String) -> String {
    dir.join(name).display().to_string()
}

/// Files in the directory of `path` whose name is `prefix + digits(width) +
/// suffix`, with the numeric value.
fn numbered(dir: &Path, prefix: &str, suffix: &str, width: usize) -> Vec<(u32, String)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        let Some(rest) = rest.strip_suffix(suffix) else {
            continue;
        };
        if width != 0 && rest.len() != width {
            continue;
        }
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(number) = rest.parse::<u32>() {
            found.push((number, entry.path().display().to_string()));
        }
    }
    found
}

fn split_dir(path: &str) -> Option<(PathBuf, String)> {
    let path = Path::new(path);
    let name = path.file_name()?.to_string_lossy().into_owned();
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    Some((dir.to_path_buf(), name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "zs-volume-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn file(&self, name: &str) -> String {
            let path = self.0.join(name);
            fs::write(&path, b"x").unwrap();
            path.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_files_are_left_alone() {
        let set = resolve("/tmp/nope.7z.002");
        assert_eq!(set.first, "/tmp/nope.7z.002");
        assert_eq!(set.scheme, Scheme::Single);
        assert_eq!(resolve("/tmp/plain.7z").scheme, Scheme::Single);
    }

    #[test]
    fn split_set_resolves_and_reports_a_gap() {
        let dir = TempDir::new("split");
        let first = dir.file("disk.7z.001");
        dir.file("disk.7z.002");
        let fourth = dir.file("disk.7z.004");
        let set = resolve(&fourth);
        assert_eq!(set.first, first);
        assert_eq!(set.scheme, Scheme::Split);
        assert_eq!(set.members.len(), 3);
        assert_eq!(
            set.missing,
            [dir.0.join("disk.7z.003").display().to_string()]
        );
    }

    #[test]
    fn zip_spanned_resolves_to_the_first_z_volume() {
        let dir = TempDir::new("zip");
        let z1 = dir.file("a.z01");
        dir.file("a.z02");
        dir.file("a.zip");
        let set = resolve(&dir.0.join("a.zip").display().to_string());
        assert_eq!(set.first, z1);
        assert_eq!(set.scheme, Scheme::ZipSpanned);
        assert_eq!(set.members.len(), 3);
        assert!(set.missing.is_empty());
    }

    #[test]
    fn winrar_parts_resolve_to_part_one() {
        let dir = TempDir::new("rar");
        let p1 = dir.file("movie.part1.rar");
        dir.file("movie.part2.rar");
        let set = resolve(&dir.0.join("movie.part2.rar").display().to_string());
        assert_eq!(set.first, p1);
        assert_eq!(set.scheme, Scheme::RarPart);
    }

    #[test]
    fn old_rar_volumes_start_at_the_rar() {
        let dir = TempDir::new("old");
        let first = dir.file("a.rar");
        dir.file("a.r00");
        dir.file("a.r01");
        let set = resolve(&dir.0.join("a.r01").display().to_string());
        assert_eq!(set.first, first);
        assert_eq!(set.scheme, Scheme::RarOld);
        assert_eq!(set.members.len(), 3);
        assert!(set.missing.is_empty());
    }

    #[test]
    fn a_plain_zip_or_rar_is_not_a_volume_set() {
        let dir = TempDir::new("plain-archives");
        let zip = dir.file("plain.zip");
        let rar = dir.file("plain.rar");
        assert_eq!(resolve(&zip).scheme, Scheme::Single);
        assert_eq!(resolve(&rar).scheme, Scheme::Single);
    }

    #[test]
    fn non_numeric_suffix_is_not_a_volume() {
        let dir = TempDir::new("plain");
        let file = dir.file("notes.txt");
        assert_eq!(resolve(&file).scheme, Scheme::Single);
        assert_eq!(first_volume(&file), file);
    }
}
