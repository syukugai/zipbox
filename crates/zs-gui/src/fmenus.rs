//! The file manager context menus: installing and removing the
//! "zipbox" submenu of GNOME Files (Nautilus) and Dolphin (KDE).
//!
//! The .deb puts one copy into /usr/share for every user.  This module
//! adds a copy for the current user only in `~/.local/share`, which
//! needs no administrator, and removes either copy again.  Removing the
//! system copy needs root and goes through pkexec.  A snap or Flatpak
//! cannot reach the folders the host file manager reads; the Options
//! page says so instead of offering buttons that cannot work.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::i18n::{format as tr_format, t};

/// One file manager whose context menu zipbox adds to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Manager {
    Nautilus,
    Dolphin,
}

impl Manager {
    pub const ALL: [Manager; 2] = [Manager::Nautilus, Manager::Dolphin];

    pub fn label(self) -> String {
        match self {
            Manager::Nautilus => t("GNOME Files (Nautilus)"),
            Manager::Dolphin => t("Dolphin (KDE)"),
        }
    }

    fn index(self) -> usize {
        match self {
            Manager::Nautilus => 0,
            Manager::Dolphin => 1,
        }
    }

    fn assets(self) -> &'static [Asset] {
        match self {
            Manager::Nautilus => &[Asset {
                name: "zipbox.py",
                content: include_str!("../../../packaging/shell/nautilus-zipbox.py"),
                python: true,
            }],
            Manager::Dolphin => &[
                Asset {
                    name: "zipbox-archives.desktop",
                    content: include_str!(
                        "../../../packaging/shell/dolphin/zipbox-archives.desktop"
                    ),
                    python: false,
                },
                Asset {
                    name: "zipbox-files.desktop",
                    content: include_str!("../../../packaging/shell/dolphin/zipbox-files.desktop"),
                    python: false,
                },
            ],
        }
    }

    fn dir(self, dirs: &Dirs, scope: Scope) -> PathBuf {
        let base = match scope {
            Scope::User => &dirs.data,
            Scope::System => &dirs.system,
        };
        match self {
            Manager::Nautilus => base.join("nautilus-python/extensions"),
            Manager::Dolphin => base.join("kio/servicemenus"),
        }
    }

    /// Every file name the integration used, old (7zipShell) and new, so
    /// removing it leaves nothing behind.
    fn names(self) -> &'static [&'static str] {
        match self {
            Manager::Nautilus => &["zipbox.py", "7zipshell.py", "nautilus_7zipshell.py"],
            Manager::Dolphin => &[
                "zipbox-archives.desktop",
                "zipbox-files.desktop",
                "zipbox.desktop",
                "7zipShell.desktop",
                "7zipShell-archives.desktop",
                "7zipShell-files.desktop",
            ],
        }
    }

    fn is_installed(self, dirs: &Dirs, scope: Scope) -> bool {
        let dir = self.dir(dirs, scope);
        self.assets()
            .iter()
            .any(|asset| dir.join(asset.name).is_file())
    }
}

/// One installed file of the integration.
struct Asset {
    name: &'static str,
    content: &'static str,
    /// The Python module wants a quoted string, the desktop entry an
    /// `Exec` word; the replacement differs.
    python: bool,
}

/// Which copy of the menus an action works on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    User,
    System,
}

/// Where the two copies live: the user's data folder and /usr/share.
struct Dirs {
    data: PathBuf,
    system: PathBuf,
}

impl Dirs {
    fn discover() -> Dirs {
        let data = if snap() {
            // Inside a snap XDG_DATA_HOME points into the snap's private
            // data folder; the host file managers read the real home.
            crate::jobs::home().join(".local/share")
        } else {
            match std::env::var_os("XDG_DATA_HOME") {
                Some(dir) if !dir.is_empty() => PathBuf::from(dir),
                _ => crate::jobs::home().join(".local/share"),
            }
        };
        let system = std::env::var_os("ZIPBOX_SYSTEM_DATA")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/usr/share"));
        Dirs { data, system }
    }
}

/// What of the integration is installed right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Status {
    user: [bool; 2],
    system: [bool; 2],
}

impl Status {
    pub fn user(self, manager: Manager) -> bool {
        self.user[manager.index()]
    }

    pub fn system(self, manager: Manager) -> bool {
        self.system[manager.index()]
    }

    pub fn any_user(self, managers: &[Manager]) -> bool {
        managers.iter().any(|manager| self.user(*manager))
    }

    pub fn any_system(self, managers: &[Manager]) -> bool {
        managers.iter().any(|manager| self.system(*manager))
    }

    pub fn any_selected(self, managers: &[Manager]) -> bool {
        managers
            .iter()
            .any(|manager| self.user(*manager) || self.system(*manager))
    }
}

/// True inside a Flatpak: the host file manager cannot be changed from
/// there, not even per user.
pub fn sandboxed() -> bool {
    Path::new("/.flatpak-info").is_file()
}

/// True inside a snap, where the user-level menus can be written after
/// the personal-files interface is connected.
pub fn snap() -> bool {
    std::env::var_os("SNAP").is_some()
}

/// The program the menu starts: the AppImage file itself (the mounted
/// copy inside it disappears when it exits), the snap command on the
/// host, or otherwise this binary.
pub fn binary_path() -> PathBuf {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        if !appimage.is_empty() {
            return PathBuf::from(appimage);
        }
    }
    if snap() {
        return PathBuf::from("/snap/bin/zipbox");
    }
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/zipbox"))
}

/// The state of both managers in both locations.
pub fn status() -> Status {
    status_with(&Dirs::discover())
}

fn status_with(dirs: &Dirs) -> Status {
    let mut status = Status::default();
    for manager in Manager::ALL {
        let index = manager.index();
        status.user[index] = manager.is_installed(dirs, Scope::User);
        status.system[index] = manager.is_installed(dirs, Scope::System);
    }
    status
}

/// Writes the menus of `managers` into `scope`, starting `binary`.
pub fn install(scope: Scope, managers: &[Manager], binary: &Path) -> Result<(), String> {
    install_with(&Dirs::discover(), scope, managers, binary)
}

fn install_with(
    dirs: &Dirs,
    scope: Scope,
    managers: &[Manager],
    binary: &Path,
) -> Result<(), String> {
    if managers.is_empty() {
        return Err(t("Select at least one file manager."));
    }
    if scope == Scope::System && !is_root() {
        return Err(t(
            "Administrator rights are needed to change the menus of all users.",
        ));
    }
    let path = binary.display().to_string();
    for manager in managers {
        let dir = manager.dir(dirs, scope);
        fs::create_dir_all(&dir).map_err(|error| change_error(&dir, &error))?;
        for asset in manager.assets() {
            let value = if asset.python {
                python_string(&path)
            } else {
                exec_word(&path)
            };
            let text = asset.content.replace("@BINARY@", &value);
            let file = dir.join(asset.name);
            fs::write(&file, text).map_err(|error| change_error(&file, &error))?;
            let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o644));
        }
    }
    Ok(())
}

/// Removes the menus of `managers` from `scope`.
pub fn uninstall(scope: Scope, managers: &[Manager]) -> Result<(), String> {
    uninstall_with(&Dirs::discover(), scope, managers)
}

fn uninstall_with(dirs: &Dirs, scope: Scope, managers: &[Manager]) -> Result<(), String> {
    if scope == Scope::System && !is_root() {
        return Err(t(
            "Administrator rights are needed to change the menus of all users.",
        ));
    }
    for manager in managers {
        let dir = manager.dir(dirs, scope);
        for name in manager.names() {
            remove_if_present(&dir.join(name))?;
        }
    }
    Ok(())
}

/// The files of the system copy that exist for `managers`.
pub fn system_files(managers: &[Manager]) -> Vec<PathBuf> {
    system_files_with(&Dirs::discover(), managers)
}

fn system_files_with(dirs: &Dirs, managers: &[Manager]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for manager in managers {
        let dir = manager.dir(dirs, Scope::System);
        for name in manager.names() {
            let path = dir.join(name);
            if path.is_file() {
                files.push(path);
            }
        }
    }
    files
}

/// Removes the files of the system copy.  Needs root: without it the
/// removal runs through pkexec, which shows its own password window.
pub fn remove_system(files: &[PathBuf]) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    if is_root() {
        for file in files {
            remove_if_present(file)?;
        }
        return Ok(());
    }
    match Command::new("pkexec")
        .arg("rm")
        .arg("-f")
        .args(files)
        .output()
    {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let code = output.status.code().unwrap_or(-1);
            if code == 126 || code == 127 {
                Err(t(
                    "The administrator password was not given; nothing changed.",
                ))
            } else {
                Err(tr_format(
                    "pkexec ended with status %1",
                    &[&output.status.to_string()],
                ))
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut command = String::from("sudo rm -f");
            for file in files {
                command.push(' ');
                command.push_str(&file.display().to_string());
            }
            Err(tr_format(
                "pkexec is not installed; remove the files by hand: %1",
                &[&command],
            ))
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Restarts the running file managers so they read the changed files.
pub fn refresh_in_background() {
    // A snap cannot signal the host's file manager processes.
    if snap() {
        return;
    }
    std::thread::spawn(refresh);
}

fn refresh() {
    if process_running("nautilus") {
        let _ = Command::new("nautilus").arg("--quit").status();
    }
    for program in ["kbuildsycoca6", "kbuildsycoca5"] {
        if in_path(program) {
            let _ = Command::new(program).arg("--noincremental").status();
            break;
        }
    }
}

fn process_running(name: &str) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        fs::read_to_string(entry.path().join("comm"))
            .map(|comm| comm.trim() == name)
            .unwrap_or(false)
    })
}

fn in_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        fs::metadata(dir.join(name))
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(change_error(path, &error)),
    }
}

fn change_error(path: &Path, error: &std::io::Error) -> String {
    let message = tr_format(
        "Could not change %1: %2",
        &[&path.display().to_string(), &error.to_string()],
    );
    if snap() && error.kind() == std::io::ErrorKind::PermissionDenied {
        format!(
            "{}\n{}",
            message,
            t("Snap file manager menus need the personal-files interface. Connect it first: sudo snap connect zipbox:dot-local-share-file-managers")
        )
    } else {
        message
    }
}

fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and does not touch memory.
    unsafe { libc::geteuid() == 0 }
}

/// A path as the body of a Python string literal.
fn python_string(path: &str) -> String {
    path.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A path as one word of a desktop entry's `Exec` line.
fn exec_word(path: &str) -> String {
    if path
        .chars()
        .any(|c| c.is_whitespace() || c == '"' || c == '\'')
    {
        format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dirs(name: &str) -> (Dirs, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("zipbox-fmenus-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dirs = Dirs {
            data: root.join("data"),
            system: root.join("system"),
        };
        (dirs, root)
    }

    #[test]
    fn user_install_writes_the_files_with_the_binary() {
        let (dirs, root) = temp_dirs("install");
        let binary = Path::new("/opt/apps/zipbox-2.6.0.AppImage");
        assert_eq!(status_with(&dirs), Status::default());

        install_with(
            &dirs,
            Scope::User,
            &[Manager::Nautilus, Manager::Dolphin],
            binary,
        )
        .unwrap();
        let status = status_with(&dirs);
        assert!(status.user(Manager::Nautilus));
        assert!(status.user(Manager::Dolphin));
        assert!(!status.system(Manager::Dolphin));

        let python =
            fs::read_to_string(dirs.data.join("nautilus-python/extensions/zipbox.py")).unwrap();
        assert!(python.contains("BINARY = \"/opt/apps/zipbox-2.6.0.AppImage\""));
        assert!(!python.contains("@BINARY@"));
        let desktop =
            fs::read_to_string(dirs.data.join("kio/servicemenus/zipbox-archives.desktop")).unwrap();
        assert!(desktop.contains("Exec=/opt/apps/zipbox-2.6.0.AppImage --menu"));
        assert!(!desktop.contains("@BINARY@"));
        let desktop =
            fs::read_to_string(dirs.data.join("kio/servicemenus/zipbox-files.desktop")).unwrap();
        assert!(desktop.contains("Exec=/opt/apps/zipbox-2.6.0.AppImage --add-dialog"));
        assert!(!desktop.contains("@BINARY@"));

        uninstall_with(&dirs, Scope::User, &[Manager::Nautilus, Manager::Dolphin]).unwrap();
        assert_eq!(status_with(&dirs), Status::default());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_selected_manager_is_changed() {
        let (dirs, root) = temp_dirs("selected");
        let binary = Path::new("/usr/bin/zipbox");
        install_with(&dirs, Scope::User, &[Manager::Nautilus], binary).unwrap();
        let status = status_with(&dirs);
        assert!(status.user(Manager::Nautilus));
        assert!(!status.user(Manager::Dolphin));
        assert!(!dirs.data.join("kio/servicemenus").exists());

        install_with(&dirs, Scope::User, &[Manager::Dolphin], binary).unwrap();
        uninstall_with(&dirs, Scope::User, &[Manager::Nautilus]).unwrap();
        let status = status_with(&dirs);
        assert!(!status.user(Manager::Nautilus));
        assert!(status.user(Manager::Dolphin));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn system_copy_is_detected_listed_and_removed() {
        let (dirs, root) = temp_dirs("system");
        let menu = dirs.system.join("kio/servicemenus");
        fs::create_dir_all(&menu).unwrap();
        let archive = menu.join("zipbox-archives.desktop");
        let files = menu.join("zipbox-files.desktop");
        fs::write(&archive, "x").unwrap();
        fs::write(&files, "x").unwrap();

        let status = status_with(&dirs);
        assert!(status.system(Manager::Dolphin));
        assert!(!status.user(Manager::Dolphin));
        assert!(status.any_system(&[Manager::Dolphin]));
        let list = system_files_with(&dirs, &[Manager::Dolphin]);
        assert_eq!(list.len(), 2);
        assert!(list.contains(&archive));
        assert!(list.contains(&files));
        for file in &list {
            remove_if_present(file).unwrap();
        }
        assert_eq!(status_with(&dirs), Status::default());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_names_are_removed_too() {
        let (dirs, root) = temp_dirs("legacy");
        let extensions = dirs.data.join("nautilus-python/extensions");
        let menu = dirs.data.join("kio/servicemenus");
        fs::create_dir_all(&extensions).unwrap();
        fs::create_dir_all(&menu).unwrap();
        let old_python = extensions.join("nautilus_7zipshell.py");
        let old_menu = menu.join("7zipShell.desktop");
        fs::write(&old_python, "x").unwrap();
        fs::write(&old_menu, "x").unwrap();

        uninstall_with(&dirs, Scope::User, &[Manager::Nautilus, Manager::Dolphin]).unwrap();
        assert!(!old_python.exists());
        assert!(!old_menu.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(exec_word("/usr/bin/zipbox"), "/usr/bin/zipbox");
        assert_eq!(exec_word("/opt/my apps/zipbox"), "\"/opt/my apps/zipbox\"");
        assert_eq!(python_string("/opt/a\"b\\c"), "/opt/a\\\"b\\\\c");
    }

    #[test]
    fn installing_nothing_is_an_error_and_changes_nothing() {
        let (dirs, root) = temp_dirs("none");
        let error =
            install_with(&dirs, Scope::User, &[], Path::new("/usr/bin/zipbox")).unwrap_err();
        assert!(!error.is_empty());
        assert!(!dirs.data.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
