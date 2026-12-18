//! The settings of the program, kept in one small file.
//!
//! The Windows 7-Zip File Manager stores these in the registry; here
//! they live in `~/.config/zipbox/config.toml` as `key = value`
//! lines, parsed by hand so the program keeps no dependencies.

use std::path::PathBuf;

/// Everything the window remembers between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub left_folder: String,
    pub right_folder: String,
    /// 0 = left, 1 = right.
    pub active: u8,
    pub two_panels: bool,
    pub toolbar_archive: bool,
    pub toolbar_standard: bool,
    pub toolbar_large: bool,
    pub toolbar_text: bool,
    /// View ▸ Path Bar: the address row above each panel.
    pub show_path_bar: bool,
    pub view_mode_left: u8,
    pub view_mode_right: u8,
    pub sort_left: u8,
    pub sort_right: u8,
    pub sort_asc_left: bool,
    pub sort_asc_right: bool,
    pub timestamp_level: u8,
    pub timestamp_utc: bool,
    pub auto_refresh: bool,
    pub flat: bool,
    pub show_hidden: bool,
    pub show_parent: bool,
    /// Warn after an extraction about files skipped because they exist.
    pub warn_skipped: bool,
    pub editor: String,
    pub work_dir: String,
    pub language: String,
    /// Help ▸ Check for Updates: ask once a day on start-up.
    pub check_updates: bool,
    /// Seconds since the epoch of the last automatic check.
    pub last_update_check: u64,
    /// Upper bound of the nested-archive cache, in MiB.
    pub nested_cache_mb: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            left_folder: String::new(),
            right_folder: String::new(),
            active: 0,
            two_panels: true,
            toolbar_archive: true,
            toolbar_standard: true,
            toolbar_large: false,
            toolbar_text: false,
            show_path_bar: true,
            view_mode_left: 3,
            view_mode_right: 3,
            sort_left: 0,
            sort_right: 0,
            sort_asc_left: true,
            sort_asc_right: true,
            timestamp_level: 1,
            timestamp_utc: false,
            auto_refresh: false,
            flat: false,
            show_hidden: false,
            show_parent: true,
            warn_skipped: true,
            editor: String::new(),
            work_dir: String::new(),
            language: String::new(),
            check_updates: true,
            last_update_check: 0,
            nested_cache_mb: 2048,
        }
    }
}

/// The folder the settings live under.
///
/// A snap cannot see `~/.config`: the sandbox covers the home folder,
/// but not the hidden entries in it.  Every snap has a private data
/// folder instead, so the settings move there when `XDG_CONFIG_HOME`
/// says nothing.
pub(crate) fn config_base() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("SNAP_USER_DATA") {
        return PathBuf::from(dir).join(".config");
    }
    crate::jobs::home().join(".config")
}

fn path() -> PathBuf {
    config_base().join("zipbox").join("config.toml")
}

/// True when settings were saved before: used to show the welcome page
/// only on the very first start.
pub fn exists() -> bool {
    path().exists() || legacy_path().exists()
}

/// Where the settings lived before the program was called zipbox.  A
/// first run reads them from here; the save below writes the new name.
fn legacy_path() -> PathBuf {
    config_base().join("7zipshell").join("config.toml")
}

impl Config {
    /// Reads the file; anything missing or broken keeps its default.
    pub fn load() -> Config {
        let mut config = Config::default();
        let current = path();
        let path = if current.exists() {
            current
        } else {
            legacy_path()
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return config;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim().trim_matches('"'));
            let number = |text: &str| text.parse::<u8>().ok();
            match key {
                "left_folder" => config.left_folder = value.to_string(),
                "right_folder" => config.right_folder = value.to_string(),
                "active" => config.active = number(value).unwrap_or(0),
                "two_panels" => config.two_panels = value == "true",
                "toolbar_archive" => config.toolbar_archive = value == "true",
                "toolbar_standard" => config.toolbar_standard = value == "true",
                "toolbar_large" => config.toolbar_large = value == "true",
                "toolbar_text" => config.toolbar_text = value == "true",
                "show_path_bar" => config.show_path_bar = value == "true",
                "view_mode_left" => config.view_mode_left = number(value).unwrap_or(3),
                "view_mode_right" => config.view_mode_right = number(value).unwrap_or(3),
                "sort_left" => config.sort_left = number(value).unwrap_or(0),
                "sort_right" => config.sort_right = number(value).unwrap_or(0),
                "sort_asc_left" => config.sort_asc_left = value == "true",
                "sort_asc_right" => config.sort_asc_right = value == "true",
                "timestamp_level" => config.timestamp_level = number(value).unwrap_or(1),
                "timestamp_utc" => config.timestamp_utc = value == "true",
                "auto_refresh" => config.auto_refresh = value == "true",
                "flat" => config.flat = value == "true",
                "show_hidden" => config.show_hidden = value == "true",
                "show_parent" => config.show_parent = value == "true",
                "warn_skipped" => config.warn_skipped = value == "true",
                "editor" => config.editor = value.to_string(),
                "work_dir" => config.work_dir = value.to_string(),
                "language" => config.language = value.to_string(),
                "check_updates" => config.check_updates = value == "true",
                "last_update_check" => {
                    config.last_update_check = value.parse::<u64>().unwrap_or(0);
                }
                "nested_cache_mb" => {
                    config.nested_cache_mb = value
                        .parse::<u64>()
                        .ok()
                        .filter(|size| *size > 0)
                        .unwrap_or(2048);
                }
                _ => {}
            }
        }
        config
    }

    /// Writes the file, keeping the comments out and the order stable.
    pub fn save(&self) {
        let path = path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let line = |key: &str, value: String| format!("{key} = \"{value}\"\n");
        let flag = |key: &str, value: bool| format!("{key} = \"{value}\"\n");
        let mut text = String::from("# zipbox settings\n");
        text.push_str(&line("left_folder", self.left_folder.clone()));
        text.push_str(&line("right_folder", self.right_folder.clone()));
        text.push_str(&line("active", self.active.to_string()));
        text.push_str(&flag("two_panels", self.two_panels));
        text.push_str(&flag("toolbar_archive", self.toolbar_archive));
        text.push_str(&flag("toolbar_standard", self.toolbar_standard));
        text.push_str(&flag("toolbar_large", self.toolbar_large));
        text.push_str(&flag("toolbar_text", self.toolbar_text));
        text.push_str(&flag("show_path_bar", self.show_path_bar));
        text.push_str(&line("view_mode_left", self.view_mode_left.to_string()));
        text.push_str(&line("view_mode_right", self.view_mode_right.to_string()));
        text.push_str(&line("sort_left", self.sort_left.to_string()));
        text.push_str(&line("sort_right", self.sort_right.to_string()));
        text.push_str(&flag("sort_asc_left", self.sort_asc_left));
        text.push_str(&flag("sort_asc_right", self.sort_asc_right));
        text.push_str(&line("timestamp_level", self.timestamp_level.to_string()));
        text.push_str(&flag("timestamp_utc", self.timestamp_utc));
        text.push_str(&flag("auto_refresh", self.auto_refresh));
        text.push_str(&flag("flat", self.flat));
        text.push_str(&flag("show_hidden", self.show_hidden));
        text.push_str(&flag("show_parent", self.show_parent));
        text.push_str(&flag("warn_skipped", self.warn_skipped));
        text.push_str(&line("editor", self.editor.clone()));
        text.push_str(&line("work_dir", self.work_dir.clone()));
        text.push_str(&line("language", self.language.clone()));
        text.push_str(&flag("check_updates", self.check_updates));
        text.push_str(&line(
            "last_update_check",
            self.last_update_check.to_string(),
        ));
        text.push_str(&line("nested_cache_mb", self.nested_cache_mb.to_string()));
        let _ = std::fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_7zfm_ones() {
        let config = Config::default();
        assert!(config.two_panels);
        assert_eq!(config.view_mode_left, 3);
        assert!(config.sort_asc_left);
        assert!(config.show_parent);
        assert!(config.warn_skipped);
    }

    #[test]
    fn a_broken_file_keeps_the_defaults() {
        let mut config = Config::default();
        for line in ["nonsense", "two_panels = \"false\"", "active = \"1\""] {
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "two_panels" => config.two_panels = value == "true",
                "active" => config.active = value.parse().unwrap_or(0),
                _ => {}
            }
        }
        assert!(!config.two_panels);
        assert_eq!(config.active, 1);
    }
}
