//! Parsing 7-Zip's console output.
//!
//! Two things make this fiddly:
//!
//! * `-bsp1` writes the progress **without a newline**.  Each update erases
//!   the previous text with backspaces and redraws in place, so the parser
//!   has to apply those control characters as it reads.
//! * File names are arbitrary unicode, and a chunk boundary can land in the
//!   middle of a multi-byte character.

/// A progress update or a completed log line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A finished line that is not progress (errors, summaries).
    Log(String),
    /// The percentage or the current file changed.
    Progress(Progress),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// 0..100, or -1 when the line had no percentage.
    pub percent: i32,
    /// The file being processed, without the `+`/`-` marker.
    pub file: String,
}

/// Turns the console stream into [`Event`]s.
///
/// ```
/// use zs_engine::progress::{ProgressParser, Event};
///
/// let mut parser = ProgressParser::new();
/// let events = parser.feed(b"  8% 1 - a/b.txt");
/// assert!(matches!(events[0], Event::Progress(_)));
/// ```
#[derive(Debug, Default)]
pub struct ProgressParser {
    buffer: Vec<u8>,
    last_percent: i32,
    last_file: String,
}

impl ProgressParser {
    pub fn new() -> Self {
        Self {
            buffer: Vec::new(),
            last_percent: -1,
            last_file: String::new(),
        }
    }

    /// Feed any chunk of the stream; the chunking is free.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<Event> {
        let mut events = Vec::new();

        for &byte in chunk {
            match byte {
                b'\n' => {
                    let line = self.take_line();
                    if line.is_empty() {
                        continue;
                    }
                    match parse_progress(&line) {
                        Some(progress) => {
                            if self.is_new(&progress) {
                                self.remember(&progress);
                                events.push(Event::Progress(progress));
                            }
                        }
                        None => events.push(Event::Log(line)),
                    }
                }
                b'\r' => {
                    // Carriage return restarts the line in place.
                    self.buffer.clear();
                }
                0x08 => {
                    // Backspace erases the previous glyph.  A multi-byte
                    // character is one glyph, so its bytes all go.
                    pop_char(&mut self.buffer);
                }
                b if is_control(b) => {
                    // Other control noise is dropped.
                }
                b => self.buffer.push(b),
            }
        }

        // A redraw that never reaches a newline still reports progress:
        // 7-Zip does not terminate those lines at all.  Nothing is reported
        // while a multi-byte name is still arriving.
        if let Some(progress) = self.current_line().and_then(|line| parse_progress(&line)) {
            if self.is_new(&progress) {
                self.remember(&progress);
                events.push(Event::Progress(progress));
            }
        }

        events
    }

    /// Flush what is left; the last line of a listing has no newline.
    pub fn finish(&mut self) -> Vec<Event> {
        let line = self.take_line();
        if line.is_empty() {
            return Vec::new();
        }
        match parse_progress(&line) {
            Some(progress) => {
                if self.is_new(&progress) {
                    self.remember(&progress);
                    vec![Event::Progress(progress)]
                } else {
                    Vec::new()
                }
            }
            None => vec![Event::Log(line)],
        }
    }

    /// The line so far, or `None` while a multi-byte character is still
    /// being received: turning half a character into U+FFFD would report a
    /// corrupted file name.
    fn current_line(&self) -> Option<String> {
        match std::str::from_utf8(&self.buffer) {
            Ok(text) => Some(text.trim().to_string()),
            Err(error) if error.error_len().is_none() => None,
            Err(error) => {
                // Invalid bytes somewhere else: keep what is readable.
                let valid = &self.buffer[..error.valid_up_to()];
                Some(String::from_utf8_lossy(valid).trim().to_string())
            }
        }
    }

    fn take_line(&mut self) -> String {
        // At a line end the buffer is complete; a truncated stream falls
        // back to lossy conversion rather than losing the text.
        let line = self
            .current_line()
            .unwrap_or_else(|| normalize(&self.buffer));
        self.buffer.clear();
        line
    }

    fn is_new(&self, progress: &Progress) -> bool {
        progress.percent != self.last_percent || progress.file != self.last_file
    }

    fn remember(&mut self, progress: &Progress) {
        self.last_percent = progress.percent;
        self.last_file = progress.file.clone();
    }
}

/// Applies the backspace / carriage-return rewriting to a raw line and
/// trims it.  Exposed for tests.
pub fn sanitize_line(raw: &[u8]) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(raw.len());
    for &byte in raw {
        match byte {
            0x08 => pop_char(&mut out),
            b'\r' => out.clear(),
            b if is_control(b) => {}
            b => out.push(b),
        }
    }
    normalize(&out)
}

/// `"  35%  12 + folder\\file.txt"` while adding,
/// `"  35%   3 - folder\\file.txt"` while extracting,
/// `"  16% - 55912.mp4"` on 7-Zip 26.x, which dropped the counter.
///
/// The layout is `<percent>% [counter] [+-] <name>`; the counter and the
/// marker are not part of the name.
fn parse_progress(line: &str) -> Option<Progress> {
    let trimmed = line.trim_start();
    let percent_end = trimmed.find('%')?;
    let percent: i32 = trimmed[..percent_end].trim().parse().ok()?;
    if !(0..=100).contains(&percent) {
        return None;
    }

    // The counter before the name is optional: older builds printed one
    // ("8% 1 - name"), 7-Zip 26.x goes straight to the marker.  A first
    // word that is not a number is part of the name.
    let rest = trimmed[percent_end + 1..].trim_start();
    let mut name = rest;
    if let Some(counter_end) = rest.find(char::is_whitespace) {
        if rest[..counter_end].parse::<u64>().is_ok() {
            name = rest[counter_end..].trim_start();
        }
    }

    // Optional +/- marker between the counter and the name.
    if let Some(stripped) = name.strip_prefix('+') {
        name = stripped.trim_start();
    } else if let Some(stripped) = name.strip_prefix('-') {
        name = stripped.trim_start();
    }

    // 7-Zip always prints a name.  Requiring one keeps a chunk boundary in
    // the middle of the line from producing a half-parsed update with an
    // empty name - the next chunk fills it in and reports the real one.
    let name = name.trim();
    if name.is_empty() {
        return None;
    }

    Some(Progress {
        percent,
        file: name.to_string(),
    })
}

fn normalize(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn is_control(byte: u8) -> bool {
    byte < 0x20 && byte != b'\n' || byte == 0x7f
}

/// Removes the last character (not the last byte) so that a backspace over
/// a multi-byte name erases the whole glyph.
fn pop_char(buffer: &mut Vec<u8>) {
    let Some(&last) = buffer.last() else {
        return;
    };
    buffer.pop();
    if last & 0b1100_0000 != 0b1000_0000 {
        return; // ASCII or a lead byte: one byte was the glyph
    }
    // Continuation bytes: walk back and drop the lead byte as well.
    while let Some(&byte) = buffer.last() {
        buffer.pop();
        if byte & 0b1100_0000 != 0b1000_0000 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events_of(chunks: &[&[u8]]) -> Vec<Event> {
        let mut parser = ProgressParser::new();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(parser.feed(chunk));
        }
        events.extend(parser.finish());
        events
    }

    #[test]
    fn sanitize_backspace_erases_previous_glyph() {
        // "0M Scan" + four backspaces leaves "0M".
        let raw = b"0M Scan\x08\x08\x08\x08";
        assert_eq!(sanitize_line(raw), "0M");

        // "0%" + two backspaces wipes the line entirely.
        let raw = b"0%\x08\x081 file, 254 bytes";
        assert_eq!(sanitize_line(raw), "1 file, 254 bytes");
    }

    #[test]
    fn sanitize_carriage_return_restarts_the_line() {
        assert_eq!(sanitize_line(b"old text\rnew text"), "new text");
    }

    #[test]
    fn sanitize_backspace_never_underflows() {
        assert_eq!(sanitize_line(b"\x08\x08ERROR: boom"), "ERROR: boom");
    }

    #[test]
    fn sanitize_drops_other_control_bytes() {
        assert_eq!(sanitize_line(b"a\tb\x01c"), "abc");
    }

    #[test]
    fn sanitize_keeps_unicode() {
        let raw = "解压 中文 文件.txt".as_bytes();
        assert_eq!(sanitize_line(raw), "解压 中文 文件.txt");
    }

    #[test]
    fn backspace_over_multibyte_erases_the_glyph() {
        // One backspace removes the whole character "文".
        let mut raw = "中文".as_bytes().to_vec();
        raw.push(0x08);
        assert_eq!(sanitize_line(&raw), "中");
    }

    #[test]
    fn streamed_progress_is_reported() {
        // 7-Zip redraws without a newline: every update first erases the
        // previous text with backspaces, then writes the new text.
        let first = "  8% 1 - a/b.txt";
        let erase = |text: &str| {
            let mut out = vec![0x08; text.len()];
            out.extend(std::iter::repeat_n(b' ', text.len()));
            out.extend(std::iter::repeat_n(0x08, text.len()));
            out
        };

        let mut parser = ProgressParser::new();
        let mut all = parser.feed(b"Extracting archive: x.7z\n");
        all.extend(parser.feed(first.as_bytes()));
        all.extend(parser.feed(&erase(first)));
        all.extend(parser.feed(" 45% 2 - a/c.txt".as_bytes()));
        all.extend(parser.feed(&erase(" 45% 2 - a/c.txt")));
        all.extend(parser.feed(b"100% 2 - a/c.txt\n"));
        all.extend(parser.finish());

        let progress: Vec<&Progress> = all
            .iter()
            .filter_map(|e| match e {
                Event::Progress(p) => Some(p),
                _ => None,
            })
            .collect();

        assert_eq!(progress.len(), 3);
        assert_eq!(progress[0].percent, 8);
        assert_eq!(progress[0].file, "a/b.txt");
        assert_eq!(progress[1].percent, 45);
        assert_eq!(progress[1].file, "a/c.txt");
        assert_eq!(progress[2].percent, 100);
    }

    #[test]
    fn compressing_marker_is_stripped_from_the_name() {
        let events = events_of(&[b"  5% 2 + dir/file.bin"]);
        match &events[0] {
            Event::Progress(p) => {
                assert_eq!(p.percent, 5);
                assert_eq!(p.file, "dir/file.bin");
            }
            other => panic!("expected progress, got {other:?}"),
        }
    }

    #[test]
    fn progress_without_the_counter_is_parsed() {
        // 7-Zip 26.x dropped the counter: "16% - name" where older
        // builds printed "8% 1 - name".  Both must report progress.
        let events = events_of(&[b"  8% 1 - a/b.txt"]);
        match &events[0] {
            Event::Progress(p) => {
                assert_eq!(p.percent, 8);
                assert_eq!(p.file, "a/b.txt");
            }
            other => panic!("expected progress, got {other:?}"),
        }
        let events = events_of(&[b"  16% - 55912.mp4"]);
        match &events[0] {
            Event::Progress(p) => {
                assert_eq!(p.percent, 16);
                assert_eq!(p.file, "55912.mp4");
            }
            other => panic!("expected progress, got {other:?}"),
        }
    }

    #[test]
    fn progress_without_counter_survives_the_redraw() {
        // The real stream of 7-Zip 26.x: one line, repainted in place
        // with backspaces, never ended by a newline.
        let raw = b"  0%\x08\x08\x08\x08    \x08\x08\x08\x08 16% - 55912.mp4";
        let events = events_of(&[raw]);
        match &events[0] {
            Event::Progress(p) => {
                assert_eq!(p.percent, 16);
                assert_eq!(p.file, "55912.mp4");
            }
            other => panic!("expected progress, got {other:?}"),
        }
    }

    #[test]
    fn unchanged_progress_is_not_reported_twice() {
        // Two identical redraws on separate lines report only once.
        let events = events_of(&[b"  5% 1 - a.txt\n", b"  5% 1 - a.txt\n"]);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn plain_lines_become_log_events() {
        let events = events_of(&[b"Everything is Ok\n", b"ERROR: boom\n"]);
        assert_eq!(
            events,
            vec![
                Event::Log("Everything is Ok".to_string()),
                Event::Log("ERROR: boom".to_string()),
            ]
        );
    }

    #[test]
    fn utf8_split_across_chunks_does_not_corrupt_the_name() {
        let line = "  5% 1 - 解压/中文.txt";
        let bytes = line.as_bytes();

        for split in 0..bytes.len() {
            let mut parser = ProgressParser::new();
            let mut events = parser.feed(&bytes[..split]);
            events.extend(parser.feed(&bytes[split..]));
            events.extend(parser.finish());

            let names: Vec<&str> = events
                .iter()
                .filter_map(|e| match e {
                    Event::Progress(p) => Some(p.file.as_str()),
                    _ => None,
                })
                .collect();

            // The name grows as its bytes arrive, but it is never mangled:
            // half a character must not turn into U+FFFD.
            for name in &names {
                assert!(!name.contains('\u{fffd}'), "split {split}: {name:?}");
            }
            assert_eq!(
                names.last().copied(),
                Some("解压/中文.txt"),
                "split {split}: {names:?}"
            );
        }
    }
}
