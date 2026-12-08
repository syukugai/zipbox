//! Archive format sniffing.
//!
//! Extensions lie: a `.001` may be a plain file, a `.bin` may be a zip.
//! The first bytes are the reliable answer, so opening a file checks
//! them before handing the path to 7-Zip.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// What the first bytes of a file say it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    SevenZip,
    Zip,
    Rar,
    Gzip,
    Xz,
    Bzip2,
    Tar,
    Iso,
    Cab,
    Wim,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::SevenZip => "7z",
            Format::Zip => "zip",
            Format::Rar => "rar",
            Format::Gzip => "gzip",
            Format::Xz => "xz",
            Format::Bzip2 => "bzip2",
            Format::Tar => "tar",
            Format::Iso => "iso",
            Format::Cab => "cab",
            Format::Wim => "wim",
        }
    }
}

/// Reads the signature of `path`; `None` when it is not an archive or
/// the file cannot be read.
pub fn sniff(path: &Path) -> Option<Format> {
    let mut file = fs::File::open(path).ok()?;
    let mut head = [0u8; 512];
    let read = file.read(&mut head).ok()?;
    let head = &head[..read];

    if head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some(Format::SevenZip);
    }
    if head.starts_with(b"PK\x03\x04")
        || head.starts_with(b"PK\x05\x06")
        || head.starts_with(b"PK\x07\x08")
    {
        return Some(Format::Zip);
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return Some(Format::Rar);
    }
    if head.starts_with(&[0x1F, 0x8B]) {
        return Some(Format::Gzip);
    }
    if head.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        return Some(Format::Xz);
    }
    if head.starts_with(b"BZh") {
        return Some(Format::Bzip2);
    }
    if head.starts_with(b"MSCF") {
        return Some(Format::Cab);
    }
    if head.starts_with(b"MSWIM") {
        return Some(Format::Wim);
    }
    if head.len() > 262 && &head[257..262] == b"ustar" {
        return Some(Format::Tar);
    }
    if let Ok(mut file) = fs::File::open(path) {
        let mut signature = [0u8; 5];
        if file.seek(SeekFrom::Start(0x8001)).is_ok()
            && file.read_exact(&mut signature).is_ok()
            && &signature == b"CD001"
        {
            return Some(Format::Iso);
        }
    }
    None
}

/// True when the magic says the file is an archive the engine can try.
pub fn looks_like_archive(path: &Path) -> bool {
    sniff(path).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "zs-probe-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_common_signatures_are_recognized() {
        let dir = TempDir::new("magic");
        let cases: &[(&str, &[u8], Format)] = &[
            (
                "a.7z",
                &[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C],
                Format::SevenZip,
            ),
            ("a.zip", b"PK\x03\x04", Format::Zip),
            ("a.rar", b"Rar!\x1A\x07\x01\x00", Format::Rar),
            ("a.gz", &[0x1F, 0x8B], Format::Gzip),
            ("a.xz", &[0xFD, b'7', b'z', b'X', b'Z', 0x00], Format::Xz),
            ("a.bz2", b"BZh9", Format::Bzip2),
            ("a.cab", b"MSCF", Format::Cab),
            ("a.wim", b"MSWIM\0\0\0", Format::Wim),
        ];
        for (name, bytes, format) in cases {
            let path = dir.file(name, bytes);
            assert_eq!(sniff(&path), Some(*format), "{name}");
        }
    }

    #[test]
    fn tar_is_recognized_at_its_offset() {
        let dir = TempDir::new("tar");
        let mut bytes = vec![0u8; 512];
        bytes[257..262].copy_from_slice(b"ustar");
        let path = dir.file("a.tar", &bytes);
        assert_eq!(sniff(&path), Some(Format::Tar));
    }

    #[test]
    fn iso_is_recognized_at_its_offset() {
        let dir = TempDir::new("iso");
        let mut bytes = vec![0u8; 0x8001 + 5];
        bytes[0x8001..0x8006].copy_from_slice(b"CD001");
        let path = dir.file("a.iso", &bytes);
        assert_eq!(sniff(&path), Some(Format::Iso));
    }

    #[test]
    fn plain_text_is_not_an_archive() {
        let dir = TempDir::new("text");
        let path = dir.file("notes.txt", b"hello, this is not an archive\n");
        assert_eq!(sniff(&path), None);
        assert!(!looks_like_archive(&path));
    }
}
