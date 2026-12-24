use super::view::*;
use super::*;

// Implemented by hand: the window is built imperatively rather than with
// the `view!` macro, which keeps the two panels symmetrical and lets the
// factories be written as small helpers.
impl Component for AppModel {
    type Input = Msg;
    type Output = ();
    type Init = Option<PathBuf>;
    type CommandOutput = ();
    type Root = gtk::ApplicationWindow;
    type Widgets = AppWidgets;

    fn init_root() -> Self::Root {
        gtk::ApplicationWindow::default()
    }

    fn init(
        initial: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        // A drag of archive entries unpacks them for the drop target;
        // what a run which ended abruptly left behind is removed here.
        clean_stale_drags();
        clean_stale_edits();
        let first_run = !crate::config::exists();
        let engine = Engine::detect().ok();
        let mut model = AppModel {
            left: Panel::default(),
            right: Panel::default(),
            active: Side::Left,
            pending: Pending::Nothing,
            engine: engine.clone(),
            dark: false,
            status: t("Ready"),
            progress: None,
            speed: crate::speed::SpeedMeter::new(),
            progress_files: Vec::new(),
            queued: std::collections::VecDeque::new(),
            password_open: false,
            remembered_password: None,
            two_panels: true,
            show_archive_toolbar: true,
            show_standard_toolbar: true,
            large_buttons: false,
            show_button_text: false,
            show_path_bar: true,
            flat: false,
            auto_refresh: false,
            pending_select: std::cell::RefCell::new(None),
            cancel: None,
            benchmark: None,
            started: None,
            last_activate: None,
            clipboard: None,
            edit_watch: None,
            nested_cache_mb: 2048,
            editor: String::new(),
            work_dir: String::new(),
            language: String::new(),
            check_updates: true,
            last_update_check: 0,
            show_parent: true,
            warn_skipped: true,
            skipped_files: Vec::new(),
            history: Vec::new(),
            bookmarks: load_bookmarks(),
            recent: load_recent(),
            focus_request: std::cell::RefCell::new(None),
            extract_failures: Vec::new(),
            error_dialog: std::cell::RefCell::new(None),
            reveal: [None, None],
            extract_baseline: None,
            extract_batch: None,
        };
        // The settings win over the environment and the built-in
        // defaults; the panels start where they were left.
        let config = crate::config::Config::load();
        if !config.language.is_empty() {
            crate::i18n::set_language(&config.language);
        }
        let default_folder = {
            let home = jobs::home();
            let downloads = home.join("Downloads");
            if downloads.is_dir() {
                downloads
            } else {
                home
            }
        };
        let configured_left = if config.left_folder.is_empty() {
            default_folder.clone()
        } else {
            PathBuf::from(&config.left_folder)
        };
        let configured_right = if config.right_folder.is_empty() {
            default_folder
        } else {
            PathBuf::from(&config.right_folder)
        };
        // The settings remember an open archive by its file path.  Open it
        // again on start instead of trying to list the archive as a folder.
        let left_archive = configured_left.is_file().then(|| configured_left.clone());
        let right_archive = configured_right.is_file().then(|| configured_right.clone());
        model.left.folder = left_archive
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .unwrap_or(configured_left);
        model.right.folder = right_archive
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .unwrap_or(configured_right);
        model.active = if config.active == 1 {
            Side::Right
        } else {
            Side::Left
        };
        model.two_panels = config.two_panels;
        model.show_archive_toolbar = config.toolbar_archive;
        model.show_standard_toolbar = config.toolbar_standard;
        model.large_buttons = config.toolbar_large;
        model.show_button_text = config.toolbar_text;
        model.show_path_bar = config.show_path_bar;
        model.flat = config.flat;
        model.left.show_hidden = config.show_hidden;
        model.right.show_hidden = config.show_hidden;
        model.auto_refresh = config.auto_refresh;
        model.editor = config.editor.clone();
        model.work_dir = config.work_dir.clone();
        model.language = config.language.clone();
        model.check_updates = config.check_updates;
        model.last_update_check = config.last_update_check;
        model.show_parent = config.show_parent;
        model.warn_skipped = config.warn_skipped;
        // The default sort is the name, ascending, in the details view
        // (7zFM starts that way).
        model.left.sort_key = config.sort_left;
        model.right.sort_key = config.sort_right;
        model.left.sort_ascending = config.sort_asc_left;
        model.right.sort_ascending = config.sort_asc_right;
        model.left.view_mode = config.view_mode_left;
        model.right.view_mode = config.view_mode_right;
        crate::file_item::set_timestamp_level(config.timestamp_level);
        crate::file_item::set_timestamp_utc(config.timestamp_utc);

        let widgets = build(&root, &sender, engine);
        let restore = |side: Side, archive: &Option<PathBuf>| {
            if let Some(path) = archive {
                sender.input(Msg::OpenArchive(side, path.clone()));
            } else {
                sender.input(Msg::Refresh(side));
            }
        };
        // The right panel first: restoring or opening an archive makes
        // its side active, so the command-line path or the configured
        // active panel has to come after it.
        restore(Side::Right, &right_archive);
        let mut left_from_command_line = false;
        if let Some(path) = initial {
            if path.is_dir() {
                sender.input(Msg::Navigate(Side::Left, path));
                left_from_command_line = true;
            } else if path.exists() {
                sender.input(Msg::OpenArchive(Side::Left, path));
                left_from_command_line = true;
            }
        }
        if !left_from_command_line {
            restore(Side::Left, &left_archive);
            sender.input(Msg::SetActive(if config.active == 1 {
                Side::Right
            } else {
                Side::Left
            }));
        }

        if first_run {
            let window = root.clone();
            let sender = sender.clone();
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                dialogs::show_welcome_dialog(&window, sender.clone());
            });
        }

        // A start-up check, at most once a day: only a newer release
        // shows a window, so a normal start stays silent.
        if model.check_updates && crate::update::due(model.last_update_check) {
            model.last_update_check = crate::update::now();
            model.save_config();
            let window = root.clone();
            gtk4::glib::timeout_add_seconds_local_once(4, move || {
                crate::update::check_in_background(&window);
            });
        }

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Msg, sender: ComponentSender<Self>, root: &Self::Root) {
        // One long operation at a time: a second one waits instead of
        // replacing the first one's cancel token and progress state.
        match busy_route(self.cancel.is_some(), &msg) {
            BusyRoute::Run => {}
            BusyRoute::Queue => {
                self.queued.push_back(msg);
                let count = self.queued.len().to_string();
                self.set_status(tr_format("%1 task(s) waiting", &[&count]));
                return;
            }
            BusyRoute::Refuse => {
                self.set_status(t("Wait for the current operation to finish"));
                return;
            }
        }
        match msg {
            Msg::Navigate(side, path) => {
                let panel = self.panel_mut(side);
                panel.archive = None;
                panel.password.clear();
                panel.inner.clear();
                panel.archive_label = None;
                panel.nested_root = None;
                panel.nested.clear();
                panel.nested_password.clear();
                panel.folder = path.clone();
                self.remember_folder(&path);
                self.active = side;
                self.reload(side, &sender);
            }

            Msg::OpenArchive(side, path) => {
                // A double click may land on any volume of a set; open
                // the first one and say which member is missing.
                let volumes = zs_engine::volume::resolve(&path.to_string_lossy());
                if let Some(missing) = volumes.missing.first() {
                    self.set_status(tr_format("Missing volume: %1", &[missing]));
                    dialogs::show_missing_volume_dialog(root, side, missing, sender.clone());
                    return;
                }
                let path = PathBuf::from(volumes.first);
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                // Remember where the archive lives: it is the folder the
                // panel goes back to and the default extraction target.
                if let Some(parent) = path.parent() {
                    let panel = self.panel_mut(side);
                    panel.folder = parent.to_path_buf();
                    // A new archive starts at its root, not at the folder
                    // or nested archive the previous one was left in.
                    panel.inner.clear();
                    panel.archive = None;
                    panel.archive_label = None;
                    panel.nested_root = None;
                    panel.nested.clear();
                    panel.nested_password.clear();
                    panel.rows.clear();
                    panel.version += 1;
                    panel.listed = None;
                    panel.appended.set(0);
                }
                self.remember_folder(&path);
                self.remember_recent(&path);
                self.active = side;
                let mut request = ListRequest::new(&path);
                request.password = self.panel(side).password.clone();
                request.work_dir = self.work_dir_path();
                self.pending = Pending::List {
                    side,
                    path: path.clone(),
                    request: request.clone(),
                };
                let token = jobs::list_archive(notifier(&sender), side, engine, request, path);
                self.panel_mut(side).listing = Some(token);
                self.set_status(t("Reading the archive..."));
            }

            Msg::OpenExactArchive(side, path) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                if let Some(parent) = path.parent() {
                    let panel = self.panel_mut(side);
                    panel.folder = parent.to_path_buf();
                    panel.inner.clear();
                    panel.archive = None;
                    panel.archive_label = None;
                    panel.nested_root = None;
                    panel.nested.clear();
                    panel.nested_password.clear();
                    panel.rows.clear();
                    panel.version += 1;
                    panel.listed = None;
                    panel.appended.set(0);
                }
                self.remember_folder(&path);
                self.remember_recent(&path);
                self.active = side;
                let mut request = ListRequest::new(&path);
                request.password = self.panel(side).password.clone();
                request.work_dir = self.work_dir_path();
                self.pending = Pending::List {
                    side,
                    path: path.clone(),
                    request: request.clone(),
                };
                let token = jobs::list_archive(notifier(&sender), side, engine, request, path);
                self.panel_mut(side).listing = Some(token);
                self.set_status(t("Reading the archive..."));
            }

            Msg::OpenNested { side, entry } => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let request = {
                    let panel = self.panel(side);
                    let Some(root) = panel.nested_root.clone().or_else(|| panel.archive.clone())
                    else {
                        return;
                    };
                    let mut steps = panel.nested.clone();
                    steps.push(zs_engine::NestedStep {
                        entry,
                        password: if panel.is_nested() {
                            panel.nested_password.clone()
                        } else {
                            panel.password.clone()
                        },
                    });
                    zs_engine::NestedRequest {
                        root,
                        root_password: panel.password.clone(),
                        steps,
                    }
                };
                self.cancel = Some(jobs::materialize_nested(
                    notifier(&sender),
                    side,
                    engine,
                    request,
                    self.nested_cache_mb,
                ));
                self.set_status(t("Extracting..."));
            }

            Msg::NestedUp(side) => {
                let (root, steps, password) = {
                    let panel = self.panel(side);
                    (
                        panel.nested_root.clone(),
                        panel.nested.clone(),
                        panel.password.clone(),
                    )
                };
                let Some(root) = root else {
                    return;
                };
                if steps.len() <= 1 {
                    let panel = self.panel_mut(side);
                    panel.archive = Some(root);
                    panel.archive_label = None;
                    panel.nested_root = None;
                    panel.nested.clear();
                    panel.nested_password.clear();
                    panel.inner.clear();
                    self.reload(side, &sender);
                    return;
                }
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                self.panel_mut(side).nested_password.clear();
                let request = zs_engine::NestedRequest {
                    root,
                    root_password: password,
                    steps: steps[..steps.len() - 1].to_vec(),
                };
                self.cancel = Some(jobs::materialize_nested(
                    notifier(&sender),
                    side,
                    engine,
                    request,
                    self.nested_cache_mb,
                ));
                self.set_status(t("Extracting..."));
            }

            Msg::GoUp(side) => {
                let (folder, archive, inner, nested) = {
                    let panel = self.panel(side);
                    (
                        panel.folder.clone(),
                        panel.archive.clone(),
                        panel.inner.clone(),
                        panel.nested.clone(),
                    )
                };
                match archive {
                    // Inside a folder of an archive: one level up in it.
                    Some(_) if !inner.is_empty() => {
                        let parent = match inner.rfind('/') {
                            Some(index) => inner[..index].to_string(),
                            None => String::new(),
                        };
                        self.panel_mut(side).inner = parent;
                        self.reload(side, &sender);
                    }
                    // At the root of an inner archive: back to its parent.
                    Some(_) if !nested.is_empty() => {
                        sender.input(Msg::NestedUp(side));
                    }
                    // At the root of the top archive: back to the folder.
                    Some(archive) => {
                        let parent = archive
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(jobs::home);
                        sender.input(Msg::Navigate(side, parent));
                    }
                    None => {
                        if let Some(parent) = folder.parent() {
                            sender.input(Msg::Navigate(side, parent.to_path_buf()));
                        }
                    }
                }
            }

            Msg::Refresh(side) => self.reload(side, &sender),

            Msg::NavigatePathBar(side, text) => {
                let path = PathBuf::from(text.trim());
                if path.is_dir() {
                    sender.input(Msg::Navigate(side, path));
                } else if path.exists() {
                    sender.input(Msg::OpenArchive(side, path));
                } else {
                    self.set_status(t("No such folder"));
                }
            }

            Msg::ActivateRow(side, name, is_dir) => {
                // A double click sends two activations.  The first may
                // already have changed the view, so the second would
                // activate the old row in the new folder; drop it.
                let now = std::time::Instant::now();
                if let Some((when, last_side, last_name)) = &self.last_activate {
                    if *last_side == side
                        && last_name == &name
                        && now.duration_since(*when) < std::time::Duration::from_millis(400)
                    {
                        return;
                    }
                }
                self.last_activate = Some((now, side, name.clone()));
                if name == ".." {
                    sender.input(Msg::GoUp(side));
                    return;
                }
                if self.panel(side).is_archive() {
                    if is_dir {
                        let inner = {
                            let panel = self.panel(side);
                            // A row is normally relative to the folder
                            // on screen, but an activation queued by the
                            // previous view can still carry the full
                            // path; in that case it is already complete.
                            if name.contains('/') || panel.inner.is_empty() {
                                name.clone()
                            } else {
                                format!("{}/{}", panel.inner, name)
                            }
                        };
                        if inner == self.panel(side).inner {
                            return;
                        }
                        self.panel_mut(side).inner = inner;
                        self.reload(side, &sender);
                    } else if is_archive_name(&name) {
                        let entry = {
                            let panel = self.panel(side);
                            if name.contains('/') || panel.inner.is_empty() {
                                name.clone()
                            } else {
                                format!("{}/{}", panel.inner, name)
                            }
                        };
                        sender.input(Msg::OpenNested { side, entry });
                    } else {
                        self.set_status(tr_format("Use Extract to unpack %1", &[&name]));
                    }
                    return;
                }

                let target = self.panel(side).folder.join(&name);
                if is_dir {
                    sender.input(Msg::Navigate(side, target));
                } else if is_archive_name(&name) || zs_engine::probe::looks_like_archive(&target) {
                    sender.input(Msg::OpenArchive(side, target));
                } else {
                    self.set_status(t("Double click a folder or an archive"));
                }
            }

            Msg::SelectionChanged(side, names, focused) => {
                let panel = self.panel_mut(side);
                panel.selected = names;
                panel.focused = focused;
            }

            Msg::SetActive(side) => self.active = side,

            Msg::SetTwoPanels(two_panels) => {
                self.two_panels = two_panels;
                if !two_panels {
                    // The hidden panel keeps its folder, so turning the
                    // second panel back on shows it where it was.
                    self.set_status(t("Single panel"));
                } else {
                    self.set_status(t("Two panels"));
                }
            }

            Msg::SetToolbarArchive(show) => self.show_archive_toolbar = show,
            Msg::SetToolbarStandard(show) => self.show_standard_toolbar = show,
            Msg::SetToolbarLarge(large) => self.large_buttons = large,
            Msg::SetToolbarButtonsText(show) => self.show_button_text = show,
            Msg::SetPathBar(show) => self.show_path_bar = show,

            Msg::SortMenu(key) => {
                let panel = self.panel_mut(self.active);
                panel.sort_key = key;
                panel.sort_ascending = true;
            }

            Msg::SetViewMode(mode) => {
                self.panel_mut(self.active).view_mode = mode;
            }

            Msg::PanelViewMode(side, mode) => {
                // The button belongs to one panel: that panel both
                // switches and becomes the active one, the way a press
                // inside the other panel's list would.  The keyboard
                // follows, so the arrows walk the list right away.
                self.active = side;
                self.panel_mut(side).view_mode = mode;
                *self.focus_request.borrow_mut() = Some(FocusTarget::List(side));
            }

            Msg::PanelShowHidden(side, show) => {
                // The hidden-files switch sits in the panel's own status
                // bar, so it changes that panel and makes it active.
                self.active = side;
                self.panel_mut(side).show_hidden = show;
                self.reload(side, &sender);
                *self.focus_request.borrow_mut() = Some(FocusTarget::List(side));
            }

            Msg::ColumnSorted(key, ascending) => {
                let panel = self.panel_mut(self.active);
                panel.sort_key = key;
                panel.sort_ascending = ascending;
            }

            Msg::SelectOp(op) => *self.pending_select.borrow_mut() = Some(op),

            Msg::SetFlat(flat) => {
                // The mode is one for the window: both panels list the
                // same way, so both are listed again.
                self.flat = flat;
                self.reload(Side::Left, &sender);
                self.reload(Side::Right, &sender);
            }

            Msg::SetShowHidden(show) => {
                // The button speaks for the panel in use: the other one
                // keeps what it shows.
                let side = self.active;
                self.panel_mut(side).show_hidden = show;
                self.reload(side, &sender);
            }

            Msg::SetAutoRefresh(auto) => {
                self.auto_refresh = auto;
                self.reload(self.active, &sender);
            }

            Msg::SetTimestampLevel(level) => {
                crate::file_item::set_timestamp_level(level);
                // The rows hold the text; a rebuild reformats them.
                self.left.version += 1;
                self.right.version += 1;
            }

            Msg::SetTimestampUtc(utc) => {
                crate::file_item::set_timestamp_utc(utc);
                self.left.version += 1;
                self.right.version += 1;
            }

            Msg::FocusPath(side) => {
                self.active = side;
                *self.focus_request.borrow_mut() = Some(FocusTarget::Path(side));
            }

            Msg::FocusList(side) => {
                self.active = side;
                *self.focus_request.borrow_mut() = Some(FocusTarget::List(side));
            }

            Msg::Command(command) => match command {
                Command::OpenDialog => show_open_archive_dialog(root, self.active, sender.clone()),
                Command::Open => sender.input(Msg::OpenSelected),
                Command::OpenOutside => sender.input(Msg::OpenOutside),
                Command::Comment => sender.input(Msg::ShowComment),
                Command::ClipCopy => sender.input(Msg::ClipCopy { cut: false }),
                Command::ClipCut => sender.input(Msg::ClipCopy { cut: true }),
                Command::ClipPaste => sender.input(Msg::ClipPaste { into: None }),
                Command::OpenInside => {
                    let panel = self.active();
                    if panel.is_archive() {
                        self.set_status(t("Already inside an archive"));
                    } else if let Some(name) = panel.focused.clone() {
                        sender.input(Msg::OpenArchive(self.active, panel.folder.join(name)));
                    }
                }
                Command::Up => sender.input(Msg::GoUp(self.active)),
                Command::Refresh => sender.input(Msg::Refresh(self.active)),
                Command::OpenRoot => sender.input(Msg::Navigate(self.active, PathBuf::from("/"))),
                Command::CreateFolder => {
                    show_create_folder_dialog(root, &t("New Folder"), sender.clone());
                }
                Command::CreateFile => {
                    dialogs::show_create_file_dialog(root, sender.clone());
                }
                Command::Rename => {
                    let panel = self.active();
                    if let Some(name) = panel.focused.clone() {
                        dialogs::show_rename_dialog(root, &name, sender.clone());
                    }
                }
                Command::CopyTo => {
                    let target = self.panel(other(self.active)).folder.clone();
                    dialogs::show_copy_dialog(
                        root,
                        false,
                        &target.display().to_string(),
                        sender.clone(),
                    );
                }
                Command::MoveTo => {
                    let target = self.panel(other(self.active)).folder.clone();
                    dialogs::show_copy_dialog(
                        root,
                        true,
                        &target.display().to_string(),
                        sender.clone(),
                    );
                }
                Command::Split => {
                    let panel = self.active();
                    if let Some(name) = panel.focused.clone() {
                        dialogs::show_split_dialog(root, &name, sender.clone());
                    }
                }
                Command::Combine => {
                    let panel = self.active();
                    let default = panel
                        .focused
                        .clone()
                        .map(|name| {
                            panel
                                .folder
                                .join(name)
                                .with_extension("")
                                .display()
                                .to_string()
                        })
                        .unwrap_or_default();
                    dialogs::show_combine_dialog(root, &default, sender.clone());
                }
                Command::Link => {
                    let panel = self.active();
                    let default = panel.focused.clone().unwrap_or_default();
                    dialogs::show_link_dialog(root, &default, sender.clone());
                }
                Command::Properties => sender.input(Msg::ShowProperties),
                Command::View => sender.input(Msg::ViewItem),
                Command::Edit => sender.input(Msg::EditItem),
                Command::Options => {
                    let (engine_path, engine_version) = match &self.engine {
                        Some(engine) => (
                            engine.path().display().to_string(),
                            engine.version().unwrap_or_else(|_| t("unknown")),
                        ),
                        None => (String::new(), String::new()),
                    };
                    let state = dialogs::OptionsState {
                        editor: self.editor.clone(),
                        work_dir: self.work_dir.clone(),
                        language: self.language.clone(),
                        show_parent: self.show_parent,
                        auto_refresh: self.auto_refresh,
                        check_updates: self.check_updates,
                        warn_skipped: self.warn_skipped,
                        engine_path,
                        engine_version,
                    };
                    dialogs::show_options(root, state, sender.clone());
                }
                // Reached only when a command carries no modifier of its
                // own; the action activation takes Shift into account
                // before it sends the message.
                Command::Delete => sender.input(Msg::DeleteSelected(false)),
                Command::Add => sender.input(Msg::CompressSelected),
                Command::Extract => sender.input(Msg::ExtractSelected),
                Command::Test => sender.input(Msg::TestArchive),
                Command::Crc(method) => sender.input(Msg::Crc {
                    method: method.to_string(),
                }),
                Command::AddSevenZip => sender.input(Msg::AddQuick { zip: false }),
                Command::AddZip => sender.input(Msg::AddQuick { zip: true }),
                Command::ExtractHere => sender.input(Msg::ExtractQuick {
                    into_own_folder: false,
                }),
                Command::ExtractToName => sender.input(Msg::ExtractQuick {
                    into_own_folder: true,
                }),
                Command::Quit => root.close(),
                Command::Theme => sender.input(Msg::ToggleTheme),
                Command::Help => crate::help::show_help(root),
                Command::CheckUpdates => crate::update::check(root),
                Command::Feedback => crate::update::show_feedback(root),
                Command::About => crate::help::show_about(root),
                Command::History => {
                    let entries = self.history.clone();
                    dialogs::show_history_dialog(root, self.active, &entries, sender.clone());
                }
                Command::Benchmark => {
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    if self.cancel.is_some()
                        || self
                            .benchmark
                            .as_ref()
                            .is_some_and(|view| view.running.get())
                    {
                        self.set_status(t("Wait for the current operation to finish"));
                        return;
                    }
                    // The window is on screen before the first measurement
                    // starts.  The report is fed to it line by line; the
                    // four dict rows move the bar in quarters.
                    match &self.benchmark {
                        Some(view) => view.reset(),
                        None => {
                            self.benchmark = Some(dialogs::show_benchmark(root, sender.clone()))
                        }
                    }
                    let ui = sender.clone();
                    self.set_status(t("Running benchmark..."));
                    self.cancel = Some(jobs::spawn(notifier(&sender), move |_progress, cancel| {
                        let mut pending = String::new();
                        let mut seen = [false; 4];
                        let mut percent = 0;
                        let mut on_output = |chunk: &[u8]| {
                            let piece = String::from_utf8_lossy(chunk).into_owned();
                            pending.push_str(&piece);
                            while let Some(end) = pending.find('\n') {
                                let line: String = pending[..end].to_string();
                                pending.drain(..=end);
                                for (index, prefix) in
                                    ["22:", "23:", "24:", "25:"].iter().enumerate()
                                {
                                    if line.trim_start().starts_with(prefix) {
                                        seen[index] = true;
                                    }
                                }
                            }
                            let done = seen.iter().filter(|seen| **seen).count() as i32;
                            percent = done * 100 / 4;
                            ui.input(Msg::BenchmarkChunk {
                                text: piece,
                                percent,
                            });
                        };
                        match engine.benchmark(cancel, &mut on_output) {
                            Ok(_) => JobResult::BenchmarkDone { cancelled: false },
                            Err(zs_engine::EngineError::Cancelled) => {
                                JobResult::BenchmarkDone { cancelled: true }
                            }
                            Err(error) => {
                                ui.input(Msg::BenchmarkChunk {
                                    text: format!("\n{error}\n"),
                                    percent,
                                });
                                JobResult::BenchmarkDone { cancelled: false }
                            }
                        }
                    }));
                }
                Command::TempDir => {
                    if self.cancel.is_some() {
                        self.set_status(t("Wait for the current operation to finish"));
                        return;
                    }
                    let sender = sender.clone();
                    dialogs::show_confirm_dialog(
                        root,
                        &t("Delete Temporary Files..."),
                        &t("Delete the temporary files left by zipbox?"),
                        &t("Delete"),
                        move || sender.input(Msg::DeleteTemporaryFiles),
                    );
                }
                Command::TwoPanels => sender.input(Msg::SetTwoPanels(!self.two_panels)),
                Command::Sort(key) => sender.input(Msg::SortMenu(key)),
                Command::ViewMode(mode) => sender.input(Msg::SetViewMode(mode)),
                Command::Flat => sender.input(Msg::SetFlat(!self.flat)),
                Command::ShowHidden => sender.input(Msg::SetShowHidden(!self.active().show_hidden)),
                Command::AutoRefresh => sender.input(Msg::SetAutoRefresh(!self.auto_refresh)),
                Command::Timestamp(level) => sender.input(Msg::SetTimestampLevel(level)),
                Command::TimestampUtc => {
                    sender.input(Msg::SetTimestampUtc(!crate::file_item::timestamp_utc()))
                }
                Command::SelectAll => sender.input(Msg::SelectOp(SelectOp::All)),
                Command::SelectNone => sender.input(Msg::SelectOp(SelectOp::None)),
                Command::Invert => sender.input(Msg::SelectOp(SelectOp::Invert)),
                Command::SelectByType => sender.input(Msg::SelectOp(SelectOp::ByType(true))),
                Command::DeselectByType => sender.input(Msg::SelectOp(SelectOp::ByType(false))),
                Command::SelectMask => dialogs::show_mask_dialog(root, true, sender.clone()),
                Command::DeselectMask => dialogs::show_mask_dialog(root, false, sender.clone()),
                Command::ToolbarArchive => {
                    sender.input(Msg::SetToolbarArchive(!self.show_archive_toolbar))
                }
                Command::ToolbarStandard => {
                    sender.input(Msg::SetToolbarStandard(!self.show_standard_toolbar))
                }
                Command::ToolbarLarge => sender.input(Msg::SetToolbarLarge(!self.large_buttons)),
                Command::ToolbarButtonsText => {
                    sender.input(Msg::SetToolbarButtonsText(!self.show_button_text))
                }
                Command::PathBar => sender.input(Msg::SetPathBar(!self.show_path_bar)),
                Command::FocusPath(left) => {
                    sender.input(Msg::FocusPath(if left { Side::Left } else { Side::Right }))
                }
                // Ctrl+L: the bar the directory is typed into.
                Command::FocusActivePath => sender.input(Msg::FocusPath(self.active)),
                Command::FocusList(left) => {
                    sender.input(Msg::FocusList(if left { Side::Left } else { Side::Right }))
                }
                // Alt+Up: the other panel shows this panel's folder.
                Command::SyncSameFolder => {
                    let panel = self.active();
                    let target = panel
                        .archive
                        .clone()
                        .unwrap_or_else(|| panel.folder.clone());
                    let side = other(self.active);
                    if target.is_dir() {
                        sender.input(Msg::Navigate(side, target));
                    } else {
                        sender.input(Msg::OpenArchive(side, target));
                    }
                }
                // Alt+Left / Alt+Right: the other panel enters the focused
                // item, folder or archive alike.
                Command::SyncSubFolder => {
                    let (folder, focused, in_archive) = {
                        let panel = self.active();
                        (
                            panel.folder.clone(),
                            panel.focused.clone(),
                            panel.is_archive(),
                        )
                    };
                    if in_archive {
                        self.set_status(t("Already inside an archive"));
                        return;
                    }
                    let side = other(self.active);
                    match focused.map(|name| folder.join(name)) {
                        Some(path) if path.is_dir() => sender.input(Msg::Navigate(side, path)),
                        Some(path) if path.is_file() => sender.input(Msg::OpenArchive(side, path)),
                        _ => {}
                    }
                }
                Command::Recent(slot) => {
                    let slot = slot as usize;
                    if let Some(path) = self.recent.get(slot).cloned() {
                        let path = PathBuf::from(path);
                        if path.is_dir() {
                            sender.input(Msg::Navigate(self.active, path));
                        } else if path.is_file() {
                            sender.input(Msg::OpenArchive(self.active, path));
                        } else {
                            self.set_status(t("No such folder"));
                        }
                    }
                }
                Command::Bookmark(slot) => {
                    let slot = slot as usize;
                    match self.bookmarks.get(slot).cloned().flatten() {
                        Some(path) => {
                            let path = PathBuf::from(path);
                            if path.is_dir() {
                                sender.input(Msg::Navigate(self.active, path));
                            } else if path.is_file() {
                                sender.input(Msg::OpenArchive(self.active, path));
                            } else {
                                self.set_status(t("No such folder"));
                            }
                        }
                        None => {
                            self.set_status(tr_format("Bookmark %1 is empty", &[&slot.to_string()]))
                        }
                    }
                }
                Command::SetBookmark(slot) => {
                    let panel = self.active();
                    if panel.is_archive() {
                        self.set_status(t("Close the archive first"));
                        return;
                    }
                    let slot = slot as usize;
                    let path = panel.path_text();
                    if slot < self.bookmarks.len() {
                        self.bookmarks[slot] = Some(path.clone());
                        save_bookmarks(&self.bookmarks);
                        self.set_status(tr_format("Bookmark %1: %2", &[&slot.to_string(), &path]));
                    }
                }
                other => self.set_status(tr_format("%1 is not implemented yet", &[other.name()])),
            },

            Msg::ExtractSelected => {
                let Some(_engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                // In a folder, with archive files selected: the dialog
                // opens for one archive; a batch of them extracts into a
                // folder of its own each, sharing one password.
                if panel.archive.is_none() {
                    let archives: Vec<PathBuf> = panel
                        .selected
                        .iter()
                        .filter(|name| is_archive_name(name))
                        .map(|name| panel.folder.join(name))
                        .filter(|path| path.is_file())
                        .collect();
                    match archives.len() {
                        0 => {
                            self.set_status(t("Select something to extract"));
                            return;
                        }
                        1 => {
                            let archive = archives[0].clone();
                            let target = archive
                                .file_stem()
                                .map(|s| panel.folder.join(s.to_string_lossy().to_string()))
                                .unwrap_or_else(|| panel.folder.join("extracted"));
                            let mut request = ExtractRequest::new(&archive, &target);
                            request.password = panel.password.clone();
                            request.work_dir = self.work_dir_path();
                            crate::extract_dialog::show_extract_dialog(
                                root,
                                request,
                                sender.clone(),
                            );
                            return;
                        }
                        _ => {
                            sender.input(Msg::ExtractArchives(archives));
                            return;
                        }
                    }
                }
                let Some(archive) = panel.archive.clone() else {
                    self.set_status(t("Open an archive first"));
                    return;
                };
                let target = archive
                    .file_stem()
                    .map(|s| panel.folder.join(s.to_string_lossy().to_string()))
                    .unwrap_or_else(|| panel.folder.join("extracted"));

                let mut request = ExtractRequest::new(&archive, &target);
                request.items = panel.archive_entry_paths(&panel.selected);
                request.password = panel.password.clone();
                request.overwrite = OverwriteMode::AutoRenameExisting;
                request.work_dir = self.work_dir_path();

                crate::extract_dialog::show_extract_dialog(root, request, sender.clone());
            }

            Msg::ExtractQuick { into_own_folder } => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                // Inside an open archive the selection says which entries
                // to unpack; in a folder the selection names the archives.
                let (archives, items) = match &panel.archive {
                    Some(archive) => (
                        vec![archive.clone()],
                        panel.archive_entry_paths(&panel.selected),
                    ),
                    None => (
                        panel
                            .selected
                            .iter()
                            .filter(|name| is_archive_name(name))
                            .map(|name| panel.folder.join(name))
                            .filter(|path| path.is_file())
                            .collect::<Vec<_>>(),
                        Vec::new(),
                    ),
                };
                if archives.is_empty() {
                    self.set_status(t("Select something to extract"));
                    return;
                }
                if !panel.password.is_empty() {
                    self.remembered_password = Some(panel.password.clone());
                }
                let work_dir = self.work_dir_path();
                let queue: Vec<(ExtractRequest, PathBuf)> = archives
                    .iter()
                    .map(|archive| {
                        let parent = archive
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| PathBuf::from("."));
                        let target = if into_own_folder {
                            archive
                                .file_stem()
                                .map(|stem| parent.join(stem.to_string_lossy().to_string()))
                                .unwrap_or_else(|| parent.clone())
                        } else {
                            parent
                        };
                        let mut request = ExtractRequest::new(archive, &target);
                        request.items = items.clone();
                        request.restore_paths = true;
                        request.overwrite = OverwriteMode::Overwrite;
                        request.work_dir = work_dir.clone();
                        (request, target)
                    })
                    .collect();
                if queue.len() == 1 {
                    // One archive: the folder may already hold some of
                    // its files, so ask before overwriting them.
                    let (mut request, target) = queue.into_iter().next().unwrap();
                    request.overwrite = OverwriteMode::Overwrite;
                    self.pending = Pending::ExtractCheck {
                        request: request.clone(),
                        target: target.clone(),
                        ask: true,
                    };
                    self.cancel = Some(jobs::check_extract(
                        notifier(&sender),
                        engine,
                        request,
                        target,
                    ));
                    self.set_status(t("Checking the target folder..."));
                    return;
                }
                self.extract_next_in_batch(queue, engine, &sender);
            }

            Msg::AddQuick { zip } => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                if panel.is_archive() {
                    self.set_status(t("Close the archive first"));
                    return;
                }
                if panel.selected.is_empty() {
                    self.set_status(t("Select something to compress"));
                    return;
                }
                let files: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .map(|name| panel.folder.join(name))
                    .collect();
                // The name of the archive comes from the first item
                // without its extension, like the shell extension names it.
                let base = Path::new(panel.selected[0].trim_end_matches('/'))
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| panel.selected[0].clone());
                let extension = if zip { "zip" } else { "7z" };
                let archive = panel.folder.join(format!("{base}.{extension}"));
                let folder = files
                    .first()
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                    .unwrap_or_else(jobs::home);

                let mut request = CompressRequest::new(&archive);
                request.format = extension.to_string();
                request.items = files
                    .iter()
                    .filter_map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                request.working_dir = Some(folder);
                request.work_dir = self.work_dir_path();
                request.password = self.remembered_password.clone().unwrap_or_default();

                self.pending = Pending::Compress(request.clone());
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Compressing..."));
            }

            Msg::ExtractArchives(archives) => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                // Build the whole queue first, then run it one archive at
                // a time.  Running them all at once would ask for the
                // password once per archive: the first request is still
                // waiting for one when the rest go out.
                let work_dir = self.work_dir_path();
                let mut queue: Vec<(ExtractRequest, PathBuf)> = Vec::new();
                for archive in &archives {
                    let target = archive
                        .file_stem()
                        .map(|s| {
                            archive
                                .parent()
                                .unwrap_or(std::path::Path::new("."))
                                .join(s.to_string_lossy().to_string())
                        })
                        .unwrap_or_else(|| archive.with_extension(""));
                    let mut request = ExtractRequest::new(archive, &target);
                    request.restore_paths = true;
                    // Keep what a previous extraction left in the folder
                    // and rename the incoming file.
                    request.overwrite = OverwriteMode::AutoRenameExtracting;
                    request.password = self.remembered_password.clone().unwrap_or_default();
                    request.work_dir = work_dir.clone();
                    queue.push((request, target));
                }
                self.extract_next_in_batch(queue, engine, &sender);
            }

            Msg::ExtractChosen(choice) => {
                self.extract_failures.clear();
                self.begin_extraction_baseline();
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let mut request = choice.request.clone();
                let target = request.output_dir.clone();
                // "Ask before overwrite" and the explicit Skip mode both
                // need the list of entries: the first to ask per file,
                // the second to name what it leaves behind.
                if choice.ask || request.overwrite == OverwriteMode::Skip {
                    if choice.ask {
                        // The dialog has already offered the overwrite
                        // modes; "ask" is the friendly default.
                        request.overwrite = OverwriteMode::Overwrite;
                    }
                    self.pending = Pending::ExtractCheck {
                        request: request.clone(),
                        target: target.clone(),
                        ask: choice.ask,
                    };
                    self.cancel = Some(jobs::check_extract(
                        notifier(&sender),
                        engine,
                        request,
                        target,
                    ));
                    self.set_status(t("Checking the target folder..."));
                    return;
                }
                let plan = jobs::ExtractPlan {
                    overwrite: request.overwrite,
                    ..jobs::ExtractPlan::default()
                };
                self.start_planned_extraction(request, target, plan, engine, &sender);
            }

            Msg::ExtractPlan {
                request,
                target,
                files,
                dirs,
                actions,
                strip_root,
            } => {
                let plan = jobs::plan_extraction(&files, &dirs, &actions, strip_root);
                if let Some(engine) = self.engine.clone() {
                    self.start_planned_extraction(request, target, plan, engine, &sender);
                }
            }

            Msg::ExtractCancelled => {
                self.pending = Pending::Nothing;
                self.extract_baseline = None;
                self.extract_batch = None;
                self.progress = None;
                self.started = None;
                self.cancel = None;
                self.speed.reset();
                self.skipped_files.clear();
                self.set_status(t("Cancelled"));
                // A cancelled conflict dialog is the end of that
                // operation: whatever waited behind it may start.
                self.drain_queue(&sender);
            }

            Msg::DropChoice { moving } => {
                let Pending::Local { mut op } =
                    std::mem::replace(&mut self.pending, Pending::Nothing)
                else {
                    return;
                };
                if moving {
                    op.paths = ops::move_sources(op.paths, &op.target);
                    op.verb = t("Move");
                    op.status = t("Moving...");
                } else {
                    op.verb = t("Copy");
                    op.status = t("Copying...");
                }
                op.moving = moving;
                if op.paths.is_empty() {
                    if let Some(entries) = op.extract_after {
                        self.extract_dropped_entries(entries, op.target, &sender);
                    } else {
                        self.set_status(t("Ready"));
                    }
                    return;
                }
                self.begin_local_op(op, &sender);
            }

            Msg::LocalPlan { actions } => {
                let Pending::Local { op } = std::mem::replace(&mut self.pending, Pending::Nothing)
                else {
                    return;
                };
                self.launch_local_op(op, actions, &sender);
            }

            Msg::LocalCancelled => {
                let was_local = matches!(
                    std::mem::replace(&mut self.pending, Pending::Nothing),
                    Pending::Local { .. }
                );
                if was_local {
                    self.progress = None;
                    self.progress_files.clear();
                    self.started = None;
                    self.cancel = None;
                    self.speed.reset();
                    self.set_status(t("Cancelled"));
                    self.drain_queue(&sender);
                }
            }

            Msg::CompressSelected => {
                if self.active().is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                let panel = self.active();
                if panel.is_archive() {
                    self.set_status(t("Close the archive first"));
                    return;
                }
                if panel.selected.is_empty() {
                    self.set_status(t("Select something to compress"));
                    return;
                }
                let Some(_engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };

                let files: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .map(|name| panel.folder.join(name))
                    .collect();
                // The name the Windows shell menu picks: the stem of
                // the first selected row, without its extension.
                let base = std::path::Path::new(&panel.selected[0])
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| panel.selected[0].trim_end_matches('/').to_string());
                let archive = panel.folder.join(format!("{base}.7z"));

                let folder = files
                    .first()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .unwrap_or_else(jobs::home);

                let mut request = CompressRequest::new(&archive);
                request.items = files
                    .iter()
                    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                request.working_dir = Some(folder);
                request.work_dir = self.work_dir_path();

                let sender = sender.clone();
                crate::compress_dialog::show_compress_dialog(
                    Some(root.upcast_ref()),
                    request,
                    std::rc::Rc::new(move |request| {
                        sender.input(Msg::CompressChosen(Box::new(
                            crate::compress_dialog::CompressChoice { request },
                        )));
                    }),
                );
            }

            Msg::CompressChosen(choice) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let request = choice.request.clone();
                self.speed.reset();
                self.pending = Pending::Compress(request.clone());
                self.speed.reset();
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Compressing..."));
            }

            Msg::DeleteSelected(permanent) => {
                let panel = self.active();
                if panel.is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                if panel.archive.is_some() {
                    // Removing an entry rewrites the archive; it is gone
                    // for good, so ask before the engine touches it.
                    if panel.selected.is_empty() {
                        self.set_status(t("Select something to delete"));
                        return;
                    }
                    let archive = panel.archive.clone();
                    let items = panel.archive_entry_paths(&panel.selected);
                    if items.is_empty() {
                        self.set_status(t("Select something to delete"));
                        return;
                    }
                    let folder = panel.folder.clone();
                    let password = panel.password.clone();
                    let count = items.len().to_string();
                    let sender = sender.clone();
                    dialogs::show_confirm_dialog(
                        root,
                        &t("Delete"),
                        &tr_format("Delete %1 item(s) from the archive?", &[&count]),
                        &t("Delete"),
                        move || {
                            sender.input(Msg::DeleteConfirmed {
                                archive: archive.clone(),
                                items: items.clone(),
                                folder: folder.clone(),
                                password: password.clone(),
                            })
                        },
                    );
                    return;
                }
                let folder = panel.folder.clone();
                let items = panel.selected.clone();
                if items.is_empty() {
                    self.set_status(t("Select something to delete"));
                    return;
                }
                if !permanent {
                    // To the trash can: recoverable, so no question.
                    let paths: Vec<PathBuf> = items.iter().map(|name| folder.join(name)).collect();
                    let verb = t("Delete");
                    self.cancel = Some(jobs::local_with_progress(
                        notifier(&sender),
                        &verb,
                        vec![folder],
                        move |emit, cancel| {
                            ops::remove_items_with_progress(&paths, false, cancel, emit)
                        },
                    ));
                    self.set_status(t("Deleting..."));
                    return;
                }
                // Shift+Delete removes the files from the disk itself.
                let count = items.len().to_string();
                let sender = sender.clone();
                dialogs::show_confirm_dialog(
                    root,
                    &t("Delete"),
                    &tr_format("Permanently delete %1 item(s)?", &[&count]),
                    &t("Delete"),
                    move || {
                        sender.input(Msg::DeleteConfirmed {
                            archive: None,
                            items: items.clone(),
                            folder: folder.clone(),
                            password: String::new(),
                        })
                    },
                );
            }

            Msg::DeleteConfirmed {
                archive,
                items,
                folder,
                password,
            } => {
                if self.active().is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                match archive {
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let request = zs_engine::SimpleRequest {
                            archive,
                            items,
                            password,
                            work_dir: self.work_dir_path(),
                            ..Default::default()
                        };
                        jobs::simple(notifier(&sender), engine, request, "delete");
                    }
                    None => {
                        let paths: Vec<PathBuf> =
                            items.iter().map(|name| folder.join(name)).collect();
                        let verb = t("Delete");
                        self.cancel = Some(jobs::local_with_progress(
                            notifier(&sender),
                            &verb,
                            vec![folder],
                            move |emit, cancel| {
                                ops::remove_items_with_progress(&paths, true, cancel, emit)
                            },
                        ));
                    }
                }
                self.set_status(t("Deleting..."));
            }

            Msg::RenameTo(new_name) => {
                let panel = self.active();
                if panel.is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                let Some(old) = panel.focused.clone() else {
                    return;
                };
                match panel.archive.clone() {
                    // Inside an archive the engine renames the entry.
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let old = panel.archive_entry_path(&old).unwrap_or(old);
                        // The new name replaces the last component of the
                        // full entry path inside the archive.
                        let new_item = match old.rfind('/') {
                            Some(index) => {
                                format!(
                                    "{}/{}",
                                    &old[..index],
                                    new_name.trim().trim_start_matches('/')
                                )
                            }
                            None => new_name.trim().to_string(),
                        };
                        let request = zs_engine::SimpleRequest {
                            archive,
                            items: vec![old],
                            renames: vec![new_item],
                            password: panel.password.clone(),
                            work_dir: self.work_dir_path(),
                            ..Default::default()
                        };
                        jobs::simple(notifier(&sender), engine, request, "rename");
                    }
                    None => {
                        let folder = panel.folder.clone();
                        let verb = t("Rename");
                        jobs::local(notifier(&sender), &verb, vec![folder.clone()], move || {
                            ops::rename(&folder, &old, &new_name)
                        });
                    }
                }
                self.set_status(t("Renaming..."));
            }

            Msg::CopyTo(target) => self.copy_or_move(target, false, &sender),
            Msg::MoveTo(target) => self.copy_or_move(target, true, &sender),

            Msg::CreateFile(name) => {
                let panel = self.active();
                let folder = panel.folder.clone();
                let verb = t("Create File");
                jobs::local(notifier(&sender), &verb, vec![folder.clone()], move || {
                    ops::create_file(&folder, &name)
                });
                self.set_status(t("Creating a file..."));
            }

            Msg::MakeLink { name, target, hard } => {
                let panel = self.active();
                let folder = panel.folder.clone();
                let link = folder.join(name.trim());
                let verb = t("Link...");
                jobs::local(notifier(&sender), &verb, vec![folder], move || {
                    ops::create_link(&link, &target, hard)
                });
                self.set_status(t("Creating a link..."));
            }

            Msg::SplitFile(volume_size) => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                let folder = panel.folder.clone();
                let path = folder.join(name);
                let verb = t("Split file...");
                self.cancel = Some(jobs::local_with_progress(
                    notifier(&sender),
                    &verb,
                    vec![folder],
                    move |emit, cancel| {
                        ops::split_file_with_progress(&path, volume_size, cancel, emit)
                    },
                ));
                self.set_status(t("Splitting..."));
            }

            Msg::CombineTo(output) => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                let folder = panel.folder.clone();
                let first = folder.join(name);
                let verb = t("Combine files...");
                // The joined file may be written to another folder.
                let mut changed = vec![folder];
                if let Some(parent) = output.parent() {
                    changed.push(parent.to_path_buf());
                }
                self.cancel = Some(jobs::local_with_progress(
                    notifier(&sender),
                    &verb,
                    changed,
                    move |emit, cancel| ops::combine_with_progress(&first, &output, cancel, emit),
                ));
                self.set_status(t("Combining..."));
            }

            Msg::ClipCopy { cut } => {
                let panel = self.active();
                if panel.is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                let names: Vec<String> = if panel.selected.is_empty() {
                    panel.focused.iter().cloned().collect()
                } else {
                    panel.selected.clone()
                };
                let items: Vec<DropItem> = if panel.is_archive() {
                    let archive = panel.archive.clone().expect("an archive panel has one");
                    names
                        .iter()
                        .filter_map(|name| {
                            panel.rows.iter().find(|row| &row.name == name).map(|row| {
                                DropItem::Entry {
                                    archive: archive.clone(),
                                    entry: row.path.display().to_string(),
                                }
                            })
                        })
                        .collect()
                } else {
                    names
                        .iter()
                        .filter(|name| name.as_str() != "..")
                        .map(|name| DropItem::File(panel.folder.join(name)))
                        .collect()
                };
                if items.is_empty() {
                    self.set_status(t("Select the files to copy first."));
                    return;
                }
                let count = items.len().to_string();
                self.clipboard = Some((items, cut));
                self.set_status(if cut {
                    tr_format("Cut %1 item(s) to the clipboard.", &[&count])
                } else {
                    tr_format("Copied %1 item(s) to the clipboard.", &[&count])
                });
            }

            Msg::ClipPaste { into } => {
                let Some((items, cut)) = self.clipboard.clone() else {
                    return;
                };
                if items.is_empty() {
                    return;
                }
                let side = self.active;
                if self.panel(side).is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                // A context-menu Paste names the local folder row under
                // the pointer; everything else targets the panel's folder
                // or open archive.
                let destination = match into.as_deref() {
                    Some(name) if !self.panel(side).is_archive() => {
                        let candidate = self.panel(side).folder.join(name);
                        if !candidate.is_dir() {
                            return;
                        }
                        Some(candidate)
                    }
                    Some(_) => return,
                    None => None,
                };
                if cut {
                    let panel = self.panel(side);
                    if panel.is_archive() {
                        let target = panel.archive.clone().expect("an archive panel has one");
                        let target_password = panel.password.clone();
                        let mut sources: Vec<(PathBuf, Vec<String>)> = Vec::new();
                        for item in &items {
                            let DropItem::Entry { archive, entry } = item else {
                                self.set_status(t("Cut is only supported between folders."));
                                return;
                            };
                            match sources.iter_mut().find(|(open, _)| open == archive) {
                                Some((_, list)) => list.push(entry.clone()),
                                None => sources.push((archive.clone(), vec![entry.clone()])),
                            }
                        }
                        // The password of the archive each entry came
                        // from, exactly like a drop reads it.
                        let sources: Vec<(PathBuf, Vec<String>, String)> = sources
                            .into_iter()
                            .map(|(source, list)| {
                                let password = if self.left.archive.as_deref()
                                    == Some(source.as_path())
                                {
                                    self.left.password.clone()
                                } else if self.right.archive.as_deref() == Some(source.as_path()) {
                                    self.right.password.clone()
                                } else {
                                    String::new()
                                };
                                (source, list, password)
                            })
                            .collect();
                        if sources.iter().any(|(source, ..)| source == &target) {
                            self.set_status(t("Cannot move entries into the same archive"));
                            return;
                        }
                        // Appending to or deleting from a split set would
                        // touch only one volume: refuse both sides.
                        let split = |path: &Path| {
                            zs_engine::volume::resolve(&path.to_string_lossy()).scheme
                                != zs_engine::volume::Scheme::Single
                        };
                        if split(&target) || sources.iter().any(|(source, ..)| split(source)) {
                            self.set_status(t("Cannot edit a split archive"));
                            return;
                        }
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let work_dir = self.work_dir_path();
                        self.clipboard = None;
                        self.cancel = Some(jobs::move_entries_between_archives(
                            notifier(&sender),
                            engine,
                            target,
                            target_password,
                            sources,
                            work_dir,
                        ));
                        self.set_status(t("Moving..."));
                        return;
                    }
                    let files: Vec<PathBuf> = items
                        .iter()
                        .filter_map(|item| match item {
                            DropItem::File(path) => Some(path.clone()),
                            DropItem::Entry { .. } => None,
                        })
                        .collect();
                    if files.len() != items.len() {
                        self.set_status(t(
                            "Cut from an archive is only supported between archives",
                        ));
                        return;
                    }
                    let folder = destination.unwrap_or_else(|| panel.folder.clone());
                    let mut changed = vec![panel.folder.clone(), folder.clone()];
                    for file in &files {
                        if let Some(parent) = file.parent() {
                            changed.push(parent.to_path_buf());
                        }
                    }
                    changed.sort();
                    changed.dedup();
                    let status = t("Moving...");
                    self.begin_local_op(
                        LocalOp {
                            moving: true,
                            paths: files,
                            target: folder,
                            changed,
                            verb: status.clone(),
                            status,
                            clear_clipboard: true,
                            extract_after: None,
                        },
                        &sender,
                    );
                    return;
                }
                // Paste without cut is the drop path: it already handles
                // folders, archives, extraction and the nested refusal.
                // A folder row becomes the drop target, blank space joins
                // the folder the panel shows.
                sender.input(Msg::Dropped {
                    side,
                    items,
                    onto: into.map(DropOnto::Folder),
                    mode: DropMode::Copy,
                });
            }

            Msg::EditSaved => {
                let busy = self.cancel.is_some();
                let target = {
                    let Some(watch) = self.edit_watch.as_mut() else {
                        return;
                    };
                    if watch.writing || busy {
                        watch.dirty = true;
                        return;
                    }
                    watch.writing = true;
                    watch.dirty = false;
                    jobs::EditTarget {
                        archive: watch.archive.clone(),
                        entry: watch.entry.clone(),
                        temp_dir: watch.temp_dir.clone(),
                        password: watch.password.clone(),
                    }
                };
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                self.cancel = Some(jobs::write_back(notifier(&sender), engine, target));
                self.set_status(t("Updating archive..."));
            }

            Msg::ShowComment => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                if let Some(row) = panel.rows.iter().find(|row| row.name == name) {
                    if !row.comment.is_empty() {
                        dialogs::show_viewer(root, &t("Comment"), &row.comment);
                        return;
                    }
                }
                self.set_status(t("No comment"));
            }

            Msg::OpenOutside => {
                let panel = self.active();
                if panel.is_archive() {
                    let name = panel.focused.clone().unwrap_or_default();
                    self.set_status(tr_format("Use Extract to unpack %1", &[&name]));
                    return;
                }
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                let path = panel.folder.join(&name);
                let uri = format!("file://{}", path.display());
                if let Err(error) = gtk4::gio::AppInfo::launch_default_for_uri(
                    &uri,
                    None::<&gtk4::gio::AppLaunchContext>,
                ) {
                    self.set_status(error.to_string());
                }
            }

            Msg::Crc { method } => {
                let panel = self.active();
                if panel.is_archive() {
                    self.set_status(t(
                        "CRC of archive entries is not supported yet.\nExtract the file first.",
                    ));
                    return;
                }
                let names: Vec<String> = if panel.selected.is_empty() {
                    panel.focused.iter().cloned().collect()
                } else {
                    panel.selected.clone()
                };
                let paths: Vec<PathBuf> = names
                    .iter()
                    .filter(|name| name.as_str() != "..")
                    .map(|name| panel.folder.join(name))
                    .filter(|path| path.is_file())
                    .collect();
                if paths.is_empty() {
                    self.set_status(t("Select the files to hash first."));
                    return;
                }
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let count = paths.len().to_string();
                self.set_status(tr_format(
                    "Computing %1 checksums for %2 file(s)...",
                    &[&method, &count],
                ));
                self.cancel = Some(jobs::hash(notifier(&sender), engine, method, paths));
            }

            Msg::ShowProperties => {
                dialogs::show_properties(root, &self.property_rows());
            }

            Msg::ViewItem => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                match panel.archive.clone() {
                    // A file inside an archive is unpacked to a temporary
                    // folder first, then shown from there.
                    Some(archive) => {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let Some(entry) = panel.archive_entry_path(&name) else {
                            return;
                        };
                        let password = panel.password.clone();
                        let work_dir = self.work_dir_path();
                        self.cancel =
                            Some(jobs::spawn(notifier(&sender), move |_progress, cancel| {
                                let temp = match std::env::temp_dir()
                                    .join(format!("zipbox-view-{}", std::process::id()))
                                {
                                    path if std::fs::create_dir_all(&path).is_ok() => path,
                                    _ => {
                                        return JobResult::Failed {
                                            error: zs_engine::EngineError::Other(t(
                                                "Cannot create a temporary folder",
                                            )),
                                            context: t("View"),
                                            extract: false,
                                        }
                                    }
                                };
                                let request = zs_engine::ExtractRequest {
                                    archive,
                                    items: vec![entry.clone()],
                                    output_dir: temp.clone(),
                                    overwrite: zs_engine::OverwriteMode::AutoRenameExtracting,
                                    restore_paths: true,
                                    password,
                                    work_dir,
                                    ..Default::default()
                                };
                                if let Err(error) = engine.extract(&request, &mut |_| {}, cancel) {
                                    return JobResult::Failed {
                                        error,
                                        context: t("View"),
                                        extract: false,
                                    };
                                }
                                let path = temp.join(&entry);
                                match std::fs::read(&path) {
                                    Ok(bytes) => JobResult::Viewed {
                                        title: name,
                                        content: preview_text(&bytes),
                                    },
                                    Err(error) => JobResult::Failed {
                                        error: zs_engine::EngineError::Other(error.to_string()),
                                        context: t("View"),
                                        extract: false,
                                    },
                                }
                            }));
                        self.set_status(t("Opening..."));
                    }
                    None => {
                        let path = panel.folder.join(name.clone());
                        jobs::spawn(
                            notifier(&sender),
                            move |_progress, _cancel| match std::fs::read(&path) {
                                Ok(bytes) => JobResult::Viewed {
                                    title: name,
                                    content: preview_text(&bytes),
                                },
                                Err(error) => JobResult::Failed {
                                    error: zs_engine::EngineError::Other(error.to_string()),
                                    context: t("View"),
                                    extract: false,
                                },
                            },
                        );
                        self.set_status(t("Opening..."));
                    }
                }
            }

            Msg::EditItem => {
                let panel = self.active();
                let Some(name) = panel.focused.clone() else {
                    return;
                };
                if panel.is_archive() {
                    if panel.is_nested() {
                        self.set_status(t("Nested archives are read-only"));
                        return;
                    }
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    let Some(archive) = panel.archive.clone() else {
                        return;
                    };
                    let volumes = zs_engine::volume::resolve(&archive.to_string_lossy());
                    if volumes.scheme != zs_engine::volume::Scheme::Single {
                        self.set_status(t("Cannot edit a split archive"));
                        return;
                    }
                    let entry = panel
                        .rows
                        .iter()
                        .find(|row| row.name == name)
                        .map(|row| row.path.display().to_string())
                        .unwrap_or(name);
                    self.cancel = Some(jobs::prepare_edit(
                        notifier(&sender),
                        engine,
                        archive,
                        entry,
                        panel.password.clone(),
                    ));
                    self.set_status(t("Extracting..."));
                    return;
                }
                let path = panel.folder.join(name);
                // The editor of the settings wins; without one the file
                // goes to the default application.
                if !self.editor.trim().is_empty() && std::env::var_os("SNAP").is_none() {
                    match std::process::Command::new(self.editor.trim())
                        .arg(&path)
                        .spawn()
                    {
                        Ok(_) => self.set_status(t("Opened in the editor")),
                        Err(error) => self.set_status(error.to_string()),
                    }
                    return;
                }
                if !self.editor.trim().is_empty() {
                    // A snap can only run programs of its own package, so
                    // an editor of the machine cannot be started; the
                    // default application still can, through the portal.
                    self.set_status(t(
                        "A snap cannot start other programs; opened in the default application instead.",
                    ));
                }
                let uri = gtk4::gio::File::for_path(path).uri();
                match gtk4::gio::AppInfo::launch_default_for_uri(
                    &uri,
                    None::<&gtk4::gio::AppLaunchContext>,
                ) {
                    Ok(()) => self.set_status(t("Opened in the default application")),
                    Err(error) => self.set_status(error.to_string()),
                }
            }

            Msg::Viewed { title, content } => {
                dialogs::show_viewer(root, &title, &content);
            }

            Msg::ClearRecentArchives => {
                self.recent.clear();
                save_recent(&self.recent);
                // The Open dialog shows GTK's recent-files list, which is
                // separate from File > Recent Archives.
                let _ = gtk4::RecentManager::default().purge_items();
                self.set_status(t("Recent archives cleared"));
            }

            Msg::OptionsApplied(state) => {
                let state = *state;
                let auto_changed = self.auto_refresh != state.auto_refresh;
                let language_changed =
                    !crate::i18n::same_language(&state.language, crate::i18n::language());
                self.editor = state.editor;
                self.work_dir = state.work_dir;
                self.language = state.language;
                if self.show_parent != state.show_parent {
                    self.show_parent = state.show_parent;
                    self.left.version += 1;
                    self.right.version += 1;
                }
                self.auto_refresh = state.auto_refresh;
                self.check_updates = state.check_updates;
                self.warn_skipped = state.warn_skipped;
                // Down on disk at once: Apply must survive even if the
                // program never reaches its quit handler.
                self.save_config();
                if auto_changed {
                    // Reloading is also what attaches or drops the
                    // folder monitors of View ▸ Auto Refresh.
                    self.reload(Side::Left, &sender);
                    self.reload(Side::Right, &sender);
                }
                if language_changed {
                    // The language is baked into every window as it is
                    // built: a different one means new windows.  A run
                    // of 7-Zip keeps going - its own windows are
                    // untouched - so the restart waits for it.
                    if self.cancel.is_some() {
                        self.set_status(t("The language changes when the program restarts"));
                    } else {
                        relaunch();
                    }
                } else {
                    self.set_status(t("Settings applied"));
                }
            }

            Msg::Dropped {
                side,
                items,
                onto,
                mode,
            } => {
                if self.panel(side).is_nested() {
                    self.set_status(t("Nested archives are read-only"));
                    return;
                }
                // Real files join the folder or the archive the panel
                // shows; entries of an open archive are extracted into
                // the folder it shows.
                let mut files = Vec::new();
                let mut entries: Vec<(PathBuf, Vec<String>)> = Vec::new();
                for item in items {
                    match item {
                        DropItem::File(path) => files.push(path),
                        DropItem::Entry { archive, entry } => {
                            match entries.iter_mut().find(|(open, _)| *open == archive) {
                                Some((_, list)) => list.push(entry),
                                None => entries.push((archive, vec![entry])),
                            }
                        }
                    }
                }

                let panel_archive = self.panel(side).archive.clone();
                let row_archive = match &onto {
                    Some(DropOnto::Archive(path))
                        if !self.panel(side).is_archive() && path.is_file() =>
                    {
                        Some(path.clone())
                    }
                    _ => None,
                };
                if let Some(archive) = panel_archive.or(row_archive) {
                    if zs_engine::volume::resolve(&archive.to_string_lossy()).scheme
                        != zs_engine::volume::Scheme::Single
                    {
                        self.set_status(t("Cannot edit a split archive"));
                        return;
                    }
                    if !entries.is_empty() && !files.is_empty() {
                        self.set_status(t("Cannot add files and archive entries at once"));
                        return;
                    }
                    if !entries.is_empty() {
                        let Some(engine) = self.engine.clone() else {
                            self.set_status(t("7-Zip engine not found"));
                            return;
                        };
                        let sources: Vec<(PathBuf, Vec<String>, String)> = entries
                            .into_iter()
                            .map(|(source, list)| {
                                let password = if self.left.archive.as_deref()
                                    == Some(source.as_path())
                                {
                                    if self.left.is_nested() {
                                        self.left.nested_password.clone()
                                    } else {
                                        self.left.password.clone()
                                    }
                                } else if self.right.archive.as_deref() == Some(source.as_path()) {
                                    if self.right.is_nested() {
                                        self.right.nested_password.clone()
                                    } else {
                                        self.right.password.clone()
                                    }
                                } else {
                                    String::new()
                                };
                                (source, list, password)
                            })
                            .collect();
                        let target_password = if self.panel(side).is_archive() {
                            self.panel(side).password.clone()
                        } else {
                            self.remembered_password.clone().unwrap_or_default()
                        };
                        let work_dir = self.work_dir_path();
                        self.cancel = Some(jobs::add_entries_to_archive(
                            notifier(&sender),
                            engine,
                            archive,
                            target_password,
                            sources,
                            work_dir,
                        ));
                        self.set_status(t("Compressing..."));
                        return;
                    }
                    if files.is_empty() {
                        self.set_status(t("Cannot add archive entries to an archive"));
                        return;
                    }
                    let Some(engine) = self.engine.clone() else {
                        self.set_status(t("7-Zip engine not found"));
                        return;
                    };
                    let Some((working_dir, names)) = stage_files(&files) else {
                        self.set_status(t("Cannot create a temporary folder"));
                        return;
                    };
                    let mut request = CompressRequest::new(&archive);
                    request.append = true;
                    request.items = names;
                    request.working_dir = Some(working_dir);
                    request.work_dir = self.work_dir_path();
                    request.password = if self.panel(side).is_archive() {
                        self.panel(side).password.clone()
                    } else {
                        self.remembered_password.clone().unwrap_or_default()
                    };
                    self.pending = Pending::Compress(request.clone());
                    self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                    self.set_status(t("Compressing..."));
                    return;
                }

                let folder = match onto {
                    Some(DropOnto::Folder(name)) if name == ".." => self
                        .panel(side)
                        .folder
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| self.panel(side).folder.clone()),
                    Some(DropOnto::Folder(name)) if !self.panel(side).is_archive() => {
                        let candidate = self.panel(side).folder.join(name);
                        if candidate.is_dir() {
                            candidate
                        } else {
                            self.panel(side).folder.clone()
                        }
                    }
                    _ => self.panel(side).folder.clone(),
                };
                let moving = mode == DropMode::Move;
                let files = if moving {
                    ops::move_sources(files, &folder)
                } else {
                    files
                };
                if !files.is_empty() {
                    let extract_after = if entries.is_empty() {
                        None
                    } else {
                        Some(entries)
                    };
                    let panel_folder = self.panel(side).folder.clone();
                    let mut changed = vec![panel_folder, folder.clone()];
                    changed.dedup();
                    let op = LocalOp {
                        moving,
                        paths: files,
                        target: folder,
                        changed,
                        verb: t("Copy"),
                        status: t("Copying..."),
                        clear_clipboard: false,
                        extract_after,
                    };
                    if mode == DropMode::Ask {
                        self.pending = Pending::Local { op };
                        dialogs::show_drop_choice_dialog(root, sender.clone());
                        return;
                    }
                    self.begin_local_op(op, &sender);
                    return;
                }
                if !entries.is_empty() {
                    self.extract_dropped_entries(entries, folder, &sender);
                    return;
                }
                sender.input(Msg::Refresh(side));
            }

            Msg::SaveConfig => self.save_config(),

            Msg::DeleteTemporaryFiles => {
                if self.cancel.is_some() {
                    self.set_status(t("Wait for the current operation to finish"));
                    return;
                }
                let verb = t("Delete Temporary Files...");
                self.set_status(t("Deleting..."));
                self.cancel = Some(jobs::local(
                    notifier(&sender),
                    &verb,
                    Vec::new(),
                    delete_temporary_files,
                ));
            }

            Msg::PauseJob => {
                let Some(token) = self.cancel.clone() else {
                    return;
                };
                if token.is_paused() {
                    token.resume();
                    self.set_status(t("Running"));
                } else {
                    token.pause();
                    self.set_status(t("Paused"));
                }
            }

            Msg::CancelJob => {
                // Cancel means "stop what I asked for": the waiting
                // tasks go too, otherwise the next one starts the moment
                // the current one dies and the button looks broken.
                let waiting = self.queued.len();
                self.queued.clear();
                if let Some(token) = self.cancel.take() {
                    token.cancel();
                    if waiting > 0 {
                        let count = waiting.to_string();
                        self.set_status(tr_format("Cancelling; %1 task(s) dropped", &[&count]));
                    } else {
                        self.set_status(t("Cancelling..."));
                    }
                }
            }

            Msg::BenchmarkChunk { text, percent } => {
                if let Some(view) = &self.benchmark {
                    view.append(&text);
                    view.set_percent(percent);
                }
            }
            Msg::BenchmarkStop => {
                if let Some(view) = &self.benchmark {
                    if view.running.get() {
                        view.stop.set_sensitive(false);
                        // Keep the token: the window stays busy until the
                        // worker reports that the process is gone, so a
                        // second benchmark cannot overlap it.
                        if let Some(token) = &self.cancel {
                            token.cancel();
                        }
                        self.set_status(t("Cancelling..."));
                    }
                }
            }
            Msg::BenchmarkWindowClosed => {
                let running = self
                    .benchmark
                    .as_ref()
                    .is_some_and(|view| view.running.get());
                if running {
                    if let Some(token) = &self.cancel {
                        token.cancel();
                    }
                    self.set_status(t("Cancelling..."));
                }
                self.benchmark = None;
            }

            Msg::CreateFolder(name) => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                let Some(archive) = panel.archive.clone() else {
                    // A plain folder: just make the directory.
                    let path = panel.folder.join(name.trim());
                    match std::fs::create_dir(&path) {
                        Ok(()) => {
                            self.set_status(tr_format(
                                "Created %1",
                                &[&path.display().to_string()],
                            ));
                            sender.input(Msg::Refresh(self.active));
                        }
                        Err(error) => {
                            self.set_status(tr_format(
                                "%1: %2",
                                &[&path.display().to_string(), &error.to_string()],
                            ));
                        }
                    }
                    return;
                };

                // 7-Zip stores a folder as an empty directory entry.
                // Inside a subfolder of the archive the entry carries
                // that folder's path too.
                let target = if panel.inner.is_empty() {
                    name
                } else {
                    format!("{}/{}", panel.inner, name)
                };
                let staging =
                    std::env::temp_dir().join(format!("zipbox-{}-folder", std::process::id()));
                let _ = std::fs::remove_dir_all(&staging);
                if std::fs::create_dir_all(staging.join(&target)).is_err() {
                    self.set_status(t("Cannot create a temporary folder"));
                    return;
                }

                let mut request = CompressRequest::new(&archive);
                request.append = true;
                request.items = vec![target];
                request.working_dir = Some(staging);
                request.level = 0;
                request.password = panel.password.clone();
                request.work_dir = self.work_dir_path();
                self.pending = Pending::Compress(request.clone());
                self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                self.set_status(t("Creating a folder..."));
            }

            Msg::TestArchive => {
                let Some(engine) = self.engine.clone() else {
                    self.set_status(t("7-Zip engine not found"));
                    return;
                };
                let panel = self.active();
                if let Some(archive) = panel.archive.clone() {
                    let request = SimpleRequest {
                        archive,
                        password: panel.password.clone(),
                        work_dir: self.work_dir_path(),
                        ..Default::default()
                    };
                    jobs::simple(notifier(&sender), engine, request, "test");
                    self.set_status(t("Testing the archive..."));
                    return;
                }
                // A folder: the selected archives are tested, one after
                // another, the way the shell extension does it.
                let queue: Vec<PathBuf> = panel
                    .selected
                    .iter()
                    .filter(|name| is_archive_name(name))
                    .map(|name| panel.folder.join(name))
                    .filter(|path| path.is_file())
                    .collect();
                if queue.is_empty() {
                    self.set_status(t("Select something to test"));
                    return;
                }
                self.test_next(queue, engine, &sender);
            }

            Msg::OpenSelected => {
                if let Some(panel) = match self.active {
                    Side::Left => Some(&self.left),
                    Side::Right => Some(&self.right),
                } {
                    if let Some(entry) = panel
                        .selected
                        .first()
                        .and_then(|name| panel.rows.iter().find(|r| r.name == *name))
                    {
                        let (name, is_dir) = (entry.name.clone(), entry.is_dir);
                        sender.input(Msg::ActivateRow(self.active, name, is_dir));
                    }
                }
            }

            Msg::AskPassword(request) => {
                let request = *request;
                // A nested listing has no generic Pending state: the
                // dialog is shown directly and the answer is handled by
                // Pending::NestedList.
                if let PasswordRequest::Nested { .. } = &request {
                    self.password_open = true;
                    show_password_dialog(root, request, sender.clone());
                    return;
                }
                let pending = match &request {
                    PasswordRequest::Open { side, path } => Pending::Open(*side, path.clone()),
                    PasswordRequest::List {
                        side,
                        path,
                        request,
                    } => Pending::List {
                        side: *side,
                        path: path.clone(),
                        request: request.clone(),
                    },
                    PasswordRequest::Extract { request, target } => {
                        // An extraction that stopped for the password
                        // keeps what it was doing: a batch keeps its
                        // queue, a checked plan keeps its choices, and a
                        // single extraction waits for its answer.
                        match std::mem::replace(&mut self.pending, Pending::Nothing) {
                            pending @ Pending::ExtractCheck { .. } => pending,
                            pending @ Pending::Extract { .. } => pending,
                            queue @ Pending::ExtractBatch { .. } => queue,
                            _ => Pending::Extract {
                                request: request.clone(),
                                target: target.clone(),
                                plan: jobs::ExtractPlan::default(),
                            },
                        }
                    }
                    PasswordRequest::Compress { request } => Pending::Compress(request.clone()),
                    PasswordRequest::Test { path } => {
                        // A test run that stopped for the password keeps
                        // its queue; a prompt from anywhere else starts a
                        // single test.
                        match std::mem::replace(&mut self.pending, Pending::Nothing) {
                            queue @ Pending::TestBatch { .. } => queue,
                            _ => Pending::TestBatch {
                                current: path.clone(),
                                remaining: Vec::new(),
                            },
                        }
                    }
                    // Nested passwords are handled directly by
                    // JobResult::NestedPassword; no generic prompt waits
                    // in Pending for them.
                    PasswordRequest::Nested { .. } => return,
                };
                // A password the user asked to keep is reused without
                // asking again, so a batch of archives with the same
                // password asks only once.
                if let Some(password) = self.remembered_password.clone() {
                    self.pending = pending;
                    sender.input(Msg::PasswordAnswered(PasswordResponse {
                        password,
                        accepted: true,
                        remember: true,
                    }));
                    return;
                }
                self.password_open = true;
                self.pending = pending;
                show_password_dialog(root, request, sender.clone());
            }

            Msg::PasswordAnswered(response) => {
                self.password_open = false;
                if !response.accepted {
                    self.pending = Pending::Nothing;
                    self.extract_baseline = None;
                    self.extract_batch = None;
                    self.progress = None;
                    self.started = None;
                    self.cancel = None;
                    self.set_status(t("Cancelled"));
                    self.report_extraction_errors();
                    // The prompt was paused in front of the queue: with it
                    // gone, whatever was waiting must run now.
                    self.drain_queue(&sender);
                    return;
                }
                let password = response.password;
                if response.remember {
                    self.remembered_password = Some(password.clone());
                }
                match std::mem::replace(&mut self.pending, Pending::Nothing) {
                    Pending::Open(side, path) => {
                        self.panel_mut(side).password = password;
                        sender.input(Msg::OpenArchive(side, path));
                    }
                    Pending::List {
                        side,
                        path,
                        mut request,
                    } => {
                        request.password = password.clone();
                        self.panel_mut(side).password = password;
                        self.pending = Pending::List {
                            side,
                            path: path.clone(),
                            request: request.clone(),
                        };
                        if let Some(engine) = self.engine.clone() {
                            let token =
                                jobs::list_archive(notifier(&sender), side, engine, request, path);
                            self.panel_mut(side).listing = Some(token);
                        }
                    }
                    Pending::NestedList {
                        side,
                        path,
                        label,
                        mut request,
                    } => {
                        request.password = password.clone();
                        self.panel_mut(side).nested_password = password;
                        self.pending = Pending::NestedList {
                            side,
                            path: path.clone(),
                            label,
                            request: request.clone(),
                        };
                        if let Some(engine) = self.engine.clone() {
                            jobs::list_archive(notifier(&sender), side, engine, request, path);
                        }
                    }
                    Pending::ExtractCheck {
                        mut request,
                        target,
                        ask,
                    } => {
                        request.password = password;
                        self.pending = Pending::ExtractCheck {
                            request: request.clone(),
                            target: target.clone(),
                            ask,
                        };
                        if let Some(engine) = self.engine.clone() {
                            self.cancel = Some(jobs::check_extract(
                                notifier(&sender),
                                engine,
                                request,
                                target,
                            ));
                        }
                    }
                    Pending::Extract {
                        mut request,
                        target,
                        plan,
                    } => {
                        request.password = password;
                        if let Some(engine) = self.engine.clone() {
                            self.start_planned_extraction(request, target, plan, engine, &sender);
                        }
                    }
                    Pending::ExtractBatch {
                        mut current,
                        mut remaining,
                    } => {
                        // The password applies to the archive that
                        // stopped and to every archive in the queue:
                        // they were selected together and the user gave
                        // one password for all of them.
                        self.remembered_password = Some(password.clone());
                        current.0.password = password.clone();
                        for (request, _) in &mut remaining {
                            request.password = password.clone();
                        }
                        let mut queue = vec![current];
                        queue.extend(remaining);
                        if let Some(engine) = self.engine.clone() {
                            self.restart_extraction(queue, engine, &sender);
                        }
                    }
                    Pending::Compress(mut request) => {
                        request.password = password;
                        self.pending = Pending::Compress(request.clone());
                        if let Some(engine) = self.engine.clone() {
                            self.cancel = Some(jobs::compress(notifier(&sender), engine, request));
                        }
                    }
                    Pending::TestBatch { current, remaining } => {
                        self.pending = Pending::TestBatch {
                            current: current.clone(),
                            remaining,
                        };
                        if let Some(engine) = self.engine.clone() {
                            let request = SimpleRequest {
                                archive: current,
                                password,
                                work_dir: self.work_dir_path(),
                                ..Default::default()
                            };
                            self.cancel =
                                Some(jobs::simple(notifier(&sender), engine, request, "test"));
                            self.set_status(t("Testing the archive..."));
                        }
                    }
                    Pending::Nested {
                        side,
                        mut request,
                        step,
                    } => {
                        if let Some(level) = request.steps.get_mut(step) {
                            level.password = password;
                        }
                        self.pending = Pending::Nested {
                            side,
                            request: request.clone(),
                            step,
                        };
                        if let Some(engine) = self.engine.clone() {
                            self.cancel = Some(jobs::materialize_nested(
                                notifier(&sender),
                                side,
                                engine,
                                request,
                                self.nested_cache_mb,
                            ));
                        }
                        self.set_status(t("Extracting..."));
                    }
                    Pending::Local { op } => {
                        self.pending = Pending::Local { op };
                    }
                    Pending::Nothing => {}
                }
            }

            Msg::Job(result) => self.handle(*result, &sender, root),

            Msg::ToggleTheme => {
                self.dark = !self.dark;
                if let Some(settings) = gtk4::Settings::default() {
                    settings.set_gtk_application_prefer_dark_theme(self.dark);
                }
            }
        }
    }

    fn update_view(&self, widgets: &mut Self::Widgets, _sender: ComponentSender<Self>) {
        {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static N: AtomicUsize = AtomicUsize::new(0);
            N.fetch_add(1, Ordering::Relaxed);
        }
        fill_panel(&self.left, &self.history, &widgets.left, self.show_parent);
        fill_panel(&self.right, &self.history, &widgets.right, self.show_parent);

        // Each panel keeps its own sort and view mode; the model is
        // applied here so a menu command and a column click end up in the
        // same state.
        apply_view_mode(&widgets.left, self.left.view_mode);
        apply_view_mode(&widgets.right, self.right.view_mode);
        // The switches at the bottom of each panel show that panel's
        // own state.
        widgets.left.hidden_toggle.set_active(self.left.show_hidden);
        widgets
            .right
            .hidden_toggle
            .set_active(self.right.show_hidden);
        widgets.left.view_large.set_active(self.left.view_mode == 0);
        widgets.left.view_small.set_active(self.left.view_mode == 1);
        widgets.left.view_list.set_active(self.left.view_mode == 2);
        widgets
            .left
            .view_details
            .set_active(self.left.view_mode == 3);
        widgets
            .right
            .view_large
            .set_active(self.right.view_mode == 0);
        widgets
            .right
            .view_small
            .set_active(self.right.view_mode == 1);
        widgets
            .right
            .view_list
            .set_active(self.right.view_mode == 2);
        widgets
            .right
            .view_details
            .set_active(self.right.view_mode == 3);
        apply_sort(&widgets.left, self.left.sort_key, self.left.sort_ascending);
        apply_sort(
            &widgets.right,
            self.right.sort_key,
            self.right.sort_ascending,
        );

        // A selection command runs here: this is the only place that can
        // reach the selection model of the lists.
        if let Some(op) = self.pending_select.borrow_mut().take() {
            let focused_extension = self
                .active()
                .focused
                .as_deref()
                .map(crate::file_item::extension_of)
                .unwrap_or_default();
            apply_select_op(panel_widgets(widgets, self.active), &op, &focused_extension);
        }

        // A single-panel window keeps the other panel's state, it only
        // hides it, so F9 brings it back where it was.
        widgets
            .left
            .container
            .set_visible(self.two_panels || self.active == Side::Left);
        widgets
            .right
            .container
            .set_visible(self.two_panels || self.active == Side::Right);

        // View ▸ Path Bar hides the address row of both panels.
        widgets.left.path_bar.set_visible(self.show_path_bar);
        widgets.right.path_bar.set_visible(self.show_path_bar);

        widgets.archive_group.set_visible(self.show_archive_toolbar);
        widgets.file_group.set_visible(self.show_standard_toolbar);
        widgets.view_group.set_visible(self.show_standard_toolbar);
        widgets
            .toolbar_separator
            .set_visible(self.show_archive_toolbar && self.show_standard_toolbar);
        widgets
            .file_view_separator
            .set_visible(self.show_standard_toolbar);
        widgets
            .toolbar
            .set_visible(self.show_archive_toolbar || self.show_standard_toolbar);
        for button in &widgets.toolbar_buttons {
            button.label.set_visible(self.show_button_text);
            // The toggles show the state the model holds.
            if let Some(toggle) = button.button.downcast_ref::<gtk::ToggleButton>() {
                toggle.set_active(match button.action {
                    "two-panels" => self.two_panels,
                    _ => false,
                });
            }
            button
                .image
                .set_pixel_size(if self.large_buttons { 32 } else { 24 });
            button
                .button
                .set_height_request(if self.large_buttons { 48 } else { -1 });
        }

        // The Favorites menu shows the stored paths; rebuild it only when
        // one of the slots changed.
        let signature = self
            .bookmarks
            .iter()
            .map(|slot| slot.as_deref().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\u{1f}");
        if widgets.favorites_rendered != signature {
            widgets.favorites_rendered = signature;
            menu::fill_favorites(&widgets.favorites, &self.bookmarks);
        }
        // The timestamp samples follow the UTC switch immediately; the
        // View menu refreshes them again whenever it opens.
        let utc = crate::file_item::timestamp_utc();
        if widgets.date_utc != utc {
            widgets.date_utc = utc;
            menu::refresh_dates(&widgets.date_group, widgets.date_position, &widgets.dates);
        }

        // Submenus whose entries can all be unavailable hide as a whole;
        // an empty popover would be worse than a grey entry.
        let favorites_add_visible = !self.active().is_archive();
        if widgets.favorites_add_visible != favorites_add_visible {
            widgets.favorites_add_visible = favorites_add_visible;
            menu::set_favorites_add(&widgets.favorites_add, favorites_add_visible);
        }
        let crc_visible = self.command_enabled(Command::Crc("SHA256"));
        if widgets.crc_visible != crc_visible {
            widgets.crc_visible = crc_visible;
            menu::set_crc_submenu(&widgets.crc_section, crc_visible);
        }
        // Inside an archive without any stored bookmark the Favorites
        // menu has no entries at all; take the whole menu away instead
        // of opening an empty popover.
        let favorites_visible =
            favorites_add_visible || self.bookmarks.iter().any(|bookmark| bookmark.is_some());
        widgets.favorites_button.set_visible(favorites_visible);

        // Recent archives change only when one is opened.
        let recent_signature = self.recent.join("\u{1f}");
        if widgets.recent_rendered != recent_signature {
            widgets.recent_rendered = recent_signature;
            menu::fill_recent(&widgets.recent, &self.recent);
        }
        let recent_visible = self
            .recent
            .iter()
            .any(|path| std::path::Path::new(path).exists());
        if widgets.recent_visible != recent_visible {
            widgets.recent_visible = recent_visible;
            menu::set_recent_section(&widgets.recent_section, &widgets.recent, recent_visible);
        }

        update_actions(self, widgets);

        widgets.status.set_text(&self.status);
        match &self.progress {
            Some((percent, file)) => {
                widgets.progress_active.set(true);
                widgets.progress.set_visible(true);
                widgets
                    .progress
                    .set_fraction((*percent).clamp(0, 100) as f64 / 100.0);

                // The progress window follows the same report: the bar,
                // the file, and how long it has been running with an
                // estimate of what is left.
                let fraction = (*percent).clamp(0, 100) as f64 / 100.0;
                widgets.progress_op.set_text(&self.status);
                widgets.progress_file.set_text(file);
                widgets.progress_bar.set_fraction(fraction);
                let log = self
                    .progress_files
                    .iter()
                    .rev()
                    .take(40)
                    .rev()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                if widgets.progress_log_text != log {
                    widgets.progress_log_text.clear();
                    widgets.progress_log_text.push_str(&log);
                    widgets.progress_log.buffer().set_text(&log);
                }
                // Fast operations do not need a window flashing and
                // disappearing; wait a moment before opening it and
                // leave it alone if the job has finished by then or
                // the user already closed it.
                if !widgets.progress_window.is_visible()
                    && !widgets.progress_timer_armed.replace(true)
                {
                    let window = widgets.progress_window.clone();
                    let active = widgets.progress_active.clone();
                    gtk4::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(250),
                        move || {
                            if active.get() {
                                window.set_visible(true);
                            }
                        },
                    );
                }
                if self.queued.is_empty() {
                    widgets.progress_queue.set_visible(false);
                } else {
                    let count = self.queued.len().to_string();
                    let mut text = tr_format("%1 task(s) waiting", &[&count]);
                    for message in self.queued.iter().take(6) {
                        text.push_str("\n• ");
                        text.push_str(&task_label(message));
                    }
                    if self.queued.len() > 6 {
                        text.push_str("\n…");
                    }
                    widgets.progress_queue.set_text(&text);
                    widgets.progress_queue.set_visible(true);
                }
                let paused = self
                    .cancel
                    .as_ref()
                    .map(|token| token.is_paused())
                    .unwrap_or(false);
                let pause_label = if paused { t("Resume") } else { t("Pause") };
                widgets.progress_pause.set_label(&pause_label);
                widgets.progress_pause.set_sensitive(self.cancel.is_some());
                let elapsed = self
                    .started
                    .map(|start| start.elapsed().as_secs())
                    .unwrap_or(0);
                let estimate = if *percent > 0 {
                    let total = elapsed.saturating_mul(100) / *percent as u64;
                    Some(total.saturating_sub(elapsed))
                } else {
                    None
                };
                widgets.progress_time.set_text(&match estimate {
                    Some(left) => tr_format(
                        "%1 elapsed, about %2 left",
                        &[&clock_text(elapsed), &clock_text(left)],
                    ),
                    None => tr_format("%1 elapsed", &[&clock_text(elapsed)]),
                });
            }
            None => {
                widgets.progress_active.set(false);
                widgets.progress_timer_armed.set(false);
                widgets.progress_log_text.clear();
                widgets.progress.set_visible(false);
                if widgets.progress_window.is_visible() {
                    widgets.progress_window.set_visible(false);
                }
            }
        }

        // A failed extraction reports after its work has stopped: the
        // progress window is gone by now, so the modal dialog stands
        // alone over the panel and cannot be missed.
        let report = self.error_dialog.borrow().clone();
        if let Some(report) = report {
            if let Some(window) = widgets
                .status
                .root()
                .and_downcast::<gtk::ApplicationWindow>()
            {
                *self.error_dialog.borrow_mut() = None;
                dialogs::show_error_dialog(&window, &report);
            }
        }

        if let Some(target) = self.focus_request.borrow_mut().take() {
            match target {
                FocusTarget::Path(side) => {
                    // A hidden path bar cannot take the keyboard.
                    if self.show_path_bar {
                        panel_widgets(widgets, side).path_edit.grab_focus();
                    }
                }
                FocusTarget::List(side) => {
                    let panel = panel_widgets(widgets, side);
                    if panel.stack.visible_child_name().as_deref() == Some("icons") {
                        panel.grid.grab_focus();
                    } else {
                        panel.view.grab_focus();
                    }
                }
            }
        }
    }
}

/// Starts the configured editor, or the desktop's default application.
pub(super) fn open_editor(editor: &str, path: &Path) -> Result<(), String> {
    if !editor.trim().is_empty() && std::env::var_os("SNAP").is_none() {
        return std::process::Command::new(editor.trim())
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    let uri = gtk4::gio::File::for_path(path).uri();
    gtk4::gio::AppInfo::launch_default_for_uri(&uri, None::<&gtk4::gio::AppLaunchContext>)
        .map_err(|error| error.to_string())
}

/// The user actions that start a long job and must wait for the current
/// one instead of replacing it.
/// What an incoming message does while a job is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BusyRoute {
    /// Nothing is running, or this message does not compete with the job.
    Run,
    /// A long operation: keep it for when the current job ends.
    Queue,
    /// A dialog command: refuse it rather than queue it, because a
    /// cancelled dialog would leave a queued message with nothing to run.
    Refuse,
}

fn busy_route(busy: bool, msg: &Msg) -> BusyRoute {
    if !busy {
        return BusyRoute::Run;
    }
    if is_queued_operation(msg) || is_queueable_command(msg) {
        BusyRoute::Queue
    } else if is_operation_command(msg) {
        BusyRoute::Refuse
    } else {
        BusyRoute::Run
    }
}

fn is_queued_operation(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::TestArchive
            | Msg::ExtractQuick { .. }
            | Msg::AddQuick { .. }
            | Msg::ExtractArchives(_)
            | Msg::ExtractChosen(_)
            | Msg::CompressChosen(_)
            | Msg::DeleteConfirmed { .. }
            | Msg::RenameTo(_)
            | Msg::CopyTo(_)
            | Msg::MoveTo(_)
            | Msg::CreateFolder(_)
            | Msg::CreateFile(_)
            | Msg::MakeLink { .. }
            | Msg::SplitFile(_)
            | Msg::CombineTo(_)
            | Msg::Dropped { .. }
    )
}

/// Commands that start work with no dialog of their own.
///
/// They wait in the queue like the direct messages they turn into; the
/// menu and the toolbar send every entry through [`Msg::Command`], so
/// without this the queue could never be reached from the window.
fn is_queueable_command(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::Command(
            Command::ExtractHere
                | Command::ExtractToName
                | Command::Test
                | Command::AddSevenZip
                | Command::AddZip
        )
    )
}

/// Menu/toolbar commands that open a dialog; they are refused while a
/// job runs instead of being queued, so a cancelled dialog cannot leave
/// the queue stuck.
fn is_operation_command(msg: &Msg) -> bool {
    let Msg::Command(command) = msg else {
        return false;
    };
    matches!(
        command,
        Command::OpenDialog
            | Command::Add
            | Command::Extract
            | Command::Delete
            | Command::Rename
            | Command::CopyTo
            | Command::MoveTo
            | Command::Split
            | Command::Combine
            | Command::CreateFolder
            | Command::CreateFile
            | Command::Link
    )
}

fn task_label(msg: &Msg) -> String {
    match msg {
        Msg::TestArchive => t("Test Archive"),
        Msg::ExtractQuick { into_own_folder } => {
            if *into_own_folder {
                t("Extract to Folder")
            } else {
                t("Extract Here")
            }
        }
        Msg::AddQuick { zip } => {
            if *zip {
                t("Add to .zip")
            } else {
                t("Add to .7z")
            }
        }
        Msg::Command(
            Command::ExtractHere
            | Command::ExtractToName
            | Command::Test
            | Command::AddSevenZip
            | Command::AddZip,
        ) => task_label(&match msg {
            Msg::Command(Command::ExtractHere) => Msg::ExtractQuick {
                into_own_folder: false,
            },
            Msg::Command(Command::ExtractToName) => Msg::ExtractQuick {
                into_own_folder: true,
            },
            Msg::Command(Command::Test) => Msg::TestArchive,
            Msg::Command(Command::AddSevenZip) => Msg::AddQuick { zip: false },
            _ => Msg::AddQuick { zip: true },
        }),
        Msg::ExtractArchives(_) | Msg::ExtractChosen(_) => t("Extract files..."),
        Msg::CompressChosen(_) => t("Add to Archive..."),
        Msg::DeleteConfirmed { .. } => t("Delete"),
        Msg::RenameTo(_) => t("Rename"),
        Msg::CopyTo(_) => t("Copy To..."),
        Msg::MoveTo(_) => t("Move To..."),
        Msg::CreateFolder(_) => t("New Folder"),
        Msg::CreateFile(_) => t("Create File"),
        Msg::MakeLink { .. } => t("Link"),
        Msg::SplitFile(_) => t("Split File"),
        Msg::CombineTo(_) => t("Combine Files"),
        Msg::Dropped { .. } => t("Extract files..."),
        _ => t("Ready"),
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn operations_queue_but_navigation_does_not() {
        assert!(is_queued_operation(&Msg::TestArchive));
        assert!(is_queued_operation(&Msg::ExtractQuick {
            into_own_folder: true
        }));
        assert!(!is_queued_operation(&Msg::Command(Command::Add)));
        assert!(is_operation_command(&Msg::Command(Command::Add)));
        assert!(is_operation_command(&Msg::Command(Command::Delete)));
        assert!(!is_operation_command(&Msg::Refresh(Side::Left)));
        assert!(!is_operation_command(&Msg::Command(Command::Open)));
        assert!(!is_operation_command(&Msg::Command(Command::Quit)));
        // Commands with no dialog of their own wait in the queue.
        assert!(is_queueable_command(&Msg::Command(Command::ExtractHere)));
        assert!(is_queueable_command(&Msg::Command(Command::Test)));
        assert!(!is_operation_command(&Msg::Command(Command::ExtractHere)));
        assert!(!is_operation_command(&Msg::Command(Command::AddZip)));
    }

    #[test]
    fn a_busy_window_queues_operations_and_refuses_dialog_commands() {
        assert_eq!(busy_route(false, &Msg::TestArchive), BusyRoute::Run);
        assert_eq!(busy_route(true, &Msg::TestArchive), BusyRoute::Queue);
        assert_eq!(
            busy_route(true, &Msg::CopyTo(PathBuf::from("/tmp"))),
            BusyRoute::Queue
        );
        assert_eq!(
            busy_route(true, &Msg::Command(Command::Extract)),
            BusyRoute::Refuse
        );
        assert_eq!(
            busy_route(true, &Msg::Command(Command::ExtractHere)),
            BusyRoute::Queue
        );
        assert_eq!(
            busy_route(true, &Msg::Command(Command::AddZip)),
            BusyRoute::Queue
        );
        // Everything that does not start a job keeps working: looking
        // around while a compression runs must not be blocked.
        assert_eq!(busy_route(true, &Msg::Refresh(Side::Left)), BusyRoute::Run);
        assert_eq!(
            busy_route(true, &Msg::Navigate(Side::Left, PathBuf::from("/tmp"))),
            BusyRoute::Run
        );
        assert_eq!(busy_route(true, &Msg::CancelJob), BusyRoute::Run);
    }

    #[test]
    fn queued_operations_keep_their_order() {
        let mut queue = std::collections::VecDeque::new();
        let messages = [
            Msg::TestArchive,
            Msg::CopyTo(PathBuf::from("/a")),
            Msg::MoveTo(PathBuf::from("/b")),
        ];
        for msg in messages {
            if busy_route(true, &msg) == BusyRoute::Queue {
                queue.push_back(msg);
            }
        }

        assert_eq!(queue.len(), 3);
        assert!(matches!(queue.pop_front(), Some(Msg::TestArchive)));
        assert!(matches!(queue.pop_front(), Some(Msg::CopyTo(_))));
        assert!(matches!(queue.pop_front(), Some(Msg::MoveTo(_))));
    }
}
