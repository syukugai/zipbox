//! Incremental parser for `7z l -slt -ba -- <archive>`.
//!
//! The listing is a sequence of `Key = Value` blocks separated by blank
//! lines.  Keys may contain spaces (`Packed Size`), values may contain `=`
//! and arbitrary unicode, so a line is split on its **first** `=` only.
//!
//! The parser is incremental: feed it chunks of stdout and it hands out
//! complete entries as soon as a block terminator is seen.  This is what
//! keeps a 100k-item listing from stalling the caller.
//!
//! The buffer holds raw bytes rather than a `String` so that a chunk
//! boundary in the middle of a UTF-8 sequence cannot corrupt a name.

use std::collections::BTreeMap;

use chrono::NaiveDateTime;

use crate::entry::ArchiveEntry;

/// Streaming parser for the `-slt` listing.
#[derive(Debug, Default)]
pub struct SltParser {
    /// Bytes of the line currently arriving; only complete lines are
    /// turned into fields, so a chunk boundary inside a multi-byte
    /// character cannot corrupt it.
    line: Vec<u8>,
    /// The complete, cleaned lines of the block being built.
    block: Vec<u8>,
    entries: Vec<ArchiveEntry>,
    parsed_count: usize,
}

impl SltParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed raw bytes; any chunking works, including one byte at a time.
    pub fn feed(&mut self, chunk: &[u8]) {
        for &byte in chunk {
            if byte == b'\n' {
                self.end_line();
            } else {
                self.line.push(byte);
            }
        }
    }

    /// Finish the stream.  7-Zip ends a listing with a block that has no
    /// trailing blank line, so the last one is flushed here.
    pub fn finish(&mut self) {
        self.end_line();
        self.close_block();
    }

    /// Entries parsed so far; the internal list is drained.
    pub fn take_entries(&mut self) -> Vec<ArchiveEntry> {
        std::mem::take(&mut self.entries)
    }

    /// Number of entries handed out over the lifetime of the parser.
    pub fn entry_count(&self) -> usize {
        self.parsed_count
    }

    /// One-shot helper for a complete listing.
    pub fn parse(data: &[u8]) -> Vec<ArchiveEntry> {
        let mut parser = SltParser::new();
        parser.feed(data);
        parser.finish();
        parser.take_entries()
    }

    /// Parse a single `Key = Value` block; a trailing blank line is not
    /// required.  Returns an entry with an empty path when the block is
    /// noise (totals, separators) or has no `Path` key.
    pub fn parse_block(block: &str) -> ArchiveEntry {
        let mut fields: BTreeMap<String, String> = BTreeMap::new();

        for raw_line in block.split('\n') {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.trim().is_empty() {
                continue;
            }
            // Split on the FIRST '=' only: a path may contain '='.
            let Some(eq) = line.find('=') else {
                continue;
            };
            if eq == 0 {
                continue;
            }
            let key = line[..eq].trim().to_string();
            let value = line[eq + 1..].trim().to_string();
            fields.insert(key, value);
        }

        let mut entry = ArchiveEntry {
            path: field(&fields, "Path"),
            ..ArchiveEntry::default()
        };
        if entry.path.is_empty() {
            return entry;
        }

        let attributes = field(&fields, "Attributes");
        let mode = field(&fields, "Mode");

        entry.attributes = attributes.clone();
        entry.mode = mode.clone();
        entry.entry_type = field(&fields, "Type");
        entry.crc = field(&fields, "CRC");
        entry.method = field(&fields, "Method");
        entry.comment = field(&fields, "Comment");
        entry.sym_link_target = field(&fields, "Symbolic Link");
        entry.hard_link_target = field(&fields, "Hard Link");

        entry.size = to_size(&field(&fields, "Size"));
        entry.packed_known = fields.contains_key("Packed Size");
        entry.packed_size = to_size(&field(&fields, "Packed Size"));

        entry.modified = parse_time(&field(&fields, "Modified"));
        entry.created = parse_time(&field(&fields, "Created"));
        entry.accessed = parse_time(&field(&fields, "Accessed"));

        let folder = field(&fields, "Folder");
        entry.is_dir = folder.trim() == "+" || looks_like_dir(&attributes, &mode, &entry.path);
        entry.is_sym_link =
            !entry.sym_link_target.is_empty() || looks_like_sym_link(&attributes, &mode);
        entry.is_hard_link = !entry.hard_link_target.is_empty();

        let encrypted_flag = field(&fields, "Encrypted");
        let method_upper = entry.method.to_ascii_uppercase();
        entry.encrypted = encrypted_flag.trim() == "+"
            || method_upper.contains("AES")
            || method_upper.contains("ZIPCRYPTO");

        let block_field = field(&fields, "Block");
        if !block_field.trim().is_empty() {
            entry.block = block_field.trim().parse().unwrap_or(0);
        }

        split_name_and_parent(&mut entry);
        entry
    }

    /// Completes the line being received and appends it to the block.
    fn end_line(&mut self) {
        if self.line.is_empty() {
            // A blank line ends the block.
            self.close_block();
            return;
        }

        // -bsp1 prints the progress to stdout as well, and because it
        // redraws in place the progress and the first "Key = Value" line
        // end up on the SAME physical line.  Applying the backspace and
        // carriage-return rewriting leaves the clean field line.
        // A trailing CR belongs to the CRLF line ending; an inner one is a
        // redraw and is handled by the sanitizer.
        if self.line.last() == Some(&b'\r') {
            self.line.pop();
        }
        let clean = crate::progress::sanitize_line(&self.line);
        self.line.clear();

        if clean.is_empty() {
            self.close_block();
            return;
        }
        self.block.extend_from_slice(clean.as_bytes());
        self.block.push(b'\n');
    }

    fn close_block(&mut self) {
        if !is_blank(&self.block) {
            let text = String::from_utf8_lossy(&self.block).into_owned();
            let entry = Self::parse_block(&text);
            if entry.is_valid() {
                self.entries.push(entry);
                self.parsed_count += 1;
            }
            // Blocks without a Path are listing noise and simply dropped.
        }
        self.block.clear();
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| b.is_ascii_whitespace())
}

fn field(fields: &BTreeMap<String, String>, key: &str) -> String {
    fields.get(key).cloned().unwrap_or_default()
}

fn to_size(value: &str) -> u64 {
    value.trim().parse::<u64>().unwrap_or(0)
}

/// Parses the timestamps 7-Zip prints.  Both formats appear:
///
/// ```text
/// 2026-10-21 23:34:20.7811104    (7z, up to 7 fractional digits)
/// 2026-10-21 23:34:20            (tar)
/// 2026-10-21T23:34:20Z           (ISO with a Z suffix)
/// ```
fn parse_time(value: &str) -> Option<NaiveDateTime> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }

    // `%.f` accepts an optional fractional part, with any number of digits.
    const FORMATS: [&str; 3] = [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
    ];

    let cleaned = v.trim_end_matches('Z');
    for format in FORMATS {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(cleaned, format) {
            return Some(parsed);
        }
    }

    // Sub-second precision beyond what chrono keeps (e.g. ".7811104" is
    // fine, but a trailing dot with nothing after it is not).
    if cleaned.len() > 19 {
        let trimmed = &cleaned[..23.min(cleaned.len())];
        for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"] {
            if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, format) {
                return Some(parsed);
            }
        }
    }
    None
}

/// A directory is: the path ends with `/`, the attribute flags contain
/// `D`, or the posix mode starts with `d`.
fn looks_like_dir(attributes: &str, mode: &str, path: &str) -> bool {
    if path.ends_with('/') {
        return true;
    }
    let attrs = attributes.trim();
    if !attrs.is_empty() {
        // Flag letters come before the first space: "D", "DR_", "A_".
        let flags = match attrs.find(' ') {
            Some(space) => &attrs[..space],
            None => attrs,
        };
        if flags.contains('D') {
            return true;
        }
        if attrs.starts_with('d') {
            return true; // posix "drwxr-xr-x"
        }
    }
    mode.trim().starts_with('d')
}

fn looks_like_sym_link(attributes: &str, mode: &str) -> bool {
    if mode.trim().starts_with('l') {
        return true;
    }
    let attrs = attributes.trim();
    let flags = match attrs.find(' ') {
        Some(space) => &attrs[..space],
        None => attrs,
    };
    flags.contains('L') || flags.starts_with('l')
}

/// Splits `path` into `name` and `parent_path`, normalising a trailing
/// slash so that `sample/` and `sample` name the same directory.
fn split_name_and_parent(entry: &mut ArchiveEntry) {
    let mut path = entry.path.clone();
    if entry.name.is_empty() {
        // Not reached in practice: name is computed below for every entry.
    }

    let slash = path.rfind('/');
    entry.name = match slash {
        Some(idx) => path[idx + 1..].to_string(),
        None => path.clone(),
    };
    entry.parent_path = match slash {
        Some(idx) => path[..idx].to_string(),
        None => String::new(),
    };

    if entry.name.is_empty() {
        // Trailing slash directory: "sample/" -> name "sample".
        while path.ends_with('/') {
            path.pop();
        }
        entry.path = path;
        let slash = entry.path.rfind('/');
        entry.name = match slash {
            Some(idx) => entry.path[idx + 1..].to_string(),
            None => entry.path.clone(),
        };
        entry.parent_path = match slash {
            Some(idx) => entry.path[..idx].to_string(),
            None => String::new(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_seven_z_style_block() {
        let block = concat!(
            "Path = sample/a.txt\n",
            "Size = 6\n",
            "Packed Size = 34\n",
            "Modified = 2026-10-21 23:34:20.7811104\n",
            "Attributes = A -rw-rw-r--\n",
            "CRC = 363A3020\n",
            "Encrypted = -\n",
            "Method = LZMA2:12\n",
            "Block = 0\n",
        );

        let entry = SltParser::parse_block(block);
        assert_eq!(entry.path, "sample/a.txt");
        assert_eq!(entry.name, "a.txt");
        assert_eq!(entry.parent_path, "sample");
        assert_eq!(entry.size, 6);
        assert_eq!(entry.packed_size, 34);
        assert!(entry.packed_known);
        assert!(!entry.is_dir);
        assert!(!entry.encrypted);
        assert_eq!(entry.crc, "363A3020");
        assert_eq!(entry.method, "LZMA2:12");
        assert_eq!(entry.block, 0);
        assert!(entry.modified.is_some());
    }

    #[test]
    fn parse_directory_flags() {
        let block = concat!(
            "Path = sample\n",
            "Size = 0\n",
            "Packed Size = 0\n",
            "Attributes = D drwxrwxr-x\n",
        );

        let entry = SltParser::parse_block(block);
        assert!(entry.is_dir);
        assert_eq!(entry.name, "sample");
    }

    #[test]
    fn parse_tar_style_block() {
        let block = concat!(
            "Path = sample/sub\n",
            "Folder = +\n",
            "Size = 0\n",
            "Packed Size = 0\n",
            "Modified = 2026-10-21 23:34:20\n",
            "Mode = drwxrwxr-x\n",
            "User ID = 0\n",
        );

        let entry = SltParser::parse_block(block);
        assert!(entry.is_dir);
        assert_eq!(entry.name, "sub");
        assert_eq!(entry.parent_path, "sample");
        assert_eq!(entry.mode, "drwxrwxr-x");
    }

    #[test]
    fn parse_sym_link() {
        let block = concat!(
            "Path = sample/link.txt\n",
            "Folder = -\n",
            "Size = 6\n",
            "Packed Size = 512\n",
            "Mode = lrwxrwxrwx\n",
            "Symbolic Link = a.txt\n",
        );

        let entry = SltParser::parse_block(block);
        assert!(entry.is_sym_link);
        assert!(!entry.is_dir);
        assert_eq!(entry.sym_link_target, "a.txt");
    }

    #[test]
    fn parse_encrypted_entry() {
        let block = concat!(
            "Path = secret.txt\n",
            "Size = 10\n",
            "Packed Size = 20\n",
            "Encrypted = +\n",
            "Method = LZMA2:12 7zAES:19\n",
        );

        let entry = SltParser::parse_block(block);
        assert!(entry.encrypted);
    }

    #[test]
    fn parse_unicode_and_equals_in_path() {
        let block = concat!(
            "Path = 文档/名称 = 测试.txt\n",
            "Size = 1\n",
            "Packed Size = 2\n",
        );

        let entry = SltParser::parse_block(block);
        assert_eq!(entry.path, "文档/名称 = 测试.txt");
        assert_eq!(entry.name, "名称 = 测试.txt");
        assert_eq!(entry.parent_path, "文档");
    }

    #[test]
    fn parse_incremental_feed() {
        let data = "Path = one.txt\nSize = 1\n\nPath = two.txt\nSize = 2\n\n";

        // Feed one byte at a time: the worst case for chunk boundaries.
        let mut parser = SltParser::new();
        for byte in data.as_bytes() {
            parser.feed(std::slice::from_ref(byte));
        }
        parser.finish();

        let entries = parser.take_entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "one.txt");
        assert_eq!(entries[1].name, "two.txt");
    }

    #[test]
    fn parse_incremental_feed_splits_utf8() {
        // A chunk boundary in the middle of a multi-byte character must not
        // corrupt the name.
        let data = "Path = 中文文件.txt\nSize = 1\n\n";
        let bytes = data.as_bytes();

        for split in 0..bytes.len() {
            let mut parser = SltParser::new();
            parser.feed(&bytes[..split]);
            parser.feed(&bytes[split..]);
            parser.finish();

            let entries = parser.take_entries();
            assert_eq!(entries.len(), 1, "split at {split}");
            assert_eq!(entries[0].name, "中文文件.txt", "split at {split}");
        }
    }

    #[test]
    fn parse_trailing_slash_directory() {
        let block = "Path = sample/\nSize = 0\nAttributes = D\n";

        let entry = SltParser::parse_block(block);
        assert!(entry.is_dir);
        assert_eq!(entry.path, "sample");
        assert_eq!(entry.name, "sample");
        assert!(entry.parent_path.is_empty());
    }

    #[test]
    fn packed_size_missing() {
        let block = "Path = sparse.bin\nSize = 5\nBlock = 0\n";

        let entry = SltParser::parse_block(block);
        assert!(!entry.packed_known);
        assert_eq!(entry.packed_size, 0);
    }

    #[test]
    fn noise_blocks_are_dropped() {
        let data = "----------\n\nPath = real.txt\nSize = 1\n\n";
        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "real.txt");
    }

    #[test]
    fn block_without_path_yields_invalid_entry() {
        let entry = SltParser::parse_block("Size = 5\nPacked Size = 0\n");
        assert!(!entry.is_valid());
        assert!(entry.path.is_empty());
    }

    #[test]
    fn progress_noise_in_front_of_an_entry_is_removed() {
        // 7-Zip redraws the "0M Scan" line with backspaces and never
        // terminates it, so the first field shares its physical line.
        let mut data = String::from("  0M Scan /tmp/thing/");
        for _ in 0..21 {
            data.push('\u{8}');
        }
        for _ in 0..20 {
            data.push(' ');
        }
        for _ in 0..20 {
            data.push('\u{8}');
        }
        data.push_str("Path = first.txt\nSize = 1\n\n");
        data.push_str("Path = second.txt\nSize = 2\n\n");

        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 2, "{entries:?}");
        assert_eq!(entries[0].name, "first.txt");
        assert_eq!(entries[1].name, "second.txt");
    }

    #[test]
    fn crlf_line_endings_are_accepted() {
        let data = "Path = win.txt\r\nSize = 3\r\n\r\n";
        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "win.txt");
        assert_eq!(entries[0].size, 3);
    }

    /// A listing with everything the real parser has to survive: unicode,
    /// directories, an '=' in a name, and CRLF endings.
    fn sample_listing() -> &'static str {
        concat!(
            "Path = docs\n",
            "Folder = +\n",
            "Size = 0\n",
            "Packed Size = 0\n",
            "\n",
            "Path = docs/指南 = 一.txt\n",
            "Size = 12\n",
            "Packed Size = 34\n",
            "Modified = 2026-10-21 23:34:20.7811104\n",
            "CRC = 363A3020\n",
            "\n",
            "Path = tail.bin\n",
            "Size = 4096\n",
            "Packed Size = 1024\n",
            "Encrypted = -\n",
            "\n",
        )
    }

    #[test]
    fn one_byte_feeds_match_a_single_parse() {
        let data = sample_listing();
        let whole = SltParser::parse(data.as_bytes());

        let mut parser = SltParser::new();
        for byte in data.as_bytes() {
            parser.feed(std::slice::from_ref(byte));
        }
        parser.finish();

        assert_eq!(parser.take_entries(), whole);
        assert_eq!(whole.len(), 3);
    }

    #[test]
    fn every_chunk_split_matches_a_single_parse() {
        let data = sample_listing();
        let bytes = data.as_bytes();
        let whole = SltParser::parse(bytes);

        // Not every split is realistic, but every one must produce the
        // same entries: the parser buffers incomplete lines and blocks.
        for split in 0..=bytes.len() {
            let mut parser = SltParser::new();
            parser.feed(&bytes[..split]);
            parser.feed(&bytes[split..]);
            parser.finish();
            assert_eq!(parser.take_entries(), whole, "split at {split}");
        }
    }

    #[test]
    fn random_chunk_splits_match_a_single_parse() {
        let data = sample_listing();
        let bytes = data.as_bytes();
        let whole = SltParser::parse(bytes);

        // A small deterministic LCG keeps the test reproducible without a
        // property-testing dependency.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for round in 0..500 {
            let mut parser = SltParser::new();
            let mut offset = 0;
            while offset < bytes.len() {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let width = 1 + (seed >> 33) as usize % 17;
                let end = (offset + width).min(bytes.len());
                parser.feed(&bytes[offset..end]);
                offset = end;
            }
            parser.finish();
            assert_eq!(parser.take_entries(), whole, "round {round}");
        }
    }

    #[test]
    fn a_crlf_split_between_cr_and_lf_is_still_one_line() {
        let mut parser = SltParser::new();
        parser.feed(b"Path = win.txt\r");
        parser.feed(b"\nSize = 3\r\n\r\n");
        parser.finish();

        let entries = parser.take_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "win.txt");
        assert_eq!(entries[0].size, 3);
    }

    #[test]
    fn lone_carriage_returns_are_treated_as_a_redraw() {
        // A progress line redrawn in place leaves its text before the CR;
        // only what follows the last CR belongs to the field line.
        let data = "  50% 1%\rPath = redraw.txt\nSize = 1\n\n";
        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].name, "redraw.txt");
    }

    #[test]
    fn invalid_utf8_in_a_name_is_replaced_not_rejected() {
        let mut data = b"Path = bad".to_vec();
        data.push(0xff);
        data.extend_from_slice(b"name.txt\nSize = 1\nPacked Size = 2\n\n");

        let entries = SltParser::parse(&data);
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0].path.contains('\u{fffd}'),
            "expected a replacement character, got {:?}",
            entries[0].path
        );
    }

    #[test]
    fn control_bytes_in_a_name_are_removed() {
        let data = b"Path = a\x00b\x01.txt\nSize = 1\nPacked Size = 2\n\n";
        let entries = SltParser::parse(data);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "ab.txt");
    }

    #[test]
    fn an_enormous_path_is_kept_whole() {
        let long = "a".repeat(1024 * 1024);
        let data = format!("Path = {long}\nSize = 1\nPacked Size = 2\n\n");
        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path.len(), long.len());
        assert_eq!(entries[0].name.len(), long.len());
    }

    #[test]
    fn malformed_numbers_fall_back_to_zero() {
        let block = concat!(
            "Path = odd.bin\n",
            "Size = -1\n",
            "Packed Size = 99999999999999999999999999999999\n",
            "Block = not-a-number\n",
        );

        let entry = SltParser::parse_block(block);
        assert_eq!(entry.size, 0);
        assert_eq!(entry.packed_size, 0);
        assert_eq!(entry.block, 0);
        assert!(entry.packed_known);
    }

    #[test]
    fn a_repeated_key_keeps_the_last_value() {
        let block = "Path = first.txt\nPath = second.txt\nSize = 1\n";
        let entry = SltParser::parse_block(block);
        assert_eq!(entry.path, "second.txt");
    }

    #[test]
    fn the_totals_block_is_dropped() {
        let data = concat!(
            "Physical Size = 4096\n",
            "Headers Size = 128\n",
            "\n",
            "Path = real.txt\n",
            "Size = 1\n",
            "Packed Size = 2\n",
            "\n",
        );
        let entries = SltParser::parse(data.as_bytes());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "real.txt");
    }

    #[test]
    fn finishing_twice_does_not_duplicate_the_last_entry() {
        let mut parser = SltParser::new();
        parser.feed(b"Path = last.txt\nSize = 1\nPacked Size = 2");
        parser.finish();
        parser.finish();

        let entries = parser.take_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "last.txt");
        assert_eq!(parser.entry_count(), 1);
    }

    #[test]
    fn taking_entries_drains_them_and_keeps_the_lifetime_count() {
        let mut parser = SltParser::new();
        parser.feed(b"Path = one.txt\nSize = 1\nPacked Size = 2\n\n");
        assert_eq!(parser.take_entries().len(), 1);
        assert!(parser.take_entries().is_empty());

        parser.feed(b"Path = two.txt\nSize = 1\nPacked Size = 2\n\n");
        parser.finish();
        assert_eq!(parser.take_entries().len(), 1);
        assert_eq!(parser.entry_count(), 2);
    }
}
