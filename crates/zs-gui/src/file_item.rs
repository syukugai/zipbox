//! The row shown in a file list.
//!
//! A GTK list store holds GObjects, so the plain data of a listing is
//! wrapped in one.  The fields are plain cells with accessor methods:
//! the list view only needs to read them while filling its labels.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering as AtomicOrdering};

use gtk4::glib;
use gtk4::subclass::prelude::*;

/// How much of a timestamp the list shows (View ▸ the date submenu):
/// 0 = day, 1 = minute, 2 = second, 3 = 100 ns (NTFS), 4 = nanoseconds.
static TIMESTAMP_LEVEL: AtomicU8 = AtomicU8::new(1);
/// True shows the timestamp as UTC instead of local time.
static TIMESTAMP_UTC: AtomicBool = AtomicBool::new(false);

pub fn set_timestamp_level(level: u8) {
    TIMESTAMP_LEVEL.store(level.min(4), AtomicOrdering::Relaxed);
}

pub fn timestamp_level() -> u8 {
    TIMESTAMP_LEVEL.load(AtomicOrdering::Relaxed)
}

pub fn set_timestamp_utc(utc: bool) {
    TIMESTAMP_UTC.store(utc, AtomicOrdering::Relaxed);
}

pub fn timestamp_utc() -> bool {
    TIMESTAMP_UTC.load(AtomicOrdering::Relaxed)
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FileItem {
        pub name: RefCell<String>,
        pub full_path: RefCell<String>,
        pub size: RefCell<u64>,
        pub kind: RefCell<String>,
        /// Nanoseconds since the Unix epoch; 0 when unknown.
        pub modified_raw: RefCell<i64>,
        pub extension: RefCell<String>,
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
        modified_raw: i64,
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
            imp.modified_raw.replace(modified_raw);
            imp.extension.replace(extension_of(name));
            imp.is_dir.replace(is_dir);
            imp.is_parent.replace(is_parent);
        }
        item
    }

    /// The ".." row that leaves the current folder.
    pub fn parent_row() -> Self {
        FileItem::new("..", "", 0, &crate::i18n::t("Folder"), 0, true, true)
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

    /// The timestamp in the precision the user picked.
    pub fn modified(&self) -> String {
        format_timestamp(*self.imp().modified_raw.borrow())
    }

    pub fn modified_raw(&self) -> i64 {
        *self.imp().modified_raw.borrow()
    }

    pub fn extension(&self) -> String {
        self.imp().extension.borrow().clone()
    }

    pub fn is_dir(&self) -> bool {
        *self.imp().is_dir.borrow()
    }

    pub fn is_parent(&self) -> bool {
        *self.imp().is_parent.borrow()
    }
}

/// The lower-case extension without the dot, empty when there is none.
pub fn extension_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.contains('/') => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The icon of a row: what the file manager shows next to the name.
/// The names are the freedesktop icon names, so the theme picks the
/// pictures; the fallback is the generic document.  The ".." row is not
/// a real folder, so it has no icon at all.
pub fn icon_name(name: &str, is_dir: bool, is_parent: bool) -> Option<&'static str> {
    if is_parent {
        // The ".." row is a folder too; the name already says where it
        // goes, and a real folder icon looks better than the empty cell
        // the row used to have.
        return Some("folder");
    }
    if is_dir {
        return Some("folder");
    }
    Some(match extension_of(name).as_str() {
        "7z" | "zip" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" | "wim"
        | "001" | "zst" => "package-x-generic",
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "ico" => "image-x-generic",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "opus" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" => "video-x-generic",
        "pdf" => "application-pdf",
        "html" | "htm" => "text-html",
        "sh" | "py" | "rs" | "c" | "h" | "cpp" | "js" | "ts" | "go" | "java" | "rb" => {
            "text-x-script"
        }
        _ => "text-x-generic",
    })
}

/// Formats nanoseconds since the epoch in the picked precision.
pub fn format_timestamp(nanos: i64) -> String {
    format_at_level(nanos, timestamp_level(), timestamp_utc())
}

/// Formats nanoseconds since the epoch at one precision (0 = day,
/// 1 = minute, 2 = second, 3 = 100 ns, 4 = nanoseconds).
pub fn format_at_level(nanos: i64, level: u8, utc: bool) -> String {
    if nanos == 0 {
        return String::new();
    }
    let level = level.min(4);
    let (year, month, day, hour, minute, second, fraction) = decompose(nanos, utc);
    let date = format!("{year:04}-{month:02}-{day:02}");
    match level {
        0 => date,
        1 => format!("{date} {hour:02}:{minute:02}"),
        2 => format!("{date} {hour:02}:{minute:02}:{second:02}"),
        // NTFS stores 100 ns units; the last level shows nanoseconds.
        3 => format!(
            "{date} {hour:02}:{minute:02}:{second:02}.{:07}",
            fraction / 100
        ),
        _ => format!("{date} {hour:02}:{minute:02}:{second:02}.{fraction:09}"),
    }
}

/// The calendar fields of a timestamp; the fraction of the second is in
/// nanoseconds.
fn decompose(nanos: i64, utc: bool) -> (i64, u32, u32, u32, u32, u32, u32) {
    // The shift is applied before the division so that negative times
    // (before 1970) round the way a calendar expects.
    let seconds = nanos.div_euclid(1_000_000_000);
    let fraction = nanos.rem_euclid(1_000_000_000) as u32;
    let offset = if utc {
        0
    } else {
        local_offset_seconds(seconds)
    };
    let local = seconds + offset;

    let days = local.div_euclid(86_400);
    let time_of_day = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = (time_of_day / 3_600) as u32;
    let minute = ((time_of_day % 3_600) / 60) as u32;
    let second = (time_of_day % 60) as u32;
    (year, month, day, hour, minute, second, fraction)
}

/// The local time offset east of UTC, in seconds.  The platform zone is
/// read through `TZ`; when it is absent UTC is shown.
fn local_offset_seconds(_seconds: i64) -> i64 {
    use std::sync::OnceLock;

    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        // `date` knows the zone database; asking it once keeps this
        // module free of C time bindings.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let Ok(output) = std::process::Command::new("date").arg("+%z").output() else {
            return 0;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.trim();
        let (sign, rest) = match text.as_bytes().first() {
            Some(b'+') => (1i64, &text[1..]),
            Some(b'-') => (-1, &text[1..]),
            _ => return 0,
        };
        let hours: i64 = rest.get(..2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let minutes: i64 = rest.get(2..4).and_then(|s| s.parse().ok()).unwrap_or(0);
        let _ = now;
        sign * (hours * 3600 + minutes * 60)
    })
}

/// Days since 1970-01-01 to (year, month, day), civil calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Natural order: digit runs compare as numbers, everything else by
/// code point.  7-Zip 26.00 compares names this way and always falls
/// back to the name as the tie-breaker of every sort.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(l), Some(r)) => {
                if l.is_ascii_digit() && r.is_ascii_digit() {
                    // Compare the runs as numbers, skipping leading
                    // zeros; a longer run of digits is a larger number.
                    let l_start = left.clone().take_while(|c| *c == '0').count();
                    let r_start = right.clone().take_while(|c| *c == '0').count();
                    let l_len = left.clone().take_while(|c| c.is_ascii_digit()).count();
                    let r_len = right.clone().take_while(|c| c.is_ascii_digit()).count();
                    let l_significant = l_len - l_start;
                    let r_significant = r_len - r_start;
                    if l_significant != r_significant {
                        return l_significant.cmp(&r_significant);
                    }
                    for _ in 0..l_start {
                        left.next();
                    }
                    for _ in 0..r_start {
                        right.next();
                    }
                    for _ in 0..l_significant {
                        let (l, r) = (left.next().unwrap(), right.next().unwrap());
                        if l != r {
                            return l.cmp(&r);
                        }
                    }
                } else {
                    left.next();
                    right.next();
                    if l != r {
                        return l.cmp(&r);
                    }
                }
            }
        }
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

/// Formats a rate the way the progress window shows it: `"12.34 MB/s"`.
pub fn format_speed(bytes_per_second: f64) -> String {
    if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
        return String::new();
    }
    format!("{}/s", format_size(bytes_per_second.round() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_compares_numbers_as_numbers() {
        use std::cmp::Ordering::*;
        assert_eq!(natural_cmp("file2.txt", "file10.txt"), Less);
        assert_eq!(natural_cmp("file10.txt", "file2.txt"), Greater);
        assert_eq!(natural_cmp("file007.txt", "file7.txt"), Equal);
        assert_eq!(natural_cmp("a", "a"), Equal);
        assert_eq!(natural_cmp("a1b", "a1c"), Less);
        assert_eq!(natural_cmp("x9", "x10"), Less);
    }

    #[test]
    fn the_parent_row_gets_a_folder_icon() {
        assert_eq!(icon_name("..", true, true), Some("folder"));
        assert_eq!(icon_name("folder", true, false), Some("folder"));
        assert_eq!(
            icon_name("photo.png", false, false),
            Some("image-x-generic")
        );
    }

    #[test]
    fn extension_is_the_lower_case_suffix() {
        assert_eq!(extension_of("photo.JPEG"), "jpeg");
        assert_eq!(extension_of("plain"), "");
        assert_eq!(extension_of(".hidden"), "");
    }

    #[test]
    fn timestamps_follow_the_picked_precision() {
        set_timestamp_utc(true);
        // 2026-11-02 10:45:30.5 UTC in nanoseconds.
        let nanos = 1_793_616_330_500_000_000i64;
        set_timestamp_level(0);
        assert_eq!(format_timestamp(nanos), "2026-11-02");
        set_timestamp_level(1);
        assert_eq!(format_timestamp(nanos), "2026-11-02 10:45");
        set_timestamp_level(2);
        assert_eq!(format_timestamp(nanos), "2026-11-02 10:45:30");
        set_timestamp_level(3);
        assert_eq!(format_timestamp(nanos), "2026-11-02 10:45:30.5000000");
        set_timestamp_level(4);
        assert_eq!(format_timestamp(nanos), "2026-11-02 10:45:30.500000000");
        set_timestamp_level(1);
    }

    #[test]
    fn speed_uses_the_same_units_and_adds_the_second() {
        assert_eq!(format_speed(0.0), "");
        assert_eq!(format_speed(-1.0), "");
        assert_eq!(format_speed(f64::NAN), "");
        assert_eq!(format_speed(1536.0), "1.50 KB/s");
        assert_eq!(format_speed(5.0 * 1024.0 * 1024.0), "5.00 MB/s");
        assert_eq!(format_speed(1024.0 * 1024.0 * 1024.0), "1.00 GB/s");
    }

    #[test]
    fn sizes_use_the_7zip_units() {
        assert_eq!(format_size(123), "123 bytes");
        assert_eq!(format_size(1024), "1.00 KB");
    }
}
