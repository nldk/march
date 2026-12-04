//! The Studio: screens, the open project, the frame loop (shortcuts,
//! background jobs, file watching, live checking, autosave) and applying
//! the actions panels queue. Independent of eframe so tests drive it with
//! egui_kittest; `main.rs` wraps it in an `eframe::App`.

use crate::actions::Action;
use crate::close::{CloseChoice, CloseGuard};
use crate::conflict::ConflictQueue;
use crate::dialogs::{
    self, CloseAnswer, ConflictAnswer, FolderPicker, NewDeclPrompt, NewProjectAnswer,
    NewProjectForm, PickFor, SettingsRequest,
};
use crate::dock::Viewer;
use crate::jobs::{
    ConsoleDiag, DiagSource, JobEvent, JobKind, JobRequest, LineKind, Toolchain, spawn_job,
};
use crate::layout::{self, SceneKind, SceneTab, Tab};
use crate::packs::{StudioPackInfo, studio_info};
use crate::panels::console::Console;
use crate::panels::hierarchy::HierarchyState;
use crate::panels::map::MapPanel;
use crate::panels::project::{ProjectPanel, set_toml_string};
use crate::panels::scene::CodeTabs;
use crate::seams::{self, Toasts, Views, Workspace};
use crate::settings::{RecentProjects, Settings, ThemeChoice, now_secs};
use crate::toolbar::{self, StatusState, ToolbarState};
use crate::welcome;
use egui::{Key, KeyboardShortcut, Modifiers};
use egui_dock::{DockArea, DockState};
use march_build::variant::{DEFAULT_VARIANT, VariantSpec};
use march_diagnostics::LineIndex;
use march_driver::GameSource;
use march_edit::{DeclPath, EditError, EditOp, ExternalChange};
use march_gamepack::{GamePack, Os};
use march_project::Manifest;
use march_studio_ui::{Selection, SpriteCache, Theme};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

const POLL_EVERY: Duration = Duration::from_millis(1000);
const CHECK_DEBOUNCE: Duration = Duration::from_millis(150);
const LAYOUT_SAVE_EVERY: Duration = Duration::from_secs(2);
const LOG_POLL_EVERY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Project,
}

struct RunningJob {
    kind: JobKind,
    rx: Receiver<JobEvent>,
    started: Instant,
}

/// The game's error log, re-read when it changes after ▶ Play.
struct LogWatch {
    path: PathBuf,
    modified: Option<SystemTime>,
    checked: Instant,
}

pub struct ProjectState {
    pub root: PathBuf,
    pub name: String,
    info: &'static StudioPackInfo,
    variants: Vec<String>,
    variant: String,
    pub ws: Workspace,
    dock: DockState<Tab>,
    pub selection: Selection,
    theme: Theme,
    sprites: SpriteCache,
    /// Pending map-picker request from a view (Studio part 2).
    pub picker: march_studio_ui::Picker,
    /// What the Map tab highlights (filter preview, Studio part 2).
    pub highlight: march_studio_ui::MapHighlight,
    /// The open map picker and the map it shows (Studio part 2).
    pub map_picker: march_studio_map::PickerHost,
    views: Views,
    /// The Map tab and the loaded map (Studio part 2).
    map: MapPanel,
    hierarchy: HierarchyState,
    pub console: Console,
    project_panel: ProjectPanel,
    code: CodeTabs,
    job: Option<RunningJob>,
    pending_force: Option<Vec<PathBuf>>,
    conflicts: ConflictQueue,
    new_decl: Option<NewDeclPrompt>,
    last_poll: Instant,
    seen_version: u64,
    changed_at: Instant,
    checked_version: Option<u64>,
    shown_check: Option<u64>,
    saved_layout: String,
    layout_saved_at: Instant,
    watch: Option<LogWatch>,
    game_install: Option<PathBuf>,
    default_mod_dir: Option<PathBuf>,
    error_log: Option<PathBuf>,
    notify_set: bool,
    checked_variant: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloseTarget {
    Window,
    Project,
    /// Close, then open the same project again (Reload).
    Reload,
}

pub struct Studio {
    pub settings: Settings,
    pub recent: RecentProjects,
    toolchain: Toolchain,
    project: Option<Box<ProjectState>>,
    pub toasts: Toasts,
    applied_theme: Option<ThemeChoice>,
    fonts: bool,
    close: CloseGuard,
    close_target: CloseTarget,
    picker: Option<FolderPicker>,
    new_project: Option<NewProjectForm>,
    settings_open: bool,
    /// Settings or recent projects changed since `take_persist`.
    persist: bool,
    /// Actions to apply on the next frame (`Studio::queue`).
    queued: Vec<Action>,
}

fn describe(e: &EditError) -> String {
    e.to_string()
}

/// Sum of document versions and count: changes whenever any text changes.
fn ws_version(ws: &Workspace) -> u64 {
    ws.documents()
        .map(|d| d.version.wrapping_add(1))
        .fold(0u64, u64::wrapping_add)
}

fn dirty_files(ws: &Workspace) -> Vec<PathBuf> {
    ws.documents()
        .filter(|d| d.dirty)
        .map(|d| d.path.clone())
        .collect()
}

impl Studio {
    // `Toasts` is a unit struct in the pinned march-studio-ui skeleton.
    #[allow(clippy::default_constructed_unit_structs)]
    pub fn new(settings: Settings, recent: RecentProjects, toolchain: Toolchain) -> Studio {
        Studio {
            settings,
            recent,
            toolchain,
            project: None,
            toasts: Toasts::default(),
            applied_theme: None,
            fonts: false,
            close: CloseGuard::default(),
            close_target: CloseTarget::Window,
            picker: None,
            new_project: None,
            settings_open: false,
            persist: false,
            queued: Vec::new(),
        }
    }

    pub fn screen(&self) -> Screen {
        if self.project.is_some() {
            Screen::Project
        } else {
            Screen::Welcome
        }
    }

    pub fn project(&self) -> Option<&ProjectState> {
        self.project.as_deref()
    }

    pub fn project_mut(&mut self) -> Option<&mut ProjectState> {
        self.project.as_deref_mut()
    }

    /// Applies `action` on the next frame, as if a panel had asked.
    pub fn queue(&mut self, action: Action) {
        self.queued.push(action);
    }

    pub fn is_dirty(&self) -> bool {
        self.project
            .as_ref()
            .is_some_and(|p| p.ws.documents().any(|d| d.dirty))
    }

    /// Whether settings or recent projects changed (the app then writes
    /// them to eframe storage); resets the flag.
    pub fn take_persist(&mut self) -> bool {
        std::mem::take(&mut self.persist)
    }

    /// Opens the project at `dir` (or the project folder above it).
    pub fn open_project(&mut self, dir: &Path) -> Result<(), String> {
        let root = march_build::project::find_root(dir).map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(root.join("mod.toml"))
            .map_err(|e| format!("{}: {e}", root.join("mod.toml").display()))?;
        let manifest = Manifest::parse(&text).map_err(|e| format!("mod.toml: {e}"))?;
        let game = manifest.r#mod.game.clone();
        let registration = self
            .toolchain
            .packs
            .iter()
            .find(|r| r.id == game)
            .ok_or_else(|| format!("this Studio has no game pack `{game}` (mod.toml: game)"))?;
        // Like `march build`: the installed game's synced effect list
        // (`march pack sync`), or a note saying to sync.
        let setup =
            march_build::session::open_game(registration, self.settings.game_dir.clone(), None)
                .map_err(|e| e.to_string())?;
        let pack: Arc<dyn GamePack> = Arc::from(setup.pack);
        let game_install = setup.game_install;
        let default_mod_dir = pack.default_mod_dir(Os::current());
        let error_log = march_build::checks::error_log_path(&*pack);
        let mut map = MapPanel::new(&root, pack.clone(), game_install.clone());
        let mut ws = Workspace::open(&root, pack).map_err(|e| describe(&e))?;
        ws.set_game_source(GameSource::Install(game_install.clone()));
        let mut variants = vec![DEFAULT_VARIANT.to_owned()];
        variants.extend(
            manifest
                .variants
                .keys()
                .filter(|k| *k != DEFAULT_VARIANT)
                .cloned(),
        );
        let name = manifest.r#mod.name.clone();
        let mut console = Console::default();
        console.push(
            LineKind::Info,
            format!("Opened {} ({})", name, root.display()),
        );
        for note in setup.notes {
            console.push(LineKind::Warning, format!("note: {note}"));
        }
        let info = studio_info(&game);
        map.set_infrastructure_building(
            Some(info.infrastructure_building).filter(|b| !b.is_empty()),
        );
        if game_install.is_none() {
            console.push(
                LineKind::Warning,
                format!(
                    "No install of {} found: icons show placeholders and game data is limited. \
                     Set the game folder in Settings.",
                    info.game_name
                ),
            );
        }
        let now = Instant::now();
        let state = ProjectState {
            info,
            variants,
            variant: DEFAULT_VARIANT.to_owned(),
            dock: layout::load_layout(&root),
            selection: Selection::None,
            theme: Theme::get(self.settings.theme.kind()),
            sprites: SpriteCache::new(game_install.clone(), root.clone()),
            picker: march_studio_ui::Picker::default(),
            highlight: march_studio_ui::MapHighlight::default(),
            map_picker: march_studio_map::PickerHost::new(),
            views: Views::default(),
            map,
            hierarchy: HierarchyState::default(),
            console,
            project_panel: ProjectPanel::default(),
            code: CodeTabs::default(),
            job: None,
            pending_force: None,
            conflicts: ConflictQueue::default(),
            new_decl: None,
            last_poll: now,
            seen_version: ws_version(&ws),
            changed_at: now - CHECK_DEBOUNCE,
            checked_version: None,
            shown_check: None,
            saved_layout: String::new(),
            layout_saved_at: now,
            watch: None,
            game_install,
            default_mod_dir,
            error_log,
            notify_set: false,
            checked_variant: DEFAULT_VARIANT.to_owned(),
            ws,
            root: root.clone(),
            name: name.clone(),
        };
        self.recent.touch(&root, &name, now_secs());
        self.persist = true;
        self.project = Some(Box::new(state));
        Ok(())
    }

    fn open_or_toast(&mut self, dir: &Path) {
        if let Err(e) = self.open_project(dir) {
            self.toasts.error(format!("Cannot open the project: {e}"));
        }
    }

    /// Reads the open project again from disk: closes it (saving the
    /// layout, dropping unsaved changes — callers ask first) and opens the
    /// same folder, so sources, mod.toml and the game data are read anew.
    fn reload_project(&mut self) {
        let Some(root) = self.project.as_ref().map(|p| p.root.clone()) else {
            return;
        };
        self.close_project();
        match self.open_project(&root) {
            Ok(()) => {
                if let Some(p) = &mut self.project {
                    p.console
                        .push(LineKind::Info, "Reloaded the project from disk".to_owned());
                    self.toasts.info(format!("Reloaded {}", p.name));
                }
            }
            Err(e) => self.toasts.error(format!("Cannot reload the project: {e}")),
        }
    }

    /// Saves the layout and forgets the project.
    pub fn close_project(&mut self) {
        if let Some(p) = &mut self.project {
            let _ = layout::save_layout(&p.root, &p.dock);
            p.map.save_if_changed();
        }
        self.project = None;
    }

    /// Called when the app exits.
    pub fn on_exit(&mut self) {
        if let Some(p) = &mut self.project {
            let _ = layout::save_layout(&p.root, &p.dock);
            p.map.save_if_changed();
        }
    }

    // -----------------------------------------------------------------
    // Frame
    // -----------------------------------------------------------------

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.fonts {
            seams::install_fonts(&ctx);
            self.fonts = true;
        }
        if self.applied_theme != Some(self.settings.theme) {
            seams::apply_theme(&ctx, self.settings.theme.kind());
            self.applied_theme = Some(self.settings.theme);
            if let Some(p) = &mut self.project {
                p.theme = Theme::get(self.settings.theme.kind());
            }
        }
        let mut actions = std::mem::take(&mut self.queued);
        self.handle_close_request(&ctx);
        if self.project.is_some() {
            self.tick(&ctx);
            if !self.modal_open() {
                shortcuts(&ctx, &mut actions);
            }
        }

        match self.project.as_deref_mut() {
            None => {
                self.toasts.set_bottom_inset(0.0);
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(ctx.global_style().visuals.faint_bg_color))
                    .show(ui, |ui| {
                        let before = self.settings.theme;
                        welcome::ui(ui, &self.recent, &mut self.settings.theme, &mut actions);
                        if before != self.settings.theme {
                            self.persist = true;
                        }
                    });
            }
            Some(p) => project_ui(ui, p, &self.settings, &mut self.toasts, &mut actions),
        }

        // A view asked for the map picker: show it, write what is chosen.
        if let Some(p) = self.project.as_deref_mut() {
            p.map_picker
                .frame(&ctx, &mut p.picker, &mut p.ws, &mut self.toasts);
        }
        self.dialogs(&ctx, &mut actions);
        for action in actions {
            self.apply(&ctx, action);
        }
        self.toasts.ui(&ctx);
    }

    fn modal_open(&self) -> bool {
        self.picker.is_some()
            || self.new_project.is_some()
            || self.close.prompting()
            || self.project.as_ref().is_some_and(|p| {
                p.new_decl.is_some()
                    || p.pending_force.is_some()
                    || !p.conflicts.is_empty()
                    || p.map_picker.is_open()
            })
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        self.close_target = CloseTarget::Window;
        let dirty = self.is_dirty();
        if !self.close.on_close_requested(dirty) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    /// Background work each frame: jobs, file watching, checking,
    /// autosave, layout saving, the game log.
    fn tick(&mut self, ctx: &egui::Context) {
        let autosave = self.settings.autosave;
        let Some(p) = self.project.as_deref_mut() else {
            return;
        };
        let now = Instant::now();

        // The map: loading, publishing it to the views, remembering the camera.
        p.map.tick(ctx);
        p.map.sync_setup(ctx, &p.ws);
        // One map for the Map tab and the map picker, with the project's
        // setups over the game's states in both.
        if let Some(m) = p.map.map() {
            p.map_picker.set_map(m.clone());
        }
        p.map_picker.set_state_override(p.map.state_override());

        // Job events.
        let mut finished = false;
        if let Some(job) = &p.job {
            loop {
                match job.rx.try_recv() {
                    Ok(event) => match event {
                        JobEvent::Line(kind, text) => p.console.push(kind, text),
                        JobEvent::Diagnostics(source, diags) => p.console.set_diags(source, diags),
                        JobEvent::NeedsForce(paths) => {
                            p.pending_force = Some(paths);
                            finished = true;
                        }
                        JobEvent::Launched => {
                            p.watch = p.error_log.clone().map(|path| LogWatch {
                                modified: modified(&path),
                                path,
                                checked: now,
                            });
                        }
                        JobEvent::Done { ok, summary } => {
                            if ok {
                                self.toasts.info(summary);
                            } else {
                                self.toasts.error(summary);
                            }
                            finished = true;
                        }
                    },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if finished {
            p.job = None;
        }

        // A finished background check repaints, so its results show at once.
        if !p.notify_set {
            let ctx = ctx.clone();
            p.ws.set_check_notify(Arc::new(move || ctx.request_repaint()));
            p.notify_set = true;
        }
        // The variant to check is the one selected in the toolbar.
        if p.checked_variant != p.variant {
            p.ws.set_variant(variant_spec(&p.variant), false);
            p.checked_variant = p.variant.clone();
            p.checked_version = None;
        }

        // Files changed on disk: the watcher's events every second, a full
        // rescan when the window gets the focus back (it may have missed
        // something while another program had it).
        let regained = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        if regained || now.duration_since(p.last_poll) >= POLL_EVERY {
            p.last_poll = now;
            let changes = if regained {
                p.ws.rescan()
            } else {
                p.ws.poll_external()
            };
            for change in changes {
                match change {
                    ExternalChange::Reloaded(f) => {
                        p.console.push(
                            LineKind::Info,
                            format!("Reloaded {} (changed on disk)", f.display()),
                        );
                    }
                    ExternalChange::Conflict(f) => p.conflicts.push(f),
                }
            }
            ctx.request_repaint_after(POLL_EVERY);
        }

        // Live check, debounced.
        let version = ws_version(&p.ws);
        if version != p.seen_version {
            p.seen_version = version;
            p.changed_at = now;
        }
        if p.checked_version != Some(version) && now.duration_since(p.changed_at) >= CHECK_DEBOUNCE
        {
            p.ws.request_check();
            p.checked_version = Some(version);
        } else if p.checked_version != Some(version) {
            ctx.request_repaint_after(CHECK_DEBOUNCE);
        }
        if let Some(snap) = p.ws.latest_check()
            && p.shown_check != Some(snap.version)
        {
            p.shown_check = Some(snap.version);
            let diags = snap
                .diagnostics
                .iter()
                .map(|(file, d)| live_diag(&p.ws, file, d))
                .collect();
            p.console.set_diags(DiagSource::Live, diags);
        }

        // Autosave: on a timer and when the window loses focus.
        let lost_focus = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        });
        if autosave && (p.ws.autosave_due(now) || (lost_focus && p.ws.documents().any(|d| d.dirty)))
        {
            match p.ws.save_all() {
                Ok(()) => p.console.push(LineKind::Info, "Autosaved."),
                Err(e) => self
                    .toasts
                    .error(format!("Autosave failed: {}", describe(&e))),
            }
        }

        // Layout file.
        if now.duration_since(p.layout_saved_at) >= LAYOUT_SAVE_EVERY {
            p.layout_saved_at = now;
            if let Ok(text) = serde_json::to_string(&p.dock)
                && text != p.saved_layout
                && layout::save_layout(&p.root, &p.dock).is_ok()
            {
                p.saved_layout = text;
            }
        }

        // The game's log after ▶ Play.
        if let Some(w) = &mut p.watch
            && now.duration_since(w.checked) >= LOG_POLL_EVERY
        {
            w.checked = now;
            let m = modified(&w.path);
            if m != w.modified && p.job.is_none() {
                w.modified = m;
                p.job = Some(start(JobKind::ReadLog, p, &self.settings, &self.toolchain));
            }
            ctx.request_repaint_after(LOG_POLL_EVERY);
        }
    }

    // -----------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------

    fn dialogs(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        // Settings window.
        if self.settings_open {
            let before = self.settings.clone();
            let (game, mod_dir) = match &self.project {
                Some(p) => (p.game_install.clone(), p.default_mod_dir.clone()),
                None => (None, None),
            };
            let mut open = true;
            match dialogs::settings_window(
                ctx,
                &mut open,
                &mut self.settings,
                game.as_deref(),
                mod_dir.as_deref(),
            ) {
                Some(SettingsRequest::PickGameDir) => {
                    self.picker = Some(FolderPicker::new(
                        PickFor::GameDir,
                        self.settings.game_dir.as_deref().or(game.as_deref()),
                    ));
                }
                Some(SettingsRequest::PickModDir) => {
                    self.picker = Some(FolderPicker::new(
                        PickFor::ModDir,
                        self.settings.mod_dir.as_deref().or(mod_dir.as_deref()),
                    ));
                }
                None => {}
            }
            self.settings_open = open;
            if before != self.settings {
                self.persist = true;
            }
        }

        // New project form (the folder picker can sit on top of it).
        if let Some(form) = &mut self.new_project
            && self.picker.is_none()
        {
            let games: Vec<&str> = self.toolchain.packs.iter().map(|r| r.id).collect();
            match dialogs::new_project(ctx, form, &games) {
                Some(NewProjectAnswer::Cancel) => self.new_project = None,
                Some(NewProjectAnswer::Browse) => {
                    let start = PathBuf::from(form.location.trim());
                    self.picker =
                        Some(FolderPicker::new(PickFor::NewProjectLocation, Some(&start)));
                }
                Some(NewProjectAnswer::Create { path, game }) => {
                    let registration =
                        &self.toolchain.packs[game.min(self.toolchain.packs.len() - 1)];
                    let created = march_build::new::new_project(&march_build::new::NewOptions {
                        path: path.clone(),
                        id: None,
                        game: registration.id.to_owned(),
                        game_version: march_build::new::default_game_version(
                            registration,
                            self.settings.game_dir.as_deref(),
                        ),
                        main_template: registration.main_template.to_owned(),
                    });
                    match created {
                        Ok(()) => {
                            self.new_project = None;
                            actions.push(Action::OpenProject(path));
                        }
                        Err(e) => form.error = Some(e.to_string()),
                    }
                }
                None => {}
            }
        }

        // Folder picker.
        if let Some(picker) = &mut self.picker
            && let Some(answer) = dialogs::folder_picker(ctx, picker)
        {
            let purpose = picker.purpose;
            self.picker = None;
            if let Some(dir) = answer {
                match purpose {
                    PickFor::OpenProject => actions.push(Action::OpenProject(dir)),
                    PickFor::NewProjectLocation => {
                        if let Some(f) = &mut self.new_project {
                            f.location = dir.display().to_string();
                        }
                    }
                    PickFor::GameDir => {
                        self.settings.game_dir = Some(dir);
                        self.persist = true;
                    }
                    PickFor::ModDir => {
                        self.settings.mod_dir = Some(dir);
                        self.persist = true;
                    }
                }
            }
        }

        // Unsaved changes on close.
        if self.close.prompting() {
            let dirty = self
                .project
                .as_ref()
                .map(|p| dirty_files(&p.ws))
                .unwrap_or_default();
            if let Some(answer) = dialogs::close_prompt(
                ctx,
                &self.close,
                &dirty,
                match self.close_target {
                    CloseTarget::Window => "closing",
                    CloseTarget::Project => "closing the project",
                    CloseTarget::Reload => "reloading",
                },
            ) {
                let choice = match answer {
                    CloseAnswer::SaveAll => CloseChoice::SaveAll,
                    CloseAnswer::Discard => CloseChoice::Discard,
                    CloseAnswer::Cancel => CloseChoice::Cancel,
                };
                let project = &mut self.project;
                self.close.choose(choice, || match project {
                    Some(p) => p.ws.save_all().map_err(|e| describe(&e)),
                    None => Ok(()),
                });
                if self.close.closing() {
                    match self.close_target {
                        CloseTarget::Window => {
                            self.on_exit();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        CloseTarget::Project => {
                            self.close_project();
                            self.close = CloseGuard::default();
                        }
                        CloseTarget::Reload => {
                            self.close = CloseGuard::default();
                            self.reload_project();
                        }
                    }
                }
            }
        }

        let Some(p) = self.project.as_deref_mut() else {
            return;
        };

        // External change while dirty.
        if let Some(file) = p.conflicts.front().map(Path::to_owned) {
            let Some(disk) = p.ws.conflict_text(&file).map(|d| d.map(str::to_owned)) else {
                // Resolved meanwhile (e.g. the file went back to our text).
                p.conflicts.pop();
                return;
            };
            let mine =
                p.ws.document(&file)
                    .map(|d| d.text.clone())
                    .unwrap_or_default();
            match dialogs::conflict(
                ctx,
                &file,
                &mine,
                disk.as_deref(),
                p.conflicts.show_diff,
                p.conflicts.len() - 1,
            ) {
                Some(ConflictAnswer::ToggleDiff) => p.conflicts.show_diff = !p.conflicts.show_diff,
                Some(answer) => {
                    let keep = answer == ConflictAnswer::KeepMine;
                    match p.ws.resolve_conflict(&file, keep) {
                        Ok(()) if !keep => self.toasts.info(format!(
                            "Loaded {} from disk; its undo history was cleared.",
                            file.display()
                        )),
                        Ok(()) => {}
                        Err(e) => self.toasts.error(describe(&e)),
                    }
                    p.conflicts.pop();
                }
                None => {}
            }
        }

        // Replace a mod folder MARCH did not install?
        if let Some(paths) = &p.pending_force {
            match dialogs::force_prompt(ctx, paths) {
                Some(true) => {
                    p.pending_force = None;
                    actions.push(Action::Run(JobKind::Play { force: true }));
                }
                Some(false) => {
                    p.pending_force = None;
                    p.console
                        .push(LineKind::Info, "Not installed; nothing was replaced.");
                }
                None => {}
            }
        }

        // Name for a new declaration.
        if let Some(prompt) = &mut p.new_decl
            && let Some(create) = dialogs::new_decl(ctx, prompt)
        {
            if !create {
                p.new_decl = None;
            } else {
                let name = prompt.name.trim().to_owned();
                let taken =
                    p.ws.decls()
                        .iter()
                        .any(|d| d.keyword == prompt.keyword && d.name == name);
                if !dialogs::valid_ident(&name) {
                    prompt.error =
                        Some("Use letters, digits and _ (not starting with a digit).".into());
                } else if taken {
                    prompt.error =
                        Some(format!("There already is a {} named {name}.", prompt.noun));
                } else {
                    let op = EditOp::AddDecl {
                        file: prompt.file.clone(),
                        parent: prompt.parent.clone(),
                        text: prompt.template.replace("{name}", &name),
                    };
                    let mut segments = prompt
                        .parent
                        .as_ref()
                        .map(|p| p.segments.clone())
                        .unwrap_or_default();
                    segments.push((prompt.keyword.clone(), name));
                    let decl = DeclPath {
                        file: prompt.file.clone(),
                        segments,
                    };
                    match p.ws.apply(op) {
                        Ok(()) => {
                            p.new_decl = None;
                            actions.push(Action::Select(Selection::Decl(decl.clone())));
                            actions.push(Action::OpenDecl(decl));
                        }
                        Err(e) => prompt.error = Some(describe(&e)),
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::OpenProject(dir) => {
                if self.is_dirty() {
                    self.toasts
                        .error("Save or close the current project first.");
                } else {
                    self.close_project();
                    self.open_or_toast(&dir);
                }
                return;
            }
            Action::ForgetRecent(dir) => {
                self.recent.remove(&dir);
                self.persist = true;
                return;
            }
            Action::ShowNewProject => {
                let location = self
                    .project
                    .as_ref()
                    .and_then(|p| p.root.parent().map(Path::to_owned))
                    .or_else(|| {
                        self.recent
                            .entries
                            .first()
                            .and_then(|e| e.path.parent().map(Path::to_owned))
                    })
                    .or_else(dialogs::home_dir)
                    .unwrap_or_default();
                self.new_project = Some(NewProjectForm {
                    location: location.display().to_string(),
                    ..NewProjectForm::default()
                });
                return;
            }
            Action::ShowOpenProject => {
                let start = self
                    .recent
                    .entries
                    .first()
                    .and_then(|e| e.path.parent().map(Path::to_owned));
                self.picker = Some(FolderPicker::new(PickFor::OpenProject, start.as_deref()));
                return;
            }
            Action::ShowSettings => {
                self.settings_open = true;
                return;
            }
            Action::ReloadProject => {
                if self.project.is_none() {
                    return;
                }
                self.close_target = CloseTarget::Reload;
                if self.close.on_close_requested(self.is_dirty()) {
                    self.close = CloseGuard::default();
                    self.reload_project();
                }
                return;
            }
            Action::CloseProject => {
                self.close_target = CloseTarget::Project;
                if self.close.on_close_requested(self.is_dirty()) {
                    self.close_project();
                    self.close = CloseGuard::default();
                }
                return;
            }
            Action::OpenExternal(path) => {
                if let Err(e) = self.toolchain.launcher.open(&path) {
                    self.toasts.error(e);
                }
                return;
            }
            _ => {}
        }
        let Some(p) = self.project.as_deref_mut() else {
            return;
        };
        match action {
            Action::Select(sel) => p.selection = sel,
            Action::Open(tab) => layout::open_tab(&mut p.dock, Tab::Scene(tab)),
            Action::OpenMap => layout::open_tab(&mut p.dock, Tab::Map),
            Action::ShowOnMap(sel) => {
                p.selection = sel;
                layout::open_tab(&mut p.dock, Tab::Map);
            }
            Action::OpenDecl(decl) => {
                let Some(info) = p.ws.decls().into_iter().find(|d| d.path == decl) else {
                    return;
                };
                p.selection = Selection::Decl(decl.clone());
                // A nested declaration (a focus, an option) opens the
                // editor of its top-level declaration, selected there.
                let top = DeclPath {
                    file: decl.file.clone(),
                    segments: decl.segments[..1].to_vec(),
                };
                let top_keyword = top.segments.first().map_or("", |s| s.0.as_str());
                let kind = if top_keyword == p.info.focus_tree_keyword {
                    Some(SceneKind::FocusTree)
                } else if top_keyword == p.info.event_keyword {
                    Some(SceneKind::Event)
                } else if p.info.decision_category_keywords.contains(&top_keyword) {
                    Some(SceneKind::DecisionCategory)
                } else if top_keyword == p.info.spirit_keyword {
                    Some(SceneKind::Spirit)
                } else if !p.info.character_keyword.is_empty()
                    && top_keyword == p.info.character_keyword
                {
                    Some(SceneKind::Character)
                } else if !p.info.setup_keyword.is_empty() && top_keyword == p.info.setup_keyword {
                    Some(SceneKind::CountrySetup)
                } else {
                    None
                };
                match kind {
                    Some(kind) => {
                        layout::open_tab(&mut p.dock, Tab::Scene(SceneTab::decl_view(kind, &top)));
                    }
                    None => go_to(p, &decl.file, info.span.start),
                }
            }
            Action::EditSetup(tag) => {
                if p.info.setup_keyword.is_empty() {
                    return;
                }
                let decl = setup_decl(&p.ws.decls(), p.info.setup_keyword, &tag);
                layout::open_tab(
                    &mut p.dock,
                    Tab::Scene(SceneTab::decl_view(SceneKind::CountrySetup, &decl)),
                );
            }
            Action::GoTo { file, offset } => {
                if let Some(d) =
                    p.ws.decls().into_iter().find(|d| {
                        d.path.file == file && d.span.start <= offset && offset <= d.span.end
                    })
                {
                    p.selection = Selection::Decl(d.path);
                }
                go_to(p, &file, offset);
            }
            Action::Edit(op) => {
                let removed = match &op {
                    EditOp::RemoveDecl { decl } => Some(decl.clone()),
                    _ => None,
                };
                match p.ws.apply(op) {
                    Ok(()) => {
                        if let Some(decl) = removed {
                            if p.selection == Selection::Decl(decl.clone()) {
                                p.selection = Selection::None;
                            }
                            p.dock.retain_tabs(
                                |t| !matches!(t, Tab::Scene(s) if s.decl().as_ref() == Some(&decl)),
                            );
                            p.views.forget(&decl);
                            self.toasts.info(format!(
                                "Deleted {}. Ctrl+Z undoes it.",
                                decl.segments.last().map_or("", |s| s.1.as_str())
                            ));
                        }
                    }
                    Err(e) => self.toasts.error(describe(&e)),
                }
            }
            Action::NewDecl {
                keyword,
                noun,
                template,
                file,
            } => {
                p.new_decl = Some(NewDeclPrompt {
                    keyword,
                    noun,
                    template,
                    file,
                    parent: None,
                    name: String::new(),
                    error: None,
                });
            }
            Action::NewChild {
                parent,
                keyword,
                noun,
                template,
            } => {
                p.new_decl = Some(NewDeclPrompt {
                    keyword,
                    noun,
                    template,
                    file: parent.file.clone(),
                    parent: Some(parent),
                    name: String::new(),
                    error: None,
                });
            }
            Action::Save(file) => save(p, &mut self.toasts, &file),
            Action::SaveCurrent => match current_file(p) {
                Some(file) => save(p, &mut self.toasts, &file),
                None => save_all(p, &mut self.toasts),
            },
            Action::SaveAll => save_all(p, &mut self.toasts),
            Action::Undo | Action::Redo => {
                let undo = action == Action::Undo;
                if let Some(file) = current_file(p) {
                    let done = if undo {
                        p.ws.undo(&file)
                    } else {
                        p.ws.redo(&file)
                    };
                    if !done {
                        self.toasts.info(format!(
                            "Nothing to {} in {}",
                            if undo { "undo" } else { "redo" },
                            file.display()
                        ));
                    }
                }
            }
            Action::Run(kind) => {
                if p.job.is_some() {
                    self.toasts.info("Wait for the running job to finish.");
                    return;
                }
                if kind != JobKind::ReadLog
                    && let Err(e) = p.ws.save_all()
                {
                    self.toasts
                        .error(format!("Not started: saving failed: {}", describe(&e)));
                    return;
                }
                p.job = Some(start(kind, p, &self.settings, &self.toolchain));
                ctx.request_repaint();
            }
            Action::StopWatching => {
                p.watch = None;
                p.console
                    .push(LineKind::Info, "Stopped watching the game's log.");
            }
            Action::ResetLayout => p.dock = layout::default_layout(),
            Action::WriteManifest {
                name,
                version,
                game_version,
            } => match write_manifest(&p.root, &name, &version, &game_version) {
                Ok(()) => {
                    p.project_panel.reload_manifest();
                    p.name = name.clone();
                    self.recent.touch(&p.root, &name, now_secs());
                    self.persist = true;
                    self.toasts.info("Saved mod.toml");
                }
                Err(e) => p.project_panel.set_form_error(Some(e)),
            },
            _ => {}
        }
    }
}

impl ProjectState {
    /// The docked layout (tests and tools open tabs through it).
    pub fn dock_mut(&mut self) -> &mut DockState<Tab> {
        &mut self.dock
    }

    pub fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// The Inspector and scene editors (tests reach into their state).
    pub fn views(&self) -> &Views {
        &self.views
    }

    /// The Map tab (tests reach into its view).
    pub fn map_panel(&self) -> &MapPanel {
        &self.map
    }

    pub fn map_panel_mut(&mut self) -> &mut MapPanel {
        &mut self.map
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn live_diag(ws: &Workspace, file: &Path, d: &march_diagnostics::Diagnostic) -> ConsoleDiag {
    // Only `.march` documents open at a position; other files (images,
    // mod.toml) are shown by path.
    let doc = ws.document(file);
    let (line, col) = doc.map_or((0, 0), |doc| {
        LineIndex::new(&doc.text).line_col(d.primary.span.start)
    });
    let shown = file.to_string_lossy().replace('\\', "/");
    ConsoleDiag {
        severity: d.severity,
        code: d.code.to_owned(),
        message: d.message.clone(),
        file: doc.map(|_| file.to_owned()),
        location: if doc.is_some() {
            format!("{shown}:{line}:{col}")
        } else {
            shown
        },
        line,
        col,
        offset: d.primary.span.start,
        help: d.help.clone(),
    }
}

fn variant_spec(name: &str) -> VariantSpec {
    if name == DEFAULT_VARIANT {
        VariantSpec::Default
    } else {
        VariantSpec::Named(name.to_owned())
    }
}

fn start(kind: JobKind, p: &mut ProjectState, settings: &Settings, tc: &Toolchain) -> RunningJob {
    let variant = variant_spec(&p.variant);
    let req = JobRequest {
        kind: kind.clone(),
        project: p.root.clone(),
        variant,
        game_dir: settings.game_dir.clone(),
        mod_dir: settings.mod_dir.clone(),
    };
    RunningJob {
        kind,
        rx: spawn_job(req, tc.clone()),
        started: Instant::now(),
    }
}

/// The file of the active editor tab, else of the selection.
fn current_file(p: &mut ProjectState) -> Option<PathBuf> {
    if let Some((_, Tab::Scene(s))) = p.dock.find_active_focused() {
        return Some(s.file.clone());
    }
    match &p.selection {
        Selection::Decl(d) => Some(d.file.clone()),
        Selection::File(f) => Some(f.clone()),
        Selection::None
        | Selection::State(_)
        | Selection::States(_)
        | Selection::Province(_)
        | Selection::Country(_) => layout::scene_tabs(&p.dock).last().map(|s| s.file.clone()),
    }
}

fn go_to(p: &mut ProjectState, file: &Path, offset: u32) {
    layout::open_tab(&mut p.dock, Tab::Scene(SceneTab::code(file)));
    p.code.goto = Some((file.to_owned(), offset));
}

fn save(p: &mut ProjectState, toasts: &mut Toasts, file: &Path) {
    if !p.ws.document(file).is_some_and(|d| d.dirty) {
        return;
    }
    match p.ws.save(file) {
        Ok(()) => toasts.info(format!("Saved {}", file.display())),
        Err(e) => toasts.error(format!("Could not save: {}", describe(&e))),
    }
}

fn save_all(p: &mut ProjectState, toasts: &mut Toasts) {
    let n = dirty_files(&p.ws).len();
    if n == 0 {
        return;
    }
    match p.ws.save_all() {
        Ok(()) => toasts.info(format!("Saved {n} file{}", if n == 1 { "" } else { "s" })),
        Err(e) => toasts.error(format!("Could not save: {}", describe(&e))),
    }
}

fn write_manifest(
    root: &Path,
    name: &str,
    version: &str,
    game_version: &str,
) -> Result<(), String> {
    if name.is_empty() {
        return Err("The name cannot be empty.".into());
    }
    semver::Version::parse(version)
        .map_err(|e| format!("Version `{version}`: {e} (use e.g. 1.2.0)"))?;
    let path = root.join("mod.toml");
    let mut text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    for (key, value) in [
        ("name", name),
        ("version", version),
        ("game_version", game_version),
    ] {
        text = set_toml_string(&text, "mod", key, value)
            .ok_or_else(|| format!("mod.toml has no `{key}` in [mod]"))?;
    }
    Manifest::parse(&text).map_err(|e| format!("mod.toml would not be valid: {e}"))?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

fn shortcuts(ctx: &egui::Context, actions: &mut Vec<Action>) {
    let cmd = Modifiers::COMMAND;
    let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    ctx.input_mut(|i| {
        if i.consume_shortcut(&KeyboardShortcut::new(cmd_shift, Key::S)) {
            actions.push(Action::SaveAll);
        }
        if i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::S)) {
            actions.push(Action::SaveCurrent);
        }
        if i.consume_shortcut(&KeyboardShortcut::new(cmd_shift, Key::Z))
            || i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::Y))
        {
            actions.push(Action::Redo);
        }
        if i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::Z)) {
            actions.push(Action::Undo);
        }
        if i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::R)) {
            actions.push(Action::ReloadProject);
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::F5)) {
            actions.push(Action::Run(JobKind::Play { force: false }));
        }
    });
}

/// egui_dock's look from the theme's palette and metrics: the tab bar on
/// the app background, the active tab joined to its panel, the focused
/// panel's tab in the accent, thin theme borders, accent drop targets.
pub fn dock_style(ui: &egui::Ui, theme: &Theme) -> egui_dock::Style {
    let p = &theme.palette;
    let m = &theme.metrics;
    let mut style = egui_dock::Style::from_egui(ui.style());
    let r = theme.radius();
    let top = egui::CornerRadius {
        nw: m.radius,
        ne: m.radius,
        sw: 0,
        se: 0,
    };
    let border = egui::Stroke::new(m.border_width, p.border);
    style.main_surface_border_stroke = egui::Stroke::NONE;
    style.tab_bar.bg_fill = p.bg_app;
    style.tab_bar.hline_color = p.border;
    style.tab_bar.height = 28.0;
    style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
    style.tab.tab_body.bg_fill = p.bg_panel;
    style.tab.tab_body.stroke = border;
    style.tab.tab_body.corner_radius = egui::CornerRadius {
        nw: 0,
        ne: 0,
        sw: m.radius,
        se: m.radius,
    };
    style.tab.spacing = 2.0;
    style.tab.hline_below_active_tab_name = false;
    let tab = |bg: egui::Color32, text: egui::Color32, outline: egui::Color32| {
        egui_dock::TabInteractionStyle {
            bg_fill: bg,
            text_color: text,
            outline_color: outline,
            corner_radius: top,
        }
    };
    style.tab.active = tab(p.bg_panel, p.text, p.border);
    style.tab.focused = tab(p.bg_panel, p.accent_text, p.border_strong);
    style.tab.inactive = tab(p.bg_app, p.text_weak, egui::Color32::TRANSPARENT);
    style.tab.hovered = tab(p.bg_surface, p.text, p.border);
    style.tab.active_with_kb_focus = tab(p.bg_panel, p.text, p.accent);
    style.tab.focused_with_kb_focus = tab(p.bg_panel, p.accent_text, p.accent);
    style.tab.inactive_with_kb_focus = tab(p.bg_app, p.text_weak, p.accent);
    style.separator.width = 4.0;
    style.separator.color_idle = p.bg_app;
    style.separator.color_hovered = p.accent_soft;
    style.separator.color_dragged = p.accent;
    style.buttons.close_tab_color = p.text_faint;
    style.buttons.close_tab_active_color = p.text;
    style.buttons.close_tab_bg_fill = p.bg_raised;
    style.buttons.add_tab_color = p.text_weak;
    style.buttons.add_tab_active_color = p.text;
    style.buttons.add_tab_bg_fill = p.bg_raised;
    style.buttons.add_tab_border_color = p.border;
    style.overlay.selection_color = p.accent.gamma_multiply(0.35);
    style.overlay.button_color = p.text_weak;
    style.overlay.button_border_stroke = egui::Stroke::new(1.0, p.border_strong);
    style.overlay.hovered_leaf_highlight.color = p.accent.gamma_multiply(0.12);
    style.overlay.hovered_leaf_highlight.stroke = egui::Stroke::new(1.0, p.accent);
    style.overlay.hovered_leaf_highlight.corner_radius = r;
    style
}

fn project_ui(
    ui: &mut egui::Ui,
    p: &mut ProjectState,
    settings: &Settings,
    toasts: &mut Toasts,
    actions: &mut Vec<Action>,
) {
    let dirty = dirty_files(&p.ws).len();
    let current = current_file(p);
    let can_undo = current.as_deref().is_some_and(|f| p.ws.can_undo(f));
    let can_redo = current.as_deref().is_some_and(|f| p.ws.can_redo(f));
    let bar_fill = p.theme.palette.bg_app;
    egui::Panel::top("toolbar")
        .frame(
            egui::Frame::new()
                .fill(bar_fill)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            let running = p
                .job
                .as_ref()
                .map(|j| (&j.kind, j.started.elapsed().as_secs_f32()));
            toolbar::toolbar(
                ui,
                ToolbarState {
                    project: &p.name,
                    game_name: p.info.game_name,
                    variants: &p.variants,
                    variant: &mut p.variant,
                    running,
                    watching: p.watch.is_some(),
                    dirty_files: dirty,
                    can_undo,
                    can_redo,
                },
                actions,
            );
        });
    let (errors, warnings) = p.console.counts();
    let current = current.map(|f| f.to_string_lossy().replace('\\', "/"));
    let status = egui::Panel::bottom("status")
        .frame(
            egui::Frame::new()
                .fill(bar_fill)
                .inner_margin(egui::Margin::symmetric(10, 3)),
        )
        .show(ui, |ui| {
            toolbar::status_bar(
                ui,
                StatusState {
                    errors,
                    warnings,
                    current_file: current.as_deref(),
                    dirty_files: dirty,
                    game_found: p.game_install.is_some(),
                    autosave: settings.autosave,
                },
            );
        });
    // Toasts sit above the status bar.
    toasts.set_bottom_inset(status.response.rect.height());
    let style = dock_style(ui, &p.theme);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(bar_fill)
                .inner_margin(egui::Margin::symmetric(4, 0)),
        )
        .show(ui, |ui| {
            let job_running = p.job.is_some();
            let mut viewer = Viewer {
                ws: &mut p.ws,
                selection: &mut p.selection,
                theme: &p.theme,
                sprites: &mut p.sprites,
                toasts,
                picker: &mut p.picker,
                highlight: &mut p.highlight,
                views: &mut p.views,
                map: &mut p.map,
                hierarchy: &mut p.hierarchy,
                console: &mut p.console,
                project_panel: &mut p.project_panel,
                code: &mut p.code,
                info: p.info,
                name: &p.name,
                root: &p.root,
                job_running,
                accent: ui.visuals().hyperlink_color,
                actions,
            };
            DockArea::new(&mut p.dock)
                .style(style)
                .show_leaf_collapse_buttons(false)
                .show_leaf_close_all_buttons(false)
                .show_inside(ui, &mut viewer);
        });
    // Requests views made while drawing: "Show on map" of a highlight,
    // "Used in" rows (show the code).
    if p.highlight.take_show() {
        actions.push(Action::OpenMap);
    }
    if let Some((file, offset)) = march_studio_ui::shared::take_go_to(ui.ctx()) {
        actions.push(Action::GoTo { file, offset });
    }
    if let Some(tag) = march_studio_ui::shared::take_edit_setup(ui.ctx()) {
        actions.push(Action::EditSetup(tag));
    }
}

/// The setup declaration of country `tag`: the project's `setup TAG`, or
/// where a new one goes (next to the other setups, else the main file).
/// The editor writes it on the first change.
pub(crate) fn setup_decl(decls: &[march_edit::DeclInfo], keyword: &str, tag: &str) -> DeclPath {
    let is_setup =
        |d: &&march_edit::DeclInfo| d.path.segments.len() == 1 && d.path.segments[0].0 == keyword;
    if let Some(d) = decls
        .iter()
        .filter(is_setup)
        .find(|d| d.path.segments[0].1 == tag)
    {
        return d.path.clone();
    }
    let setups: Vec<PathBuf> = decls
        .iter()
        .filter(is_setup)
        .map(|d| d.path.file.clone())
        .collect();
    let mut files: Vec<PathBuf> = Vec::new();
    for d in decls {
        if !files.contains(&d.path.file) {
            files.push(d.path.file.clone());
        }
    }
    DeclPath {
        file: march_studio_setup::ops::setup_file(&setups, &files),
        segments: vec![(keyword.to_owned(), tag.to_owned())],
    }
}
