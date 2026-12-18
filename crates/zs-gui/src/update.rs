//! Checking for, downloading and installing a newer release.
//!
//! The releases live on Gitee and GitHub.  The newest one is read from
//! whichever public API answers first, with the built-in Rust HTTP
//! client, so a machine without `curl` or `wget` can still check and
//! download.  When the release publishes a
//! `SHA256SUMS` asset, the downloaded package is hashed and compared;
//! it is then checked with `dpkg-deb` and handed to `pkexec apt-get`,
//! which asks for the administrator password in its own dialog.  Copies
//! that do not come from the package manager are only downloaded -
//! updating those is the business of whoever installed them.
//!
//! Everything that touches the network or the package tools runs on a
//! worker thread; the window is filled from the main context, because
//! GTK widgets may only be touched there.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use ed25519_dalek::{Signature, VerifyingKey};
use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;
use sha2::{Digest, Sha256};

use crate::i18n::{current, format as tr_format, t, Language};

/// One place that publishes the releases: its API, project page and
/// issue tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mirror {
    pub name: &'static str,
    pub api: &'static str,
    pub project: &'static str,
    pub issues: &'static str,
}

/// Gitee is fast in China, GitHub almost everywhere else.  The update
/// check asks both at once and keeps the first answer.  Every package is
/// checked against the signed `SHA256SUMS`, so either mirror is equally
/// safe.
pub const MIRRORS: &[Mirror] = &[
    Mirror {
        name: "Gitee",
        api: "https://gitee.com/api/v5/repos/syukugai/zipbox/releases/latest",
        project: "https://gitee.com/syukugai/zipbox",
        issues: "https://gitee.com/syukugai/zipbox/issues",
    },
    Mirror {
        name: "GitHub",
        api: "https://api.github.com/repos/syukugai/zipbox/releases/latest",
        project: "https://github.com/syukugai/zipbox",
        issues: "https://github.com/syukugai/zipbox/issues",
    },
];

/// Ed25519 public keys that may sign `SHA256SUMS`.  More than one is
/// kept so a key can be rotated: the new release is signed with the old
/// key and carries the next public key in its binary.
const RELEASE_KEYS: &[&str] = &["7772e5d526098e645a149eabb4559cada33c1f4f8ba52404ad489bbbf5f21aac"];

/// How long an automatic check waits before asking again.
pub const CHECK_INTERVAL: u64 = 24 * 60 * 60;

/// Seconds since the epoch, for [`due`] and the settings file.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// True when the last automatic check is old enough to be repeated.
pub fn due(last: u64) -> bool {
    now().saturating_sub(last) >= CHECK_INTERVAL
}

// ---------------------------------------------------------------------------
// the release
// ---------------------------------------------------------------------------

/// One downloadable file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// What the API says about the newest release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The tag, `v2.1.0`.
    pub tag: String,
    /// The tag without its `v`.
    pub version: String,
    pub name: String,
    pub notes: String,
    pub page: String,
    /// The project page the release came from.
    pub project: String,
    pub assets: Vec<Asset>,
}

impl Release {
    fn from_json(root: &Json, project: &str) -> Option<Release> {
        let tag = root.field("tag_name")?.text()?.to_string();
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        if version.is_empty() {
            return None;
        }
        let name = root
            .field("name")
            .and_then(Json::text)
            .unwrap_or(&tag)
            .to_string();
        // Gitee returns the notes with Windows line endings; the view
        // writes them out as they are.
        let notes = root
            .field("body")
            .and_then(Json::text)
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let page = format!("{project}/releases/tag/{tag}");
        let assets = root
            .field("assets")
            .and_then(Json::list)
            .map(|files| {
                files
                    .iter()
                    .filter_map(|file| {
                        Some(Asset {
                            name: file.field("name")?.text()?.to_string(),
                            url: file.field("browser_download_url")?.text()?.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Release {
            tag,
            version,
            name,
            notes,
            page,
            project: project.to_string(),
            assets,
        })
    }

    /// The package for one Debian architecture, if the release has it.
    fn package_for(&self, arch: &str) -> Option<&Asset> {
        let suffix = format!("_{arch}.deb");
        self.assets
            .iter()
            .find(|asset| asset.name.starts_with("zipbox_") && asset.name.ends_with(&suffix))
    }

    /// The package for this machine.
    pub fn package(&self) -> Option<&Asset> {
        self.package_for(debian_arch())
    }
}

/// The Debian name of the machine's architecture.
fn debian_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        "arm" => "armhf",
        "riscv64" => "riscv64",
        "powerpc64" => "ppc64el",
        other => other,
    }
}

// ---------------------------------------------------------------------------
// versions
// ---------------------------------------------------------------------------

/// True when `latest` is a later version than `current`.
///
/// Both are plain `1.2.3` strings; a leading `v` and a suffix such as
/// `-beta` are allowed.  A release without a suffix is later than the
/// same numbers with one, so `2.1.0` beats `2.1.0-beta`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (latest_numbers, latest_pre) = version_parts(latest);
    let (current_numbers, current_pre) = version_parts(current);
    let count = latest_numbers.len().max(current_numbers.len());
    for index in 0..count {
        let left = latest_numbers.get(index).copied().unwrap_or(0);
        let right = current_numbers.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    !latest_pre && current_pre
}

/// `2.1.0-beta` -> ([2, 1, 0], true).
fn version_parts(text: &str) -> (Vec<u64>, bool) {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let (numbers, rest) = match text.find(['-', '+']) {
        Some(index) => (&text[..index], true),
        None => (text, false),
    };
    let numbers = numbers
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect();
    (numbers, rest)
}

// ---------------------------------------------------------------------------
// the network
// ---------------------------------------------------------------------------

/// The API addresses to ask, with a test hook: `ZIPBOX_UPDATE_API`
/// points the check at a local server instead of the mirrors.
fn api_sources() -> Vec<(String, &'static str)> {
    if let Ok(url) = std::env::var("ZIPBOX_UPDATE_API") {
        if !url.trim().is_empty() {
            return vec![(url, default_project())];
        }
    }
    MIRRORS
        .iter()
        .map(|mirror| (mirror.api.to_string(), mirror.project))
        .collect()
}

/// The mirror to prefer: Gitee for Chinese interfaces, GitHub for everyone
/// else.  The other mirror still serves as a fallback, so a Chinese
/// interface outside China and an English one inside China both work.
fn preferred_mirror() -> usize {
    if matches!(current(), Language::ZhCn | Language::ZhHk | Language::ZhTw) {
        0
    } else {
        1
    }
}

/// The project page offered before the check has answered.
fn default_project() -> &'static str {
    MIRRORS[preferred_mirror()].project
}

/// Reads the newest release from one mirror.
fn fetch_from(api: &str, project: &str) -> Result<Release, String> {
    let body = http_get(api)?;
    let json = parse_json(&body)
        .ok_or_else(|| t("The update server sent an unexpected answer").to_string())?;
    Release::from_json(&json, project)
        .ok_or_else(|| t("The update server sent an unexpected answer").to_string())
}

/// Reads the newest release, preferring the mirror that suits the
/// interface language and falling back to the other one.
pub fn fetch_release() -> Result<Release, String> {
    let sources = api_sources();
    if sources.len() == 1 {
        let (api, project) = &sources[0];
        return fetch_from(api, project);
    }
    ask_mirrors(sources, preferred_mirror(), fetch_from)
}

/// How long a quick non-preferred mirror answer waits for the preferred
/// mirror before the quick one is used.
const PREFERENCE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Asks every mirror at once.  The preferred mirror wins whenever it
/// answers within [`PREFERENCE_GRACE`] (or once it succeeds); otherwise
/// the first working mirror is used.
fn ask_mirrors<F>(
    sources: Vec<(String, &'static str)>,
    preferred: usize,
    fetch: F,
) -> Result<Release, String>
where
    F: Fn(&str, &str) -> Result<Release, String> + Send + Sync + 'static,
{
    if sources.len() == 1 {
        let (api, project) = &sources[0];
        return fetch(api, project);
    }
    let total = sources.len();
    let fetch = std::sync::Arc::new(fetch);
    let (sender, receiver) = std::sync::mpsc::channel();
    for (index, (api, project)) in sources.into_iter().enumerate() {
        let sender = sender.clone();
        let fetch = fetch.clone();
        std::thread::spawn(move || {
            let _ = sender.send((index, fetch(&api, project)));
        });
    }
    drop(sender);
    let mut fallback: Option<Release> = None;
    let mut preferred_failed = false;
    let mut last_error = None;
    for _ in 0..total {
        let message = if fallback.is_some() && !preferred_failed {
            match receiver.recv_timeout(PREFERENCE_GRACE) {
                Ok(message) => message,
                Err(_) => break,
            }
        } else {
            match receiver.recv() {
                Ok(message) => message,
                Err(_) => break,
            }
        };
        let (index, result) = message;
        match result {
            Ok(release) => {
                if index == preferred {
                    return Ok(release);
                }
                if fallback.is_none() {
                    fallback = Some(release);
                }
            }
            Err(error) => {
                last_error = Some(error);
                if index == preferred {
                    preferred_failed = true;
                    if fallback.is_some() {
                        break;
                    }
                }
            }
        }
    }
    if let Some(release) = fallback {
        return Ok(release);
    }
    Err(last_error.unwrap_or_else(|| t("The update server sent an unexpected answer").to_string()))
}

/// The HTTP client used for the API and the package files.
fn agent() -> ureq::Agent {
    agent_with_timeout(20)
}

fn download_agent() -> ureq::Agent {
    agent_with_timeout(300)
}

fn agent_with_timeout(seconds: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(seconds))
        .user_agent(concat!("zipbox/", env!("CARGO_PKG_VERSION")));
    let proxy = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("http_proxy"));
    if let Ok(proxy) = proxy {
        if let Ok(proxy) = ureq::Proxy::new(&proxy) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build()
}

/// Reads a URL into bytes.
fn http_get_bytes(url: &str) -> Result<Vec<u8>, String> {
    match agent().get(url).call() {
        Ok(response) => {
            let mut bytes = Vec::new();
            response
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    tr_format("Could not read the answer: %1", &[&error.to_string()])
                })?;
            Ok(bytes)
        }
        Err(ureq::Error::Status(code, _)) => Err(tr_format(
            "The update server answered with %1",
            &[&code.to_string()],
        )),
        Err(ureq::Error::Transport(error)) => Err(tr_format(
            "Could not reach the update server (%1)",
            &[&error.to_string()],
        )),
    }
}

/// Reads a URL into a string.
fn http_get(url: &str) -> Result<String, String> {
    let bytes = http_get_bytes(url)?;
    String::from_utf8(bytes)
        .map_err(|error| tr_format("Could not read the answer: %1", &[&error.to_string()]))
}

/// True when `signature` is a valid Ed25519 signature of `table` by one
/// of `keys` (32-byte public keys written as hex).
fn verify_signature(table: &[u8], signature: &[u8], keys: &[&str]) -> bool {
    let Ok(signature) = Signature::from_slice(signature) else {
        return false;
    };
    for key in keys {
        let Some(bytes) = decode_key(key) else {
            continue;
        };
        let Ok(key) = VerifyingKey::from_bytes(&bytes) else {
            continue;
        };
        if key.verify_strict(table, &signature).is_ok() {
            return true;
        }
    }
    false
}

fn decode_key(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (index, pair) in text.as_bytes().chunks(2).enumerate() {
        let pair = std::str::from_utf8(pair).ok()?;
        bytes[index] = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(bytes)
}

/// Downloads one asset into the update folder and returns its SHA-256.
fn download(asset: &Asset, target: &Path) -> Result<String, String> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let _ = std::fs::remove_file(target);

    let response = match download_agent().get(&asset.url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            return Err(tr_format(
                "The update server answered with %1",
                &[&code.to_string()],
            ))
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(tr_format(
                "Could not reach the update server (%1)",
                &[&error.to_string()],
            ))
        }
    };

    let result = (|| -> Result<String, String> {
        let mut reader = response.into_reader();
        let mut file = std::fs::File::create(target).map_err(|error| error.to_string())?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])
                .map_err(|error| error.to_string())?;
        }
        file.flush().map_err(|error| error.to_string())?;
        Ok(format!("{:x}", hasher.finalize()))
    })();

    if result.is_err() || file_size(target) == 0 {
        let _ = std::fs::remove_file(target);
        return Err(tr_format(
            "The download failed: %1",
            &[&t("Could not reach the update server")],
        ));
    }
    result
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// Reads Package, Version and Architecture out of a .deb.
fn package_fields(path: &Path) -> Option<(String, String, String)> {
    let output = Command::new("dpkg-deb")
        .args(["-f"])
        .arg(path)
        .args(["Package", "Version", "Architecture"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_package_fields(&String::from_utf8_lossy(&output.stdout))
}

/// Pulls the three fields out of `dpkg-deb -f`.
///
/// `dpkg-deb -f <file> <field>...` prints `Field: value` lines; a plain
/// `dpkg-deb -f <file>` prints the control section the same way.  Both
/// are handled, and the bare-values layout is accepted too so a future
/// dpkg that drops the names does not break the check.
fn parse_package_fields(text: &str) -> Option<(String, String, String)> {
    let mut package = String::new();
    let mut version = String::new();
    let mut arch = String::new();
    let mut bare: Vec<String> = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match line.split_once(':') {
            Some((key, value)) => {
                let value = value.trim().to_string();
                match key.trim() {
                    "Package" => package = value,
                    "Version" => version = value,
                    "Architecture" => arch = value,
                    _ => {}
                }
            }
            None => bare.push(line.to_string()),
        }
    }

    if package.is_empty() && bare.len() >= 3 {
        package = bare[0].clone();
        version = bare[1].clone();
        arch = bare[2].clone();
    }
    if package.is_empty() || version.is_empty() || arch.is_empty() {
        return None;
    }
    Some((package, version, arch))
}

/// Makes sure the file is really the zipbox package of that version.
fn check_package(path: &Path, version: &str) -> Result<(), String> {
    let wrong = t("The downloaded file is not a zipbox package").to_string();
    let Some((package, package_version, arch)) = package_fields(path) else {
        return Err(wrong);
    };
    let wanted = version.split('-').next().unwrap_or(version);
    if package != "zipbox" || !package_version.starts_with(wanted) || arch != debian_arch() {
        return Err(wrong);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// the installation
// ---------------------------------------------------------------------------

/// What became of an update the user started.
enum Outcome {
    Installed,
    /// Downloaded, but this control of zipbox may not install it.
    Saved(PathBuf),
}

/// True when the program runs from a snap.
///
/// snapd sets `SNAP` for every process of a snap; the same binary built
/// as a .deb never sees it.
fn in_snap() -> bool {
    std::env::var_os("SNAP").is_some()
}

/// True inside a Flatpak sandbox.
fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").is_file()
}

/// True when the running program is an AppImage.
fn in_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some()
}

/// Opens a URL in the default browser.
fn open_url(url: &str) {
    let launcher = gtk::UriLauncher::new(url);
    launcher.launch(None::<&gtk::Window>, None::<&gtk::gio::Cancellable>, |_| {});
}

/// Opens the page of the snap in the App Center.
///
/// The store handles `snap://<name>`; a machine without it gets the web
/// page instead, which is the only thing left to offer.
fn open_app_center() {
    let launcher = gtk::UriLauncher::new("snap://zipbox");
    launcher.launch(
        None::<&gtk::Window>,
        None::<&gtk::gio::Cancellable>,
        |result| {
            if result.is_err() {
                open_url("https://snapcraft.io/zipbox");
            }
        },
    );
}

/// True when the running program belongs to a package; only then may
/// apt-get replace it.
fn installed_by_package_manager() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    Command::new("dpkg-query")
        .arg("-S")
        .arg(exe)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// How this copy was installed, for bug reports.
pub(crate) fn install_kind() -> String {
    if in_snap() {
        return "snap".to_string();
    }
    if in_flatpak() {
        return "flatpak".to_string();
    }
    if in_appimage() {
        return "AppImage".to_string();
    }
    if installed_by_package_manager() {
        return "deb/package".to_string();
    }
    "other".to_string()
}

fn desktop_name() -> String {
    std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_else(|_| "unknown".to_string())
}

fn distro_name() -> String {
    if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
                return value.trim_matches('"').to_string();
            }
        }
    }
    "Linux".to_string()
}

fn engine_version_line() -> String {
    match zs_engine::job::Engine::detect() {
        Ok(engine) => {
            let version = engine.version().unwrap_or_else(|_| "unknown".to_string());
            format!("{} ({})", engine.path().display(), version)
        }
        Err(_) => "not found".to_string(),
    }
}

/// A copy-pasteable report for issue trackers.
pub(crate) fn feedback_report() -> String {
    let crash_log = crate::diagnostics::crash_log_path();
    let menu_log = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp"))
        .join("zipbox")
        .join("menu.log");
    format!(
        "zipbox {version}\ninstall: {install}\narch: {arch}\ndistro: {distro}\ndesktop: {desktop}\n7-Zip: {engine}\ncrash log: {crash}\nmenu log: {menu}\n",
        version = env!("CARGO_PKG_VERSION"),
        install = install_kind(),
        arch = std::env::consts::ARCH,
        distro = distro_name(),
        desktop = desktop_name(),
        engine = engine_version_line(),
        crash = crash_log.display(),
        menu = menu_log.display(),
    )
}

/// Shows the feedback window: environment report + copy + open issue page.
pub(crate) fn show_feedback(parent: &gtk::ApplicationWindow) {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .title(t("Send Feedback"))
        .default_width(620)
        .default_height(360)
        .modal(true)
        .build();

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 10);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let heading = gtk::Label::new(None);
    heading.set_markup(&format!(
        "<big><b>{}</b></big>",
        gtk::glib::markup_escape_text(&t("Send Feedback"))
    ));
    heading.set_xalign(0.0);
    outer.append(&heading);

    let hint = gtk::Label::new(Some(&t("Report a problem or suggest an improvement.")));
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    outer.append(&hint);

    let info_label = gtk::Label::new(Some(&t(
        "Include this information when reporting an issue:",
    )));
    info_label.set_xalign(0.0);
    info_label.add_css_class("dim-label");
    outer.append(&info_label);

    let report = feedback_report();
    let buffer = gtk::TextBuffer::builder().text(&report).build();
    let view = gtk::TextView::builder()
        .buffer(&buffer)
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(8)
        .right_margin(8)
        .top_margin(8)
        .bottom_margin(8)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&view)
        .build();
    outer.append(&scroll);

    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.add_css_class("dim-label");
    outer.append(&status);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let copy = gtk::Button::with_label(&t("Copy Report"));
    let gitee = gtk::Button::with_label("Gitee Issues");
    gitee.set_tooltip_text(Some(&t("Open Issue Page")));
    let github = gtk::Button::with_label("GitHub Issues");
    github.set_tooltip_text(Some(&t("Open Issue Page")));
    let close = gtk::Button::with_label(&t("Close"));
    close.add_css_class("suggested-action");
    buttons.append(&copy);
    buttons.append(&gitee);
    buttons.append(&github);
    buttons.append(&close);
    outer.append(&buttons);

    {
        let status = status.clone();
        let report = report.clone();
        copy.connect_clicked(move |_| {
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_text(&report);
                status.set_text(&t("The report was copied to the clipboard."));
            }
        });
    }
    {
        gitee.connect_clicked(move |_| {
            open_url(MIRRORS[0].issues);
        });
    }
    {
        github.connect_clicked(move |_| {
            open_url(MIRRORS[1].issues);
        });
    }
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }

    window.set_child(Some(&outer));
    window.set_default_widget(Some(&copy));

    let keys = gtk::EventControllerKey::new();
    let window_clone = window.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            window_clone.close();
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
    window.present();
}

enum Pkexec {
    Missing,
    Failed(String),
}

/// Installs the package after the administrator password was asked for.
fn pkexec_install(path: &Path) -> Result<(), Pkexec> {
    let output = Command::new("pkexec")
        .args([
            "env",
            "DEBIAN_FRONTEND=noninteractive",
            "apt-get",
            "install",
            "-y",
            "--no-install-recommends",
        ])
        .arg(path)
        .output();
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let line = stderr
                .lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    tr_format(
                        "apt-get ended with status %1",
                        &[&output.status.to_string()],
                    )
                });
            Err(Pkexec::Failed(line))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Pkexec::Missing),
        Err(error) => Err(Pkexec::Failed(error.to_string())),
    }
}

/// The hash of `name` in a `SHA256SUMS` file.
fn checksum_for(table: &str, name: &str) -> Option<String> {
    for line in table.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(file)) = (parts.next(), parts.next()) else {
            continue;
        };
        let file = file.trim_start_matches('*');
        if file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_string());
        }
    }
    None
}

/// Downloads and, when this copy came from a package, installs the
/// release.
fn install_release(
    asset: &Asset,
    target: &Path,
    version: &str,
    sums: Option<&Asset>,
    signature: Option<&Asset>,
) -> Result<Outcome, String> {
    install_release_with(asset, target, version, sums, signature, RELEASE_KEYS)
}

/// The body of [`install_release`], with the trusted keys as a parameter
/// so the whole download chain can be exercised with a test key.
fn install_release_with(
    asset: &Asset,
    target: &Path,
    version: &str,
    sums: Option<&Asset>,
    signature: Option<&Asset>,
    keys: &[&str],
) -> Result<Outcome, String> {
    // A release without a signed checksum table has no statement about
    // its bytes at all.  Older releases predate the signature, so they
    // are not installed automatically either: the window offers the
    // release page instead.  Checking this before the download keeps an
    // unverified file off the disk.
    let (Some(sums), Some(signature)) = (sums, signature) else {
        return Err(t("This release is not signed.").to_string());
    };
    let digest = download(asset, target)?;
    let table = http_get_bytes(&sums.url)?;
    let signature_bytes = http_get_bytes(&signature.url)?;
    if !verify_signature(&table, &signature_bytes, keys) {
        let _ = std::fs::remove_file(target);
        return Err(t("The checksum file signature is invalid").to_string());
    }
    let table = String::from_utf8(table)
        .map_err(|error| tr_format("Could not read the answer: %1", &[&error.to_string()]))?;
    let expected = checksum_for(&table, &asset.name)
        .ok_or_else(|| t("The release has no checksum for this package").to_string())?;
    if !digest.eq_ignore_ascii_case(&expected) {
        let _ = std::fs::remove_file(target);
        return Err(t("The downloaded file does not match its checksum").to_string());
    }
    if !installed_by_package_manager() {
        return Ok(Outcome::Saved(target.to_path_buf()));
    }
    check_package(target, version)?;
    match pkexec_install(target) {
        Ok(()) => Ok(Outcome::Installed),
        Err(Pkexec::Missing) => Ok(Outcome::Saved(target.to_path_buf())),
        Err(Pkexec::Failed(message)) => Err(message),
    }
}

/// Where the package of a release is kept while it is checked.
fn download_path(name: &str) -> PathBuf {
    let name = Path::new(name)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "zipbox.deb".to_string());
    std::env::temp_dir().join("zipbox-update").join(name)
}

// ---------------------------------------------------------------------------
// the window
// ---------------------------------------------------------------------------

/// The widgets of the update window, shared with the callbacks.
struct Widgets {
    window: gtk::Window,
    status: gtk::Label,
    /// One line under the status: what the buttons will do.
    note: gtk::Label,
    /// The heading of the notes; the box below it keeps its size.
    notes_title: gtk::Label,
    notes: gtk::TextView,
    spinner: gtk::Spinner,
    install: gtk::Button,
    open: gtk::Button,
    restart: gtk::Button,
    check_again: gtk::Button,
    release_page: gtk::LinkButton,
    /// The release the buttons work on, once the check has answered.
    release: RefCell<Option<Release>>,
    /// Where a downloaded package waits when it could not be installed.
    package: RefCell<Option<PathBuf>>,
}

/// Help ▸ Check for Updates...: opens the window and asks at once.
pub fn check(parent: &gtk::ApplicationWindow) {
    let widgets = build(parent);
    widgets.window.present();
    start_check(&widgets);
}

/// Asks the server again, resetting the window to its starting state.
fn start_check(widgets: &Rc<Widgets>) {
    widgets.status.set_text(&t("Checking for updates..."));
    // One line, shown from the start, so the note can change without
    // resizing the window.
    widgets.note.set_text(&t("Reading the release notes..."));
    widgets.note.set_visible(true);
    widgets.install.set_visible(false);
    widgets.open.set_visible(false);
    widgets.restart.set_visible(false);
    widgets.check_again.set_sensitive(false);
    widgets.spinner.start();
    widgets.release.replace(None);
    widgets.package.replace(None);

    let answer = widgets.clone();
    watch(fetch_release, move |result| {
        answer.spinner.stop();
        answer.check_again.set_sensitive(true);

        match result {
            Ok(release) => {
                if is_newer(&release.version, env!("CARGO_PKG_VERSION")) {
                    show_release(&answer, &release);
                } else {
                    show_newest(&answer, &release);
                }
            }
            Err(error) => {
                answer
                    .status
                    .set_text(&tr_format("Could not check for updates: %1", &[&error]));
                // Nothing was read: the line below the status must not
                // keep promising the notes.
                answer
                    .note
                    .set_text(&t("Try again, or open the Release Page."));
                let buffer = answer.notes.buffer();
                let empty = buffer
                    .text(&buffer.start_iter(), &buffer.end_iter(), true)
                    .trim()
                    .is_empty();
                if empty {
                    // Nothing was read, so the box must not talk about
                    // notes: it says what failed instead.
                    answer.notes_title.set_markup(&format!(
                        "<b>{}</b>",
                        glib::markup_escape_text(&t("Updates"))
                    ));
                    buffer.set_text(&t(
                        "The newest release could not be read from the project page.",
                    ));
                }
            }
        }
    });
}

/// The check of the start-up: silent unless there is something new.
pub fn check_in_background(parent: &gtk::ApplicationWindow) {
    let parent = parent.clone();
    watch(fetch_release, move |result| {
        let Ok(release) = result else {
            return;
        };
        if !is_newer(&release.version, env!("CARGO_PKG_VERSION")) {
            return;
        }
        let widgets = build(&parent);
        show_release(&widgets, &release);
        widgets.window.present();
    });
}

/// Runs `work` on a thread and `done` on the main loop with its result.
fn watch<T, Work, Done>(work: Work, done: Done)
where
    T: Send + 'static,
    Work: FnOnce() -> T + Send + 'static,
    Done: FnOnce(T) + 'static,
{
    crate::background::run(work, done);
}

/// Fills the window with a release that is newer than this program.
fn show_release(widgets: &Rc<Widgets>, release: &Release) {
    widgets.status.set_text(&tr_format(
        "zipbox %1 is available. You have %2.",
        &[&release.version, env!("CARGO_PKG_VERSION")],
    ));
    widgets.release_page.set_uri(&release.page);
    show_notes(widgets, release);
    widgets.release.replace(Some(release.clone()));

    // No signed checksum table means no statement about the package:
    // the window shows the release page instead of an install button.
    let signed = release.assets.iter().any(|asset| {
        asset.name.eq_ignore_ascii_case("SHA256SUMS")
            || asset.name.eq_ignore_ascii_case("SHA256SUMS.txt")
    }) && release
        .assets
        .iter()
        .any(|asset| asset.name.eq_ignore_ascii_case("SHA256SUMS.sig"));
    if !signed {
        widgets.install.set_visible(false);
        widgets.status.set_text(&t("This release is not signed."));
        widgets
            .note
            .set_text(&t("Open the Release Page to check it yourself."));
        widgets.note.set_visible(true);
        return;
    }

    // A sandboxed or single-file copy cannot install a .deb itself:
    // its package manager owns the file that is running.
    if in_flatpak() {
        widgets.install.set_visible(false);
        widgets.restart.set_visible(false);
        widgets.note.set_text(&t(
            "This copy is a Flatpak; update it in your software center.",
        ));
        widgets.note.set_visible(true);
        return;
    }
    if in_appimage() {
        widgets.install.set_label(&t("Download Package"));
        widgets.note.set_text(&t(
            "This is an AppImage; the package is only downloaded. Replace the running file yourself.",
        ));
        widgets.note.set_visible(true);
        return;
    }
    if in_snap() {
        widgets.open.set_visible(false);
        widgets.restart.set_visible(false);
        widgets.install.set_label(&t("Open App Center"));
        widgets.install.set_visible(true);
        widgets.note.set_text(&t(
            "This copy is a snap; the App Center installs the new version.",
        ));
        widgets.note.set_visible(true);
        return;
    }

    match release.package() {
        Some(_) => {
            // A copy outside the package manager only downloads: apt-get
            // would not know the file it was given is the running program.
            let from_package = installed_by_package_manager();
            let (label, note) = if from_package {
                (
                    t("Download and Install"),
                    t("The package is downloaded and installed after the administrator password is asked."),
                )
            } else {
                (
                    t("Download Package"),
                    t("The package is only downloaded; install it with your package manager."),
                )
            };
            widgets.install.set_label(&label);
            widgets.install.set_visible(true);
            widgets.note.set_text(&note);
            widgets.note.set_visible(true);
        }
        None => {
            // No package for this architecture (yet): the release page
            // is the way to get something to install.
            widgets.install.set_visible(false);
            widgets.note.set_text(&t(
                "This release has no package for this system. Use the Release Page.",
            ));
            widgets.note.set_visible(true);
        }
    }
}

/// The language a notes line introduces: `<!-- lang:zh_CN -->`.
fn notes_marker(line: &str) -> Option<&str> {
    let inner = line
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    inner.strip_prefix("lang:").map(str::trim)
}

/// The part of the release notes that speaks `language`.
///
/// A release body may hold several translations, each introduced by a
/// line such as `<!-- lang:zh_CN -->`.  Only the Simplified Chinese
/// interface shows the Chinese section; every other language shows
/// English, whatever sections the body carries.  A body without markers
/// is returned as it is, so releases written before the markers existed
/// keep working.  Text above the first marker (a title, say) is kept in
/// every section.
pub fn notes_for(notes: &str, language: Language) -> String {
    let mut sections: Vec<(Language, String)> = Vec::new();
    let mut preamble = String::new();
    let mut current: Option<(Language, String)> = None;
    for line in notes.lines() {
        match notes_marker(line) {
            Some(code) => {
                if let Some(section) = current.take() {
                    sections.push(section);
                }
                current = Some((Language::from_code(code), String::new()));
            }
            None => match current.as_mut() {
                Some((_, text)) => {
                    text.push_str(line);
                    text.push('\n');
                }
                None => {
                    preamble.push_str(line);
                    preamble.push('\n');
                }
            },
        }
    }
    if let Some(section) = current.take() {
        sections.push(section);
    }
    if sections.is_empty() {
        return notes.to_string();
    }
    let wanted = if language == Language::ZhCn {
        Language::ZhCn
    } else {
        Language::En
    };
    let index = sections
        .iter()
        .position(|(have, _)| *have == wanted)
        .or_else(|| sections.iter().position(|(have, _)| *have == Language::En))
        .unwrap_or(0);
    let text = sections[index].1.trim();
    let preamble = preamble.trim();
    match (preamble.is_empty(), text.is_empty()) {
        (true, _) => text.to_string(),
        (false, true) => preamble.to_string(),
        (false, false) => format!("{preamble}\n\n{text}"),
    }
}

/// Fills the notes area, which is always on screen: its height must not
/// change, or the window would grow after it has been placed.
fn show_notes(widgets: &Rc<Widgets>, release: &Release) {
    widgets.notes_title.set_markup(&format!(
        "<b>{}</b>",
        glib::markup_escape_text(&tr_format(
            "Release notes for zipbox %1",
            &[&release.version],
        ))
    ));
    let notes = if release.notes.trim().is_empty() {
        t("This release has no notes.")
    } else {
        notes_for(&release.notes, current())
    };
    widgets.notes.buffer().set_text(&notes);
}

fn show_newest(widgets: &Rc<Widgets>, release: &Release) {
    widgets.status.set_text(&tr_format(
        "You have the newest version (%1).",
        &[env!("CARGO_PKG_VERSION")],
    ));
    // The notes of the newest release stay on screen: they describe the
    // version that is running, and the window keeps one size.
    show_notes(widgets, release);
    widgets
        .release_page
        .set_uri(&format!("{}/releases", release.project));
    widgets.install.set_visible(false);
    widgets.open.set_visible(false);
    widgets.restart.set_visible(false);
    widgets.note.set_text(&t("There is nothing to install."));
    widgets.note.set_visible(true);
}

/// Centers the window once its size has settled.
///
/// The size follows the content: it is still 1x1 when the map signal runs,
/// and it changes when the answer fills the notes in or the buttons change.
/// The position is therefore set only after two polls agree on the size, or
/// after half a second at the latest.
fn settle(window: &gtk::Window, parent: &gtk::ApplicationWindow) {
    let window = window.clone();
    let parent = parent.clone();
    let last = std::rc::Rc::new(std::cell::Cell::new((0, 0)));
    let tries = std::rc::Rc::new(std::cell::Cell::new(0));
    let _ = glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        tries.set(tries.get() + 1);
        let size = window
            .surface()
            .map(|surface| (surface.width(), surface.height()))
            .unwrap_or((0, 0));
        let settled = size == last.replace(size) && size.0 > 1 && size.1 > 1;
        if settled || tries.get() >= 10 {
            center(&window, Some(&parent));
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

/// Puts the window in the middle of the parent window, like About.
///
/// GTK4 leaves the placement to the window manager.  When there is none
/// (a bare X server, a tiling session) the window would sit in a corner,
/// so on X11 the position is set directly.  The call goes through GDK's
/// own X connection, so no extra connection is opened and closed behind
/// GTK's back, and the libraries are found at run time, which keeps the
/// program free of an X11 build dependency.  Without a parent, or when
/// the parent has no X11 window, the monitor is used instead.
fn center(window: &gtk::Window, parent: Option<&gtk::ApplicationWindow>) {
    use glib::translate::ToGlibPtr;

    let Some(surface) = window.surface() else {
        return;
    };
    let display = gtk::prelude::RootExt::display(window);
    if display.type_().name() != "GdkX11Display" {
        return;
    }
    let Some(monitor) = display.monitor_at_surface(&surface) else {
        return;
    };
    let geometry = monitor.geometry();
    let (width, height) = (surface.width(), surface.height());
    if width <= 1 || height <= 1 {
        return;
    }
    // The monitor is measured in logical pixels, the X server counts the
    // pixels of the screen itself.
    let scale = monitor.scale_factor().max(1);
    let bounds = (
        geometry.x() * scale,
        geometry.y() * scale,
        geometry.width() * scale,
        geometry.height() * scale,
    );
    let size = (width * scale, height * scale);
    let mut anchor = bounds;

    type GetXid = unsafe extern "C" fn(*mut std::ffi::c_void) -> libc::c_ulong;
    type GetXdisplay = unsafe extern "C" fn(*mut std::ffi::c_void) -> *mut std::ffi::c_void;
    type DefaultRoot = unsafe extern "C" fn(*mut std::ffi::c_void) -> libc::c_ulong;
    type Translate = unsafe extern "C" fn(
        *mut std::ffi::c_void,
        libc::c_ulong,
        libc::c_ulong,
        libc::c_int,
        libc::c_int,
        *mut libc::c_int,
        *mut libc::c_int,
        *mut libc::c_ulong,
    ) -> libc::c_int;
    type MoveWindow = unsafe extern "C" fn(
        *mut std::ffi::c_void,
        libc::c_ulong,
        libc::c_int,
        libc::c_int,
    ) -> libc::c_int;

    unsafe {
        // GDK4 lives in libgtk-4, which the program loads as a private
        // dependency; a plain dlsym() search of the global scope does not
        // see it, so the library is opened by name and kept.
        let gtk_lib = libc::dlopen(c"libgtk-4.so.1".as_ptr(), libc::RTLD_LAZY);
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY);
        if gtk_lib.is_null() || lib.is_null() {
            return;
        }
        let (Some(get_xid), Some(get_xdisplay), Some(move_window)) = (
            lookup::<GetXid>(gtk_lib, c"gdk_x11_surface_get_xid"),
            lookup::<GetXdisplay>(gtk_lib, c"gdk_x11_display_get_xdisplay"),
            lookup::<MoveWindow>(lib, c"XMoveWindow"),
        ) else {
            return;
        };
        let surface_ptr: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
        let display_ptr: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
        let xid = get_xid(surface_ptr.cast());
        let x_display = get_xdisplay(display_ptr.cast());
        if xid == 0 || x_display.is_null() {
            return;
        }

        // The app window is where the dialog belongs; the monitor is only
        // the fallback.  The parent's position is not exposed by GDK4, so
        // it is asked of the X server.
        if let Some(parent) = parent.and_then(|parent| parent.surface()) {
            let parent_ptr: *mut gtk::gdk::ffi::GdkSurface = parent.to_glib_none().0;
            let parent_xid = get_xid(parent_ptr.cast());
            let root = lookup::<DefaultRoot>(lib, c"XDefaultRootWindow")
                .map(|default_root| default_root(x_display))
                .unwrap_or(0);
            let (mut parent_x, mut parent_y) = (0, 0);
            let mut child = 0;
            let translated = lookup::<Translate>(lib, c"XTranslateCoordinates")
                .map(|translate| {
                    translate(
                        x_display,
                        parent_xid,
                        root,
                        0,
                        0,
                        &mut parent_x,
                        &mut parent_y,
                        &mut child,
                    )
                })
                .unwrap_or(0);
            if translated != 0 && parent_xid != 0 {
                anchor = (
                    parent_x,
                    parent_y,
                    parent.width() * scale,
                    parent.height() * scale,
                );
            }
        }

        // A parent that sits at the edge of the screen must not push the
        // dialog out of it.
        let (x, y) = centered_in(anchor, size, bounds);
        move_window(x_display, xid, x, y);
    }
}

/// The top-left corner that centers `size` in `anchor`, kept inside
/// `bounds` so that a window at the edge of the screen stays visible.
fn centered_in(
    anchor: (i32, i32, i32, i32),
    size: (i32, i32),
    bounds: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (anchor_x, anchor_y, anchor_width, anchor_height) = anchor;
    let (width, height) = size;
    let (left, top, bounds_width, bounds_height) = bounds;
    let x = anchor_x + (anchor_width - width) / 2;
    let y = anchor_y + (anchor_height - height) / 2;
    (
        x.clamp(left, (left + bounds_width - width).max(left)),
        y.clamp(top, (top + bounds_height - height).max(top)),
    )
}

/// A run-time symbol, `None` when the library does not have it.
unsafe fn lookup<T: Copy>(library: *mut std::ffi::c_void, name: &std::ffi::CStr) -> Option<T> {
    let symbol = libc::dlsym(library, name.as_ptr());
    (!symbol.is_null()).then(|| std::mem::transmute_copy(&symbol))
}

/// Builds the window and wires its buttons.
fn build(parent: &gtk::ApplicationWindow) -> Rc<Widgets> {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .title(t("Check for Updates"))
        .default_width(640)
        .build();

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 10);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let heading = gtk::Label::new(None);
    heading.set_markup(&format!(
        "<big><b>{}</b></big>",
        glib::markup_escape_text(&t("Check for Updates"))
    ));
    heading.set_xalign(0.0);
    outer.append(&heading);

    let installed = gtk::Label::new(Some(&tr_format(
        "Installed version: %1",
        &[env!("CARGO_PKG_VERSION")],
    )));
    installed.set_xalign(0.0);
    installed.add_css_class("dim-label");
    outer.append(&installed);

    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.set_selectable(true);
    status.set_margin_top(6);
    outer.append(&status);

    let note = gtk::Label::new(None);
    note.set_xalign(0.0);
    note.set_wrap(true);
    note.add_css_class("dim-label");
    note.set_visible(false);
    outer.append(&note);

    let notes_title = gtk::Label::new(None);
    notes_title.set_markup(&format!(
        "<b>{}</b>",
        glib::markup_escape_text(&t("Release notes"))
    ));
    notes_title.set_xalign(0.0);
    notes_title.set_margin_top(6);
    outer.append(&notes_title);

    let notes = gtk::TextView::new();
    notes.set_editable(false);
    notes.set_cursor_visible(false);
    notes.set_can_focus(false);
    notes.set_wrap_mode(gtk::WrapMode::WordChar);
    notes.set_left_margin(10);
    notes.set_right_margin(10);
    notes.set_top_margin(8);
    notes.set_bottom_margin(8);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(220)
        .vexpand(true)
        .child(&notes)
        .build();
    scroll.add_css_class("frame");
    outer.append(&scroll);

    let spinner = gtk::Spinner::new();

    let install = gtk::Button::with_label(&t("Download and Install"));
    install.add_css_class("suggested-action");
    install.set_visible(false);

    let open = gtk::Button::with_label(&t("Open Package"));
    open.set_visible(false);

    let restart = gtk::Button::with_label(&t("Restart Now"));
    restart.add_css_class("suggested-action");
    restart.set_visible(false);

    let check_again = gtk::Button::with_label(&t("Check Again"));

    let release_page = gtk::LinkButton::with_label(
        &format!("{}/releases", default_project()),
        &t("Release Page"),
    );

    let close = gtk::Button::with_label(&t("Close"));

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    buttons.append(&spinner);
    buttons.append(&spacer);
    buttons.append(&release_page);
    buttons.append(&check_again);
    buttons.append(&restart);
    buttons.append(&open);
    buttons.append(&install);
    buttons.append(&close);
    outer.append(&buttons);

    window.set_child(Some(&outer));
    window.set_default_widget(Some(&close));

    let widgets = Rc::new(Widgets {
        window: window.clone(),
        status,
        note,
        notes_title,
        notes,
        spinner,
        install: install.clone(),
        open: open.clone(),
        restart: restart.clone(),
        check_again: check_again.clone(),
        release_page,
        release: RefCell::new(None),
        package: RefCell::new(None),
    });

    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    {
        let widgets = widgets.clone();
        install.connect_clicked(move |_| {
            if in_snap() {
                open_app_center();
            } else {
                start_install(&widgets);
            }
        });
    }
    {
        let widgets = widgets.clone();
        open.connect_clicked(move |_| {
            if let Some(path) = widgets.package.borrow().as_ref() {
                let _ = Command::new("xdg-open").arg(path).spawn();
            }
        });
    }
    {
        let widgets = widgets.clone();
        check_again.connect_clicked(move |_| start_check(&widgets));
    }
    {
        // The new binary is in place; a fresh process reads it.
        let window = window.clone();
        restart.connect_clicked(move |_| {
            window.close();
            crate::app::relaunch();
        });
    }
    {
        // Placed once, when the window is first shown; moving it later by
        // hand must stay possible.
        let centered = std::rc::Rc::new(std::cell::Cell::new(false));
        let parent = parent.clone();
        window.connect_map(move |window| {
            if !centered.replace(true) {
                // The surface still has its 1x1 size while the map signal
                // runs; the size of the real window arrives a moment later.
                settle(window, &parent);
            }
        });
    }
    {
        let window = window.clone();
        let keys = gtk::EventControllerKey::new();
        {
            let window = window.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    window.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        window.add_controller(keys);
    }

    widgets
}

/// Downloads and installs the release shown in the window.
fn start_install(widgets: &Rc<Widgets>) {
    let Some(release) = widgets.release.borrow().clone() else {
        return;
    };
    let Some(asset) = release.package().cloned() else {
        return;
    };
    let target = download_path(&asset.name);
    let version = release.version.clone();
    let sums = release
        .assets
        .iter()
        .find(|candidate| {
            candidate.name.eq_ignore_ascii_case("SHA256SUMS")
                || candidate.name.eq_ignore_ascii_case("SHA256SUMS.txt")
        })
        .cloned();
    let signature = release
        .assets
        .iter()
        .find(|candidate| candidate.name.eq_ignore_ascii_case("SHA256SUMS.sig"))
        .cloned();

    widgets.install.set_sensitive(false);
    widgets.check_again.set_sensitive(false);
    widgets.spinner.start();
    widgets.status.set_text(&t("Downloading the update..."));

    let answer = widgets.clone();
    watch(
        move || install_release(&asset, &target, &version, sums.as_ref(), signature.as_ref()),
        move |result| {
            answer.spinner.stop();
            answer.check_again.set_sensitive(true);
            match result {
                Ok(Outcome::Installed) => {
                    answer.status.set_text(&tr_format(
                        "zipbox %1 is installed. Restart it to use the new version.",
                        &[&release.version],
                    ));
                    answer.note.set_text(&t("Restart to use the new version."));
                    answer.note.set_visible(true);
                    answer.install.set_visible(false);
                    answer.restart.set_visible(true);
                }
                Ok(Outcome::Saved(path)) => {
                    answer.status.set_text(&tr_format(
                        "The update was downloaded to %1. Install it with your package manager.",
                        &[&path.display().to_string()],
                    ));
                    answer.install.set_visible(false);
                    answer.package.replace(Some(path));
                    answer.open.set_visible(true);
                }
                Err(error) => {
                    answer
                        .status
                        .set_text(&tr_format("The update failed: %1", &[&error]));
                    answer.install.set_sensitive(true);
                }
            }
        },
    );
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

/// A JSON value, enough for the release API.
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn field(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Json::Text(text) => Some(text),
            _ => None,
        }
    }

    fn list(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// Parses a whole JSON document; `None` when it is not valid.
fn parse_json(text: &str) -> Option<Json> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        at: 0,
    };
    parser.space();
    let value = parser.value()?;
    parser.space();
    (parser.at == parser.bytes.len()).then_some(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn take(&mut self, byte: u8) -> Option<()> {
        (self.peek()? == byte).then(|| self.at += 1)
    }

    fn value(&mut self) -> Option<Json> {
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Text),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn literal(&mut self, text: &str, value: Json) -> Option<Json> {
        if self.bytes[self.at..].starts_with(text.as_bytes()) {
            self.at += text.len();
            Some(value)
        } else {
            None
        }
    }

    fn object(&mut self) -> Option<Json> {
        self.take(b'{')?;
        let mut fields = Vec::new();
        self.space();
        if self.peek()? == b'}' {
            self.at += 1;
            return Some(Json::Object(fields));
        }
        loop {
            self.space();
            let key = self.string()?;
            self.space();
            self.take(b':')?;
            self.space();
            fields.push((key, self.value()?));
            self.space();
            match self.peek()? {
                b',' => self.at += 1,
                b'}' => {
                    self.at += 1;
                    return Some(Json::Object(fields));
                }
                _ => return None,
            }
        }
    }

    fn array(&mut self) -> Option<Json> {
        self.take(b'[')?;
        let mut items = Vec::new();
        self.space();
        if self.peek()? == b']' {
            self.at += 1;
            return Some(Json::Array(items));
        }
        loop {
            self.space();
            items.push(self.value()?);
            self.space();
            match self.peek()? {
                b',' => self.at += 1,
                b']' => {
                    self.at += 1;
                    return Some(Json::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.take(b'"')?;
        let mut out = String::new();
        loop {
            let byte = self.peek()?;
            self.at += 1;
            match byte {
                b'"' => return Some(out),
                b'\\' => {
                    let escape = self.peek()?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(char::from_u32(self.hex4()?)?),
                        _ => return None,
                    }
                }
                _ => {
                    let start = self.at - 1;
                    let width = match byte {
                        0x00..=0x7f => 1,
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => return None,
                    };
                    let end = start + width;
                    out.push_str(std::str::from_utf8(self.bytes.get(start..end)?).ok()?);
                    self.at = end;
                }
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let byte = self.peek()?;
            self.at += 1;
            value = value * 16 + char::from(byte).to_digit(16)?;
        }
        Some(value)
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        ) {
            self.at += 1;
        }
        let text = std::str::from_utf8(self.bytes.get(start..self.at)?).ok()?;
        text.parse().ok().map(Json::Number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "id": 1,
        "tag_name": "v2.1.0",
        "name": "zipbox 2.1.0",
        "body": "Fixes \"one\" thing.\nAnd another.",
        "assets": [
            {"name": "zipbox_2.1.0-1_amd64.deb", "browser_download_url": "https://example.test/a.deb"},
            {"name": "v2.1.0.tar.gz", "browser_download_url": "https://example.test/s.tar.gz"}
        ]
    }"#;

    #[test]
    fn reads_the_release() {
        let release = Release::from_json(&parse_json(SAMPLE).unwrap(), MIRRORS[0].project).unwrap();
        assert_eq!(release.version, "2.1.0");
        assert_eq!(release.tag, "v2.1.0");
        assert_eq!(release.name, "zipbox 2.1.0");
        assert_eq!(release.notes, "Fixes \"one\" thing.\nAnd another.");
        assert_eq!(
            release.page,
            "https://gitee.com/syukugai/zipbox/releases/tag/v2.1.0"
        );
        assert_eq!(release.assets.len(), 2);
    }

    #[test]
    fn notes_use_unix_line_endings() {
        let json = r#"{"tag_name": "v2.2.0", "body": "One\r\nTwo\rThree"}"#;
        let release = Release::from_json(&parse_json(json).unwrap(), MIRRORS[0].project).unwrap();
        assert_eq!(release.notes, "One\nTwo\nThree");
    }

    #[test]
    fn the_page_follows_the_mirror() {
        let release = Release::from_json(&parse_json(SAMPLE).unwrap(), MIRRORS[1].project).unwrap();
        assert_eq!(
            release.page,
            "https://github.com/syukugai/zipbox/releases/tag/v2.1.0"
        );
        assert_eq!(release.project, "https://github.com/syukugai/zipbox");
    }

    #[test]
    fn update_check_knows_both_mirrors() {
        assert_eq!(MIRRORS.len(), 2);
        assert!(MIRRORS[0].api.contains("gitee.com"));
        assert!(MIRRORS[1].api.contains("github.com"));
        for mirror in MIRRORS {
            assert!(mirror.project.starts_with("https://"));
            assert_eq!(mirror.issues, format!("{}/issues", mirror.project));
        }
    }

    #[test]
    fn a_failed_mirror_does_not_stop_the_check() {
        let sources = vec![
            ("https://example.test/fail".to_string(), MIRRORS[0].project),
            ("https://example.test/ok".to_string(), MIRRORS[1].project),
        ];
        let answer = ask_mirrors(sources, 0, |api, project| {
            if api.ends_with("/ok") {
                Release::from_json(&parse_json(SAMPLE).unwrap(), project)
                    .ok_or_else(|| "unexpected answer".to_string())
            } else {
                Err("offline".to_string())
            }
        })
        .unwrap();
        assert_eq!(answer.version, "2.1.0");
        assert_eq!(answer.project, "https://github.com/syukugai/zipbox");
    }

    #[test]
    fn the_preferred_mirror_wins_when_both_work() {
        let sources = vec![
            ("https://example.test/gitee".to_string(), MIRRORS[0].project),
            (
                "https://example.test/github".to_string(),
                MIRRORS[1].project,
            ),
        ];
        let make = |project: &str| {
            Release::from_json(&parse_json(SAMPLE).unwrap(), project)
                .ok_or_else(|| "unexpected answer".to_string())
        };
        // The preferred answer is slower but still inside the grace
        // period; it must win over the faster other mirror.
        let answer = ask_mirrors(sources.clone(), 0, move |api, project| {
            if api.ends_with("/gitee") {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            make(project)
        })
        .unwrap();
        assert_eq!(answer.project, "https://gitee.com/syukugai/zipbox");
        // A fast fallback is used when the preferred mirror is unreachable.
        let answer = ask_mirrors(sources, 0, |api, project| {
            if api.ends_with("/gitee") {
                Err("offline".to_string())
            } else {
                Release::from_json(&parse_json(SAMPLE).unwrap(), project)
                    .ok_or_else(|| "unexpected answer".to_string())
            }
        })
        .unwrap();
        assert_eq!(answer.project, "https://github.com/syukugai/zipbox");
    }

    #[test]
    fn every_failed_mirror_is_reported() {
        let sources = vec![
            ("https://example.test/a".to_string(), MIRRORS[0].project),
            ("https://example.test/b".to_string(), MIRRORS[1].project),
        ];
        let error = ask_mirrors(sources, 0, |_, _| Err("offline".to_string())).unwrap_err();
        assert!(error.contains("offline"));
    }

    #[test]
    fn picks_the_package_of_the_machine() {
        let release = Release::from_json(&parse_json(SAMPLE).unwrap(), MIRRORS[0].project).unwrap();
        let asset = release.package_for("amd64").unwrap();
        assert_eq!(asset.name, "zipbox_2.1.0-1_amd64.deb");
        assert!(release.package_for("arm64").is_none());
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("2.1.0", "2.0.3"));
        assert!(is_newer("v2.10.0", "2.9.9"));
        assert!(is_newer("2.1", "2.0.9"));
        assert!(!is_newer("2.0.3", "2.0.3"));
        assert!(!is_newer("2.0.2", "2.0.3"));
        assert!(!is_newer("2.1.0-beta", "2.1.0"));
        assert!(is_newer("2.1.0", "2.1.0-beta"));
    }

    #[test]
    fn rejects_broken_json() {
        assert!(parse_json("{\"a\": }").is_none());
        assert!(parse_json("").is_none());
        assert!(parse_json("{\"a\": 1} trailing").is_none());
    }

    #[test]
    fn reads_escapes_and_utf8() {
        let json = parse_json(r#"{"text": "a\nb\u00e9 中文"}"#).unwrap();
        assert_eq!(json.field("text").unwrap().text().unwrap(), "a\nbé 中文");
    }

    #[test]
    fn notes_pick_the_language_of_the_interface() {
        let notes = "<!-- lang:en -->\nNew\n<!-- lang:zh_CN -->\n新增\n";
        assert_eq!(notes_for(notes, Language::En), "New");
        assert_eq!(notes_for(notes, Language::ZhCn), "新增");
        assert_eq!(notes_for(notes, Language::ZhHk), "New");
        assert_eq!(notes_for(notes, Language::ZhTw), "New");
        assert_eq!(notes_for(notes, Language::Ru), "New");
    }

    #[test]
    fn notes_without_markers_are_shown_as_they_are() {
        let notes = "Just one language.\n";
        assert_eq!(notes_for(notes, Language::Ru), notes);
    }

    #[test]
    fn notes_keep_the_text_above_the_markers() {
        let notes = "zipbox 2.3.0\n\n<!-- lang:en -->\nNew\n<!-- lang:zh_CN -->\n新增";
        assert_eq!(notes_for(notes, Language::ZhCn), "zipbox 2.3.0\n\n新增");
        assert_eq!(notes_for(notes, Language::En), "zipbox 2.3.0\n\nNew");
    }

    #[test]
    fn notes_fall_back_to_the_first_section() {
        let notes = "<!-- lang:de -->\nNeu";
        assert_eq!(notes_for(notes, Language::Fr), "Neu");
    }

    #[test]
    fn only_simplified_chinese_shows_the_chinese_notes() {
        let notes = "<!-- lang:en -->\nEnglish\n<!-- lang:zh_CN -->\n简体\n<!-- lang:zh_TW -->\n繁體\n<!-- lang:de -->\nDeutsch";
        assert_eq!(notes_for(notes, Language::ZhCn), "简体");
        assert_eq!(notes_for(notes, Language::ZhHk), "English");
        assert_eq!(notes_for(notes, Language::ZhTw), "English");
        assert_eq!(notes_for(notes, Language::De), "English");
        assert_eq!(notes_for(notes, Language::En), "English");
    }

    #[test]
    fn the_dialog_sits_in_the_middle_of_the_app_window() {
        let parent = (100, 100, 800, 600);
        let screen = (0, 0, 1920, 1080);
        assert_eq!(centered_in(parent, (400, 300), screen), (300, 250));
    }

    #[test]
    fn the_dialog_stays_on_the_monitor() {
        // A parent at the left edge: the dialog must not hang off it.
        let parent = (-200, -100, 600, 400);
        let screen = (0, 0, 1280, 1024);
        assert_eq!(centered_in(parent, (400, 300), screen), (0, 0));
        // A dialog larger than the parent is still kept on the monitor.
        let parent = (1200, 900, 300, 200);
        let screen = (0, 0, 1280, 1024);
        assert_eq!(centered_in(parent, (800, 600), screen), (480, 424));
    }

    #[test]
    fn reads_a_sha256sums_file() {
        let table = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  zipbox_2.4.0-1_amd64.deb\n";
        assert_eq!(
            checksum_for(table, "zipbox_2.4.0-1_amd64.deb").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(checksum_for(table, "other.deb").is_none());
    }

    #[test]
    fn a_short_hash_is_not_accepted() {
        let table = "abc  zipbox_2.4.0-1_amd64.deb\n";
        assert!(checksum_for(table, "zipbox_2.4.0-1_amd64.deb").is_none());
    }

    #[test]
    fn http_get_reads_a_local_answer() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                )
                .unwrap();
        });
        let body = http_get(&format!("http://{address}/")).unwrap();
        assert_eq!(body, "hello");
        server.join().unwrap();
    }

    #[test]
    fn a_release_without_a_signature_table_is_refused_before_downloading() {
        let base = std::env::temp_dir().join(format!("zs-unsigned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // The URLs are never reached: the missing signature is found
        // before the package is downloaded, so no unverified file lands
        // on the disk.
        let asset = Asset {
            name: "package.deb".to_string(),
            url: "http://127.0.0.1:1/package".to_string(),
        };
        let sums = Asset {
            name: "SHA256SUMS".to_string(),
            url: "http://127.0.0.1:1/sums".to_string(),
        };

        // No table at all: an old release or an attacker who removed it.
        let result = install_release_with(&asset, &base.join("a.deb"), "2.4.0", None, None, &[]);
        assert!(result.is_err());
        assert!(!base.join("a.deb").is_file());

        // A table without its signature: equally unsigned.
        let result =
            install_release_with(&asset, &base.join("b.deb"), "2.4.0", Some(&sums), None, &[]);
        assert!(result.is_err());
        assert!(!base.join("b.deb").is_file());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn signature_verification_uses_the_public_key() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let public = signing.verifying_key().to_bytes();
        let hex: String = public.iter().map(|byte| format!("{byte:02x}")).collect();
        let signature = signing.sign(b"the table").to_bytes();
        assert!(verify_signature(b"the table", &signature, &[&hex]));
        assert!(!verify_signature(b"another table", &signature, &[&hex]));
    }

    #[test]
    fn the_embedded_key_is_valid_hex() {
        assert!(decode_key(RELEASE_KEYS[0]).is_some());
    }

    #[test]
    fn the_embedded_key_verifies_a_known_signature() {
        let signature = "d951278a0f4af7447a45286ccd69454e9da0b4885d4a46482f8ad0e39d6cb31fd85aa2f3c1f97b6e4972d3ba47358edf25d09d702b6d1fabcf0c6b8e4126180f";
        let bytes: Vec<u8> = (0..signature.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&signature[index..index + 2], 16).unwrap())
            .collect();
        assert!(verify_signature(b"test table\n", &bytes, RELEASE_KEYS));
    }

    /// Hex, the way `RELEASE_KEYS` stores public keys.
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A tiny HTTP server for `routes`: one accepted connection per
    /// entry, answered with the body matching the request path.
    fn serve(routes: Vec<(String, Vec<u8>)>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..routes.len() {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 2048];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body) = match routes.iter().find(|(route, _)| route == &path) {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let answer = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(answer.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        (format!("http://{address}"), server)
    }

    /// The `SHA256SUMS` line 7-Zip's `sha256sum` would write for a file.
    fn signed_table(package: &[u8], name: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(package);
        let digest = format!("{:x}", hasher.finalize());
        format!("{digest}  {name}\n")
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_download_chain_verifies_signature_and_hash() {
        use ed25519_dalek::{Signer, SigningKey};

        let package = b"pretend this is a Debian package".to_vec();
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = hex(&signing.verifying_key().to_bytes());
        let table = signed_table(&package, "package.deb");
        let signature = signing.sign(table.as_bytes()).to_bytes();

        let (base, server) = serve(vec![
            ("/package".to_string(), package.clone()),
            ("/sums".to_string(), table.into_bytes()),
            ("/signature".to_string(), signature.to_vec()),
        ]);
        let dir = scratch_dir("update-chain");
        let target = dir.join("package.deb");
        let asset = Asset {
            name: "package.deb".to_string(),
            url: format!("{base}/package"),
        };
        let sums = Asset {
            name: "SHA256SUMS".to_string(),
            url: format!("{base}/sums"),
        };
        let signature = Asset {
            name: "SHA256SUMS.sig".to_string(),
            url: format!("{base}/signature"),
        };

        let outcome = install_release_with(
            &asset,
            &target,
            "2.4.0",
            Some(&sums),
            Some(&signature),
            &[&key],
        )
        .expect("the signed chain should verify");
        assert!(matches!(outcome, Outcome::Saved(_)));
        assert_eq!(std::fs::read(&target).unwrap(), package);

        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_package_that_does_not_match_the_signed_hash_is_removed() {
        use ed25519_dalek::{Signer, SigningKey};

        let package = b"the bytes that were served".to_vec();
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = hex(&signing.verifying_key().to_bytes());
        let table = signed_table(b"the bytes that were promised", "package.deb");
        let signature = signing.sign(table.as_bytes()).to_bytes();

        let (base, server) = serve(vec![
            ("/package".to_string(), package),
            ("/sums".to_string(), table.into_bytes()),
            ("/signature".to_string(), signature.to_vec()),
        ]);
        let dir = scratch_dir("update-mismatch");
        let target = dir.join("package.deb");
        let result = install_release_with(
            &Asset {
                name: "package.deb".to_string(),
                url: format!("{base}/package"),
            },
            &target,
            "2.4.0",
            Some(&Asset {
                name: "SHA256SUMS".to_string(),
                url: format!("{base}/sums"),
            }),
            Some(&Asset {
                name: "SHA256SUMS.sig".to_string(),
                url: format!("{base}/signature"),
            }),
            &[&key],
        );

        assert!(result.is_err());
        assert!(!target.is_file(), "the mismatching file was kept");
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_checksum_table_that_was_edited_after_signing_is_removed() {
        use ed25519_dalek::{Signer, SigningKey};

        let package = b"same bytes".to_vec();
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = hex(&signing.verifying_key().to_bytes());
        let signed = signed_table(&package, "package.deb");
        let signature = signing.sign(signed.as_bytes()).to_bytes();
        // The table the client gets says the same hash for a different
        // name, so it is still well formed but no longer the signed one.
        let served = signed.replace("package.deb", "other.deb");

        let (base, server) = serve(vec![
            ("/package".to_string(), package),
            ("/sums".to_string(), served.into_bytes()),
            ("/signature".to_string(), signature.to_vec()),
        ]);
        let dir = scratch_dir("update-tampered-table");
        let target = dir.join("package.deb");
        let result = install_release_with(
            &Asset {
                name: "package.deb".to_string(),
                url: format!("{base}/package"),
            },
            &target,
            "2.4.0",
            Some(&Asset {
                name: "SHA256SUMS".to_string(),
                url: format!("{base}/sums"),
            }),
            Some(&Asset {
                name: "SHA256SUMS.sig".to_string(),
                url: format!("{base}/signature"),
            }),
            &[&key],
        );

        assert!(result.is_err());
        assert!(!target.is_file(), "the file was kept after a bad signature");
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_accepts_every_listed_key_and_requires_the_signer() {
        use ed25519_dalek::{Signer, SigningKey};

        let old = SigningKey::from_bytes(&[7u8; 32]);
        let new = SigningKey::from_bytes(&[9u8; 32]);
        let old_key = hex(&old.verifying_key().to_bytes());
        let new_key = hex(&new.verifying_key().to_bytes());
        let table = b"2.5.0 checksums";

        let old_signature = old.sign(table).to_bytes();
        let new_signature = new.sign(table).to_bytes();

        // Before the rotation only the old key is listed.
        assert!(verify_signature(table, &old_signature, &[&old_key]));
        assert!(!verify_signature(table, &new_signature, &[&old_key]));

        // During it both keys are listed: the new release is signed with
        // the old key but already carries the next public key.
        assert!(verify_signature(
            table,
            &old_signature,
            &[&old_key, &new_key]
        ));
        assert!(verify_signature(
            table,
            &new_signature,
            &[&old_key, &new_key]
        ));

        // Afterwards only the new key is listed, and the old one stops
        // being accepted.
        assert!(verify_signature(table, &new_signature, &[&new_key]));
        assert!(!verify_signature(table, &old_signature, &[&new_key]));
    }

    #[test]
    fn a_broken_key_entry_does_not_hide_a_valid_one() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let valid = hex(&signing.verifying_key().to_bytes());
        let signature = signing.sign(b"table").to_bytes();
        let zeros = "00".repeat(32);

        for keys in [
            vec!["not-a-key".to_string(), valid.clone()],
            vec![String::new(), valid.clone()],
            vec!["zz".repeat(32), valid.clone()],
            vec![zeros, valid.clone()],
            vec![valid[..62].to_string(), valid.clone()],
        ] {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            assert!(
                verify_signature(b"table", &signature, &keys),
                "a valid key after {keys:?} was not reached"
            );
        }
    }

    #[test]
    fn a_signature_must_be_64_bytes() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = hex(&signing.verifying_key().to_bytes());
        let signature = signing.sign(b"table").to_bytes();

        assert!(verify_signature(b"table", &signature, &[&key]));
        assert!(!verify_signature(b"table", &signature[..63], &[&key]));
        assert!(!verify_signature(b"table", &[], &[&key]));
        let mut long = signature.to_vec();
        long.push(0);
        assert!(!verify_signature(b"table", &long, &[&key]));
    }

    #[test]
    fn every_embedded_key_is_valid_hex() {
        assert!(!RELEASE_KEYS.is_empty());
        for key in RELEASE_KEYS {
            assert!(decode_key(key).is_some(), "{key} is not a 32-byte key");
        }
    }

    /// The real chain, against the live release.  Run with:
    ///
    /// ```text
    /// bash ci/update-e2e.sh
    /// ```
    #[test]
    #[ignore = "network: contacts the live Gitee release"]
    fn live_release_chain_verifies() {
        let release = fetch_release().expect("the release API must answer");
        assert!(
            is_newer(&release.version, "0.0.0"),
            "the API returned no usable version: {release:?}"
        );

        let sums = release
            .assets
            .iter()
            .find(|asset| asset.name == "SHA256SUMS")
            .expect("the release publishes SHA256SUMS");
        let signature = release
            .assets
            .iter()
            .find(|asset| asset.name == "SHA256SUMS.sig")
            .expect("the release publishes SHA256SUMS.sig");
        let package = release
            .package()
            .expect("the release has a package for this architecture");

        let table = http_get_bytes(&sums.url).expect("download SHA256SUMS");
        let signature_bytes = http_get_bytes(&signature.url).expect("download the signature");
        assert!(
            verify_signature(&table, &signature_bytes, RELEASE_KEYS),
            "the release signature does not verify with the embedded keys"
        );

        let text = String::from_utf8(table).expect("SHA256SUMS is UTF-8");
        let expected = checksum_for(&text, &package.name)
            .unwrap_or_else(|| panic!("no checksum for {}", package.name));
        let bytes = http_get_bytes(&package.url).expect("download the package");
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        assert_eq!(format!("{:x}", hasher.finalize()), expected.to_lowercase());

        // When dpkg-deb is around, the downloaded file is also checked
        // for the name, version and architecture the release promised.
        if Command::new("dpkg-deb").arg("--version").output().is_ok() {
            let dir = scratch_dir("update-live");
            let path = dir.join(&package.name);
            std::fs::write(&path, &bytes).expect("save the downloaded package");
            check_package(&path, &release.version)
                .unwrap_or_else(|error| panic!("the package metadata is wrong: {error}"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn reads_the_fields_dpkg_deb_prints() {
        // `dpkg-deb -f <file> <field>...` names every field.
        let named = "Package: zipbox\nVersion: 2.5.0-1\nArchitecture: amd64\n";
        assert_eq!(
            parse_package_fields(named),
            Some((
                "zipbox".to_string(),
                "2.5.0-1".to_string(),
                "amd64".to_string()
            ))
        );

        // The same values without the names, in case a dpkg version
        // prints them bare.
        let bare = "zipbox\n2.5.0-1\namd64\n";
        assert_eq!(
            parse_package_fields(bare),
            Some((
                "zipbox".to_string(),
                "2.5.0-1".to_string(),
                "amd64".to_string()
            ))
        );
    }

    #[test]
    fn a_control_section_without_a_field_is_refused() {
        assert!(parse_package_fields("").is_none());
        assert!(parse_package_fields("Package: zipbox\nVersion: 2.5.0-1\n").is_none());
        assert!(parse_package_fields("zipbox\namd64\n").is_none());
        assert!(parse_package_fields("Depends: libc6\nSuggests: nano\n").is_none());
    }

    /// The real metadata of a produced package, when one is around.
    #[test]
    fn the_local_package_metadata_is_recognized() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dist/zipbox_2.5.0-1_amd64.deb");
        if !path.is_file() || Command::new("dpkg-deb").arg("--version").output().is_err() {
            return;
        }
        let (package, version, arch) = package_fields(&path).expect("the package metadata");
        assert_eq!(package, "zipbox");
        assert!(version.starts_with("2.5.0"), "{version}");
        assert_eq!(arch, "amd64");
        check_package(&path, "2.5.0").expect("the package should be accepted");
        check_package(&path, "9.9.9").expect_err("the wrong version must be refused");
    }
}
