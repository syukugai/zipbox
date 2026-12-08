//! Building the command lines handed to `7zz`.
//!
//! Kept free of process handling so the argument construction can be
//! tested on its own; every switch here mirrors the Windows 7-Zip dialog it
//! belongs to.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The four entries of the "Update mode" combo of the Add dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateMode {
    /// `a` - add new files, replace existing ones.
    #[default]
    Add,
    /// `u` - add new files and update the ones that changed.
    Update,
    /// `a -up1q1r0x1y2z1w2` - only refresh files already in the archive.
    Freshen,
    /// `a -up1q0r2x1y2z1w2` - also drop entries missing on disk.
    Synchronize,
}

/// The "Overwrite mode" combo of the Extract dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverwriteMode {
    #[default]
    Overwrite,
    Skip,
    /// Rename the file being extracted (name_1.txt).
    AutoRenameExtracting,
    /// Rename the file already on disk.
    AutoRenameExisting,
}

/// The "Path mode" combo of the Add dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathMode {
    #[default]
    Full,
    Relative,
    /// Only file names; the GUI stages the files flat to achieve this.
    NoPaths,
    /// Fully qualified paths (`-spf`).
    Absolute,
}

/// Compression options of the Add dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompressRequest {
    pub archive: PathBuf,
    /// Files and folders to store, relative to [`Self::working_dir`].
    pub items: Vec<String>,
    /// `7z`, `zip`, `tar`, `wim`, `gzip`, `bzip2`, `xz`.
    pub format: String,
    /// 0 = store .. 9 = ultra.
    pub level: u8,
    /// Empty means the format default.
    pub method: String,
    /// e.g. `64m`; only meaningful for methods with a dictionary.
    pub dictionary: String,
    /// PPMd order (2..32).
    pub word_size: String,
    /// 0 = let the engine decide.
    pub threads: u32,
    pub solid: bool,
    /// e.g. `100m`; empty = no volume split.
    pub volume_size: String,
    pub update_mode: UpdateMode,
    /// `-sdel`: remove the source files once stored.
    pub delete_after: bool,
    /// `-xr!mask`, one per entry.
    pub excludes: Vec<String>,
    pub password: String,
    /// `-mhe=on`; 7z only.
    pub encrypt_names: bool,
    pub path_mode: PathMode,
    /// `-mmemuse=`, e.g. `2g`.
    pub memory_limit: String,
    /// Extra switches, passed through verbatim.
    pub extra: Vec<String>,
    /// Adding to an existing archive: keep its format and volume layout.
    pub append: bool,
    /// Run 7-Zip with this as its current directory, so relative item
    /// names resolve against it.
    pub working_dir: Option<PathBuf>,
    /// `-w`: where 7-Zip keeps the temporary files of an update.  A single
    /// space means the system temporary directory.
    pub work_dir: Option<PathBuf>,
}

/// Options of the Extract dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractRequest {
    pub archive: PathBuf,
    /// Entries to extract; empty = everything.
    pub items: Vec<String>,
    pub output_dir: PathBuf,
    pub overwrite: OverwriteMode,
    /// `x` (true) keeps the folder structure, `e` (false) flattens it.
    pub restore_paths: bool,
    /// The Path mode of the Extract dialog: `Absolute` asks `-spf`,
    /// `Relative` pins `-spf-`, `NoPaths` flattens like `restore_paths`.
    pub path_mode: PathMode,
    /// `-spe`: drop the root folder when it duplicates the output folder.
    pub eliminate_root_duplication: bool,
    /// `-ir!mask`, one per entry.
    pub include_mask: Vec<String>,
    pub password: String,
    pub working_dir: Option<PathBuf>,
    pub work_dir: Option<PathBuf>,
}

/// Listing the contents of an archive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListRequest {
    pub archive: PathBuf,
    /// Entries to list; empty = everything.
    pub items: Vec<String>,
    /// Needed for an encrypted header, which 7-Zip cannot read without it.
    pub password: String,
    pub working_dir: Option<PathBuf>,
    pub work_dir: Option<PathBuf>,
}

impl ListRequest {
    pub fn new(archive: impl Into<PathBuf>) -> Self {
        ListRequest {
            archive: archive.into(),
            ..ListRequest::default()
        }
    }

    pub fn build_args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["l".into(), "-slt".into(), "-ba".into()];
        if !self.password.is_empty() {
            args.push(format!("-p{}", self.password).into());
        }
        push_common_tail(&mut args, &self.work_dir, &self.archive);
        for item in &self.items {
            args.push(item.into());
        }
        args
    }
}

/// A test / delete / rename run: the archive plus the items it applies to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimpleRequest {
    pub archive: PathBuf,
    pub items: Vec<String>,
    /// `rn` only: the new names, paired with [`Self::items`].
    pub renames: Vec<String>,
    pub password: String,
    pub working_dir: Option<PathBuf>,
    /// `-w`: where 7-Zip keeps the temporary files of an update.
    pub work_dir: Option<PathBuf>,
}

impl CompressRequest {
    pub fn new(archive: impl Into<PathBuf>) -> Self {
        CompressRequest {
            archive: archive.into(),
            format: "7z".to_string(),
            level: 5,
            solid: true,
            ..CompressRequest::default()
        }
    }

    /// The command line after the program name.
    pub fn build_args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();

        // Windows 7-Zip maps "Update mode" onto the command plus -u.
        match self.update_mode {
            UpdateMode::Add => args.push("a".into()),
            UpdateMode::Update => args.push("u".into()),
            UpdateMode::Freshen => {
                args.push("a".into());
                args.push("-up1q1r0x1y2z1w2".into());
            }
            UpdateMode::Synchronize => {
                args.push("a".into());
                args.push("-up1q0r2x1y2z1w2".into());
            }
        }

        // Adding to an existing archive keeps its format, solid mode and
        // volume layout.
        if !self.append {
            args.push(format!("-t{}", self.format).into());
            if self.format == "7z" {
                args.push(if self.solid { "-ms=on" } else { "-ms=off" }.into());
            }
            if !self.volume_size.is_empty() {
                args.push(format!("-v{}", self.volume_size).into());
            }
        }

        args.push(format!("-mx={}", self.level.clamp(0, 9)).into());

        // PPMd only takes its parameters inline; a standalone -md or -mw
        // makes 7-Zip fail with E_INVALIDARG.
        if self.method.eq_ignore_ascii_case("ppmd") {
            let mut spec = String::from("PPMd");
            if !self.dictionary.is_empty() {
                spec.push_str(":mem=");
                spec.push_str(self.dictionary.trim());
            }
            if !self.word_size.is_empty() {
                spec.push_str(":o=");
                spec.push_str(self.word_size.trim());
            }
            args.push(format!("-mm={spec}").into());
        } else {
            if !self.method.is_empty() {
                args.push(format!("-mm={}", self.method).into());
            }
            // -md is rejected by methods without a dictionary.
            if !self.dictionary.is_empty() && method_has_dictionary(&self.method) {
                args.push(format!("-md={}", self.dictionary).into());
            }
        }

        if self.threads > 0 {
            args.push(format!("-mmt={}", self.threads).into());
        }
        if !self.memory_limit.is_empty() {
            args.push(format!("-mmemuse={}", self.memory_limit.trim()).into());
        }
        if self.path_mode == PathMode::Absolute {
            args.push("-spf".into());
        }
        if self.delete_after {
            args.push("-sdel".into());
        }
        if !self.password.is_empty() {
            args.push(format!("-p{}", self.password).into());
            if self.encrypt_names && self.format == "7z" {
                args.push("-mhe=on".into());
            }
        }
        for mask in &self.excludes {
            if !mask.trim().is_empty() {
                args.push(format!("-xr!{}", mask.trim()).into());
            }
        }

        for extra in &self.extra {
            for token in extra.split_whitespace() {
                args.push(token.into());
            }
        }
        push_common_tail(&mut args, &self.work_dir, &self.archive);

        for item in &self.items {
            args.push(item.into());
        }
        args
    }
}

impl ExtractRequest {
    pub fn new(archive: impl Into<PathBuf>, output_dir: impl Into<PathBuf>) -> Self {
        ExtractRequest {
            archive: archive.into(),
            output_dir: output_dir.into(),
            restore_paths: true,
            ..ExtractRequest::default()
        }
    }

    pub fn build_args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        let flat = !self.restore_paths || self.path_mode == PathMode::NoPaths;
        args.push(if flat { "e" } else { "x" }.into());
        args.push(format!("-o{}", self.output_dir.display()).into());

        let ao = match self.overwrite {
            OverwriteMode::Overwrite => "a",
            OverwriteMode::Skip => "s",
            // -aou renames the file being extracted, -aot the file that
            // is already there.
            OverwriteMode::AutoRenameExtracting => "u",
            OverwriteMode::AutoRenameExisting => "t",
        };
        args.push(format!("-ao{ao}").into());

        match self.path_mode {
            PathMode::Absolute => args.push("-spf".into()),
            PathMode::Relative => args.push("-spf-".into()),
            _ => {}
        }

        if self.eliminate_root_duplication {
            args.push("-spe".into());
        }
        if !self.password.is_empty() {
            args.push(format!("-p{}", self.password).into());
        }
        for mask in &self.include_mask {
            if !mask.trim().is_empty() {
                args.push(format!("-ir!{}", mask.trim()).into());
            }
        }

        push_common_tail(&mut args, &self.work_dir, &self.archive);
        for item in &self.items {
            args.push(item.into());
        }
        args
    }
}

impl SimpleRequest {
    /// `t` - verify the archive.
    pub fn test_args(&self) -> Vec<OsString> {
        self.simple_args("t", false)
    }

    /// `d` - remove entries.
    pub fn delete_args(&self) -> Vec<OsString> {
        self.simple_args("d", true)
    }

    /// `rn` - rename entries; `items` and `renames` are paired.
    pub fn rename_args(&self) -> Vec<OsString> {
        self.simple_args("rn", false)
    }

    /// `u` - update the named entries from the working directory.
    pub fn update_args(&self) -> Vec<OsString> {
        self.simple_args("u", true)
    }

    fn simple_args(&self, command: &str, with_items: bool) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![command.into()];
        if !self.password.is_empty() {
            args.push(format!("-p{}", self.password).into());
        }
        push_common_tail(&mut args, &self.work_dir, &self.archive);

        if command == "rn" {
            for (old, new) in self.items.iter().zip(self.renames.iter()) {
                args.push(old.into());
                args.push(new.into());
            }
        } else if with_items {
            for item in &self.items {
                args.push(item.into());
            }
        }
        args
    }
}

/// Switches that every command shares: working directory, the quiet
/// stream layout, and `--` so a file called `-x` is not read as a switch.
fn push_common_tail(args: &mut Vec<OsString>, working_dir: &Option<PathBuf>, archive: &Path) {
    if let Some(dir) = working_dir {
        // A single space means "system temporary directory": 7-Zip reads
        // an empty -w path that way.
        if dir.as_os_str() == " " {
            args.push("-w".into());
        } else {
            args.push(format!("-w{}", dir.display()).into());
        }
    }
    args.push("-y".into());
    args.push("-bsp1".into()); // progress to stdout
    args.push("-bso1".into()); // status to stdout
    args.push("-bse2".into()); // errors to stderr, where callers read them
    args.push("--".into());
    args.push(archive.as_os_str().to_os_string());
}

/// Only methods with a dictionary accept `-md`.
fn method_has_dictionary(method: &str) -> bool {
    let upper = method.trim().to_ascii_uppercase();
    if upper.is_empty() {
        // Empty means "the format default"; the caller sets the
        // dictionary only for formats whose default has one.
        return true;
    }
    matches!(upper.as_str(), "LZMA" | "LZMA2" | "BZIP2")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(args: &[OsString]) -> String {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn compress_defaults_match_the_seven_zip_dialog() {
        let request = CompressRequest::new("out.7z");
        let line = rendered(&request.build_args());
        assert!(line.starts_with("a "), "{line}");
        assert!(line.contains(" -t7z "), "{line}");
        assert!(line.contains(" -mx=5 "), "{line}");
        assert!(line.contains(" -ms=on "), "{line}");
        assert!(line.contains(" -y -bsp1 -bso1 -bse2 -- out.7z"), "{line}");
    }

    #[test]
    fn update_modes_map_to_the_documented_switches() {
        let mut request = CompressRequest::new("out.7z");

        request.update_mode = UpdateMode::Update;
        assert!(rendered(&request.build_args()).starts_with("u "));

        request.update_mode = UpdateMode::Freshen;
        let line = rendered(&request.build_args());
        assert!(line.starts_with("a "), "{line}");
        assert!(line.contains(" -up1q1r0x1y2z1w2 "), "{line}");

        request.update_mode = UpdateMode::Synchronize;
        let line = rendered(&request.build_args());
        assert!(line.contains(" -up1q0r2x1y2z1w2 "), "{line}");
    }

    #[test]
    fn ppmd_takes_its_parameters_inline() {
        let mut request = CompressRequest::new("out.7z");
        request.method = "PPMd".to_string();
        request.dictionary = "16m".to_string();
        request.word_size = "6".to_string();

        let line = rendered(&request.build_args());
        assert!(line.contains(" -mm=PPMd:mem=16m:o=6 "), "{line}");
        assert!(!line.contains(" -md="), "{line}");
        assert!(!line.contains(" -mw="), "{line}");
    }

    #[test]
    fn dictionary_is_only_passed_to_methods_that_have_one() {
        let mut request = CompressRequest::new("out.zip");
        request.format = "zip".to_string();
        request.method = "Deflate".to_string();
        request.dictionary = "16m".to_string();
        assert!(!rendered(&request.build_args()).contains(" -md="));

        request.method = "LZMA".to_string();
        assert!(rendered(&request.build_args()).contains(" -md=16m "));
    }

    #[test]
    fn empty_method_still_gets_the_dictionary() {
        // "no method" means the format default (LZMA2 for 7z), which has a
        // dictionary.
        let mut request = CompressRequest::new("out.7z");
        request.dictionary = "8m".to_string();
        assert!(rendered(&request.build_args()).contains(" -md=8m "));
    }

    #[test]
    fn appending_skips_the_format_and_volume_switches() {
        let mut request = CompressRequest::new("out.7z");
        request.append = true;
        request.volume_size = "100m".to_string();
        request.solid = false;

        let line = rendered(&request.build_args());
        assert!(!line.contains(" -t"), "{line}");
        assert!(!line.contains(" -ms="), "{line}");
        assert!(!line.contains(" -v100m"), "{line}");
    }

    #[test]
    fn encryption_and_memory_switches_are_passed() {
        let mut request = CompressRequest::new("out.7z");
        request.password = "secret".to_string();
        request.encrypt_names = true;
        request.memory_limit = "2g".to_string();
        request.delete_after = true;
        request.path_mode = PathMode::Absolute;

        let line = rendered(&request.build_args());
        for switch in ["-psecret", "-mhe=on", "-mmemuse=2g", "-sdel", "-spf"] {
            assert!(line.contains(switch), "missing {switch} in {line}");
        }
    }

    #[test]
    fn extra_parameters_are_passed_through() {
        let mut request = CompressRequest::new("out.7z");
        request.extra = vec!["-mf=BCJ2  -mmt=2".to_string()];
        let line = rendered(&request.build_args());
        assert!(line.contains(" -mf=BCJ2 "), "{line}");
        assert!(line.contains(" -mmt=2 "), "{line}");
    }

    #[test]
    fn extract_modes_map_to_ao_switches() {
        let mut request = ExtractRequest::new("in.7z", "out");
        let line = rendered(&request.build_args());
        assert!(line.starts_with("x "), "{line}");
        assert!(line.contains(" -aoa "), "{line}");

        request.restore_paths = false;
        assert!(rendered(&request.build_args()).starts_with("e "));

        request.overwrite = OverwriteMode::Skip;
        assert!(rendered(&request.build_args()).contains(" -aos "));

        request.overwrite = OverwriteMode::AutoRenameExtracting;
        assert!(rendered(&request.build_args()).contains(" -aou "));

        request.overwrite = OverwriteMode::AutoRenameExisting;
        assert!(rendered(&request.build_args()).contains(" -aot "));
    }

    #[test]
    fn extract_spe_and_masks() {
        let mut request = ExtractRequest::new("in.7z", "out");
        request.eliminate_root_duplication = true;
        request.include_mask = vec!["*.txt".to_string()];
        request.items = vec!["docs".to_string()];

        let line = rendered(&request.build_args());
        assert!(line.contains(" -spe "), "{line}");
        assert!(line.contains(" -ir!*.txt "), "{line}");
        assert!(line.ends_with(" -- in.7z docs"), "{line}");
    }

    #[test]
    fn rename_pairs_old_and_new() {
        let request = SimpleRequest {
            archive: "in.7z".into(),
            items: vec!["a.txt".to_string(), "b.txt".to_string()],
            renames: vec!["c.txt".to_string(), "d.txt".to_string()],
            ..SimpleRequest::default()
        };

        let line = rendered(&request.rename_args());
        assert!(line.starts_with("rn "), "{line}");
        assert!(
            line.ends_with(" -- in.7z a.txt c.txt b.txt d.txt"),
            "{line}"
        );
    }

    #[test]
    fn list_uses_the_technical_format() {
        let request = ListRequest::new("in.7z");
        let line = rendered(&request.build_args());
        assert!(line.starts_with("l -slt -ba "), "{line}");
        assert!(line.ends_with(" -- in.7z"), "{line}");
    }

    #[test]
    fn list_passes_the_password_for_an_encrypted_header() {
        let mut request = ListRequest::new("in.7z");
        request.password = "secret".to_string();
        request.items = vec!["docs".to_string()];
        let line = rendered(&request.build_args());
        assert!(line.contains(" -psecret "), "{line}");
        assert!(line.ends_with(" -- in.7z docs"), "{line}");
    }

    #[test]
    fn the_archive_name_cannot_be_read_as_a_switch() {
        let request = CompressRequest::new("-weird.7z");
        let line = rendered(&request.build_args());
        assert!(line.contains(" -- -weird.7z"), "{line}");
    }

    #[test]
    fn working_dir_space_means_system_temp() {
        let mut request = CompressRequest::new("out.7z");
        request.work_dir = Some(PathBuf::from(" "));
        let line = rendered(&request.build_args());
        assert!(line.contains(" -w -y "), "{line}");

        request.work_dir = Some(PathBuf::from("/tmp/build"));
        let line = rendered(&request.build_args());
        assert!(line.contains(" -w/tmp/build "), "{line}");
    }
}
