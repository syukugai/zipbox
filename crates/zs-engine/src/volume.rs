//! Multi-volume archive helpers.
//!
//! 7-Zip opens a split archive from any volume and reads the rest, but
//! asking for the first volume is what the user means when they double
//! click `backup.7z.003`.

use std::path::Path;

/// Resolves `foo.7z.003` or `foo.part3.rar` to the first volume of the set,
/// when that file exists.  Anything else is returned unchanged.
///
/// Two naming schemes are handled:
///
/// ```text
/// name.001 / name.002 ...       (7-Zip, zip, and friends)
/// name.part1.rar / part2.rar    (WinRAR)
/// ```
pub fn first_volume(path: &str) -> String {
    if let Some(first) = first_of_split_set(path) {
        return first;
    }
    if let Some(first) = first_of_part_set(path) {
        return first;
    }
    path.to_string()
}

/// `name.002` -> `name.001` when `name.001` exists.
fn first_of_split_set(path: &str) -> Option<String> {
    let (stem, digits) = path.rsplit_once('.')?;
    if digits.len() != 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if digits == "001" {
        return None;
    }
    let first = format!("{stem}.001");
    exists(&first).then_some(first)
}

/// `name.part3.rar` -> `name.part1.rar` when it exists.
fn first_of_part_set(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    let (stem, ext) = lower.rsplit_once('.')?;
    if ext != "rar" && ext != "7z" && ext != "zip" {
        return None;
    }
    let (prefix, part) = stem.rsplit_once(".part")?;
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // `part` is the digit run at the end of `stem`, and `stem` drops the
    // extension, so its offset has to be measured from the start of the
    // whole path to slice the original text (which keeps the file name's
    // case as the user typed it).
    let digits_start = prefix.len() + ".part".len();
    let digits_end = digits_start + part.len();
    // `digits_start` points at the first digit, so the slice ends right
    // before it and the replacement "1" takes the digits' place.
    let first = format!("{}1{}", &path[..digits_start], &path[digits_end..]);
    exists(&first).then_some(first)
}

fn exists(path: &str) -> bool {
    Path::new(path).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A scratch directory that is removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "zs-volume-{}-{:?}",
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
    fn missing_files_are_returned_unchanged() {
        assert_eq!(
            first_volume("/tmp/nope.7z.002"),
            "/tmp/nope.7z.002".to_string()
        );
        assert_eq!(first_volume("/tmp/plain.7z"), "/tmp/plain.7z".to_string());
    }

    #[test]
    fn second_volume_resolves_to_the_first() {
        let dir = TempDir::new();
        let first = dir.file("disk.7z.001");
        let second = dir.file("disk.7z.002");
        assert_eq!(first_volume(&second), first);
    }

    #[test]
    fn first_volume_is_left_alone() {
        let dir = TempDir::new();
        let first = dir.file("disk.7z.001");
        assert_eq!(first_volume(&first), first);
    }

    #[test]
    fn winrar_part_set_resolves_to_part1() {
        let dir = TempDir::new();
        let part1 = dir.file("movie.part1.rar");
        let part4 = dir.file("movie.part4.rar");
        assert_eq!(first_volume(&part4), part1);
    }

    #[test]
    fn non_numeric_suffix_is_not_a_volume() {
        let dir = TempDir::new();
        let file = dir.file("notes.txt");
        assert_eq!(first_volume(&file), file);
    }
}
