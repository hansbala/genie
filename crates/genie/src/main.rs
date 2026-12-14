//! Genie: a fast launcher for macOS.
//!
//! An accessory app (no Dock icon) with one launcher panel that a global shortcut toggles, and an
//! optional menu bar icon. All search logic lives in `genie-core`; this crate is the Rune UI.

// Only `system::lock` may use `unsafe` (one call into a system framework).
#![deny(unsafe_code)]

mod actions;
mod helper;
mod login;
mod symbols;
mod system;
mod tray;
mod view;
mod welcome;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use genie_core::{Action, Engine, Icon, Item, Tier, config};
use rune::{
    Align, App, AppHandle, AppSpec, DisplayTarget, Image, ImageCache, Mods, OverlayPlacement, QuitResponse,
    ResizeAnchor, RunOptions, ScreenEdge, Shortcut, ShortcutError, ShortcutId, TextEdit, Titlebar, Tray,
    Tx, Waker, WindowOptions, WindowSpec,
};
use helper::Helper;
use welcome::Welcome;

/// Must match `CFBundleIdentifier` in `packaging/Info.plist`.
pub const BUNDLE_ID: &str = "com.hansbala.genie";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Distance from the top of the screen to the search bar, in points.
const TOP_MARGIN: f32 = 200.0;
/// How long after opening a privacy pane a quit is taken as System Settings' "Quit & Reopen".
const PERMISSION_RESTART_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Two Shift taps closer than this open Quick Look.
const DOUBLE_SHIFT: Duration = Duration::from_millis(350);

/// A search mode entered by typing a prefix and a space (`g ` → Google).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub keyword: String,
    pub name: String,
}

pub struct Genie {
    pub query: TextEdit,
    pub picked: usize,
    pub results: Vec<Item>,
    pub icons: HashMap<PathBuf, Image>,
    pub mode: Option<Mode>,
    engine: Engine,
    cache: Option<ImageCache>,
    config_error: Option<String>,
    me: AppHandle<Genie>,
    /// When Shift alone last went down, for double-Shift; any other key clears it.
    shift_tap: Option<Instant>,
    shift_held: bool,
    /// A Quick Look preview is open: keep the panel instead of hiding it when focus moves there.
    previewing: bool,
    /// The global shortcut as configured, its registration, and why it couldn't register.
    hotkey: String,
    hotkey_id: Option<ShortcutId>,
    hotkey_problem: Option<String>,
    tray: Option<Tray>,
    welcome: AppHandle<Welcome>,
    /// Until when a quit means "Quit & Reopen" after granting a permission: System Settings
    /// quits Genie so the grant applies, and macOS doesn't reliably reopen menu bar apps.
    restart_expected_until: Option<Instant>,
}

impl Genie {
    fn new(me: AppHandle<Genie>, welcome: AppHandle<Welcome>, config: &config::Loaded) -> Self {
        let rerun = me.clone();
        let notify = Arc::new(move || rerun.update(|s: &mut Genie, _| s.rerun()));
        let mut query = TextEdit::new("");
        query.focused = true;
        Self {
            query,
            picked: 0,
            results: Vec::new(),
            icons: HashMap::new(),
            mode: None,
            engine: Engine::new(&config.config, notify),
            cache: None,
            config_error: config.error.clone(),
            me,
            shift_tap: None,
            shift_held: false,
            previewing: false,
            hotkey: config.config.hotkey.clone(),
            hotkey_id: None,
            hotkey_problem: None,
            tray: None,
            welcome,
            restart_expected_until: None,
        }
    }

    /// The user is granting a permission in System Settings; a quit soon after means reopen.
    pub fn expect_permission_restart(&mut self) {
        self.restart_expected_until = Some(Instant::now() + PERMISSION_RESTART_WINDOW);
    }

    fn quit_requested(&mut self, tx: &mut Tx) -> QuitResponse {
        match self.restart_expected_until.take() {
            Some(until) if Instant::now() < until => {
                welcome::resume_after_restart();
                tx.relaunch();
                QuitResponse::Defer
            }
            _ => QuitResponse::Quit,
        }
    }

    /// Register the configured hotkey and menu bar icon once the app runs.
    fn start(&mut self, menubar: bool) {
        // Debug builds only: arm the permission restart at launch, to test "Quit & Reopen".
        if cfg!(debug_assertions) && std::env::var_os("GENIE_TEST_EXPECT_RESTART").is_some() {
            self.expect_permission_restart();
        }
        let accel = self.hotkey.clone();
        if let Err(problem) = self.set_hotkey(&accel) {
            eprintln!("genie: {problem}");
        }
        self.set_menubar(menubar);
    }

    /// Switch the global shortcut. On failure the previous one stays.
    pub fn set_hotkey(&mut self, accel: &str) -> Result<(), String> {
        let shortcut: Shortcut = accel.parse().map_err(|e| format!("“{accel}” isn't a shortcut: {e}"))?;
        let previous = self.hotkey_id.take();
        if let Some(id) = previous {
            self.me.unregister_shortcut(id).ok();
        }
        match self.me.register_shortcut(shortcut.clone(), toggle) {
            Ok(id) => {
                self.hotkey_id = Some(id);
                self.hotkey = accel.to_owned();
                self.hotkey_problem = None;
                self.tell_welcome();
                Ok(())
            }
            Err(err) => {
                let keys = welcome::caps(accel).join(" ");
                let problem = match (err, self.me.shortcut_owner(&shortcut)) {
                    (ShortcutError::Conflict, Some(owner)) => format!("{keys} is used by {owner}."),
                    (ShortcutError::Conflict, None) => format!("{keys} is used by another app."),
                    (err, _) => format!("{keys} can't be used: {err}"),
                };
                // Keep the shortcut that worked.
                if previous.is_some()
                    && let Ok(old) = self.hotkey.parse::<Shortcut>()
                {
                    self.hotkey_id = self.me.register_shortcut(old, toggle).ok();
                } else {
                    self.hotkey_problem = Some(problem.clone());
                }
                self.tell_welcome();
                Err(problem)
            }
        }
    }

    fn tell_welcome(&self) {
        let (hotkey, problem) = (self.hotkey.clone(), self.hotkey_problem.clone());
        self.welcome.update(move |w: &mut Welcome, _| {
            w.hotkey = hotkey;
            w.hotkey_problem = problem;
        });
    }

    /// Show or remove the menu bar icon.
    pub fn set_menubar(&mut self, on: bool) {
        if on && self.tray.is_none() && !headless() {
            self.tray = tray::install(self.me.clone());
        } else if !on {
            self.tray = None;
        }
    }

    pub fn open_welcome(&self) {
        self.welcome.update(|w: &mut Welcome, _| w.open());
    }

    /// Run the current query again (on every edit, and when background data lands).
    pub fn rerun(&mut self) {
        self.results = match &self.mode {
            Some(mode) => self.engine.search_mode(&mode.keyword, &self.query.text),
            None => self.engine.search(&self.query.text),
        };
        if self.mode.is_none() && self.query.text.trim().is_empty() {
            if let Some(error) = &self.config_error {
                self.results.push(warning("config-error", "Config error — ↩ to edit init.lua", error, Action::EditConfig));
            }
            if let Some(problem) = &self.hotkey_problem {
                self.results.push(warning("hotkey", "Genie's shortcut isn't working — ↩ to fix", problem, Action::ShowWelcome));
            }
        }
        self.picked = self.picked.min(self.results.len().saturating_sub(1));
        self.request_icons();
    }

    /// The query changed: enter a search mode on `<prefix><space>`, then search.
    pub fn query_changed(&mut self) {
        self.picked = 0;
        if self.mode.is_none()
            && let Some((keyword, rest)) = self.query.text.split_once(' ')
            && let Some(name) = self.engine.mode_name(keyword)
        {
            self.mode = Some(Mode { keyword: keyword.to_owned(), name: name.to_owned() });
            self.set_query(rest.trim_start().to_owned());
        }
        self.rerun();
    }

    /// Leave the search mode, keeping what was typed.
    pub fn exit_mode(&mut self) {
        self.mode = None;
        self.rerun();
    }

    fn set_query(&mut self, text: String) {
        self.query = TextEdit::new(text);
        self.query.focused = true;
    }

    fn request_icons(&mut self) {
        let Some(cache) = &self.cache else { return };
        for item in &self.results {
            if let Icon::File(path) = &item.icon
                && !self.icons.contains_key(path)
            {
                self.icons.insert(path.clone(), cache.app_icon(path, view::ICON));
            }
        }
    }

    fn connect_icons(&mut self, waker: Waker) {
        if self.cache.is_none() {
            self.cache = Some(ImageCache::new(waker));
            self.request_icons();
        }
    }

    pub fn show(&mut self) {
        self.engine.refresh();
        self.rerun();
        self.me.place(DisplayTarget::Primary, OverlayPlacement::Edge {
            edge: ScreenEdge::Top,
            margin: TOP_MARGIN - view::MARGIN,
            align: Align::Center,
            inset: 0.0,
        });
        self.me.open();
    }

    pub fn hide(&mut self, tx: &mut Tx) {
        self.query.clear();
        self.results.clear();
        self.picked = 0;
        self.mode = None;
        self.shift_tap = None;
        tx.close_window();
    }

    /// Run the picked row's action.
    pub fn activate(&mut self, tx: &mut Tx) {
        if let Some(item) = self.results.get(self.picked) {
            let action = item.action.clone();
            actions::run(self, tx, action);
        }
    }

    /// ⌘↩: show the picked file or folder in Finder.
    pub fn reveal(&mut self, tx: &mut Tx) {
        if let Some(path) = self.results.get(self.picked).and_then(Item::path) {
            system::reveal(path);
            self.hide(tx);
        }
    }

    /// A key other than a lone modifier was pressed: it can't be part of a double-Shift.
    pub fn other_key(&mut self) {
        self.shift_tap = None;
    }

    fn modifiers_changed(&mut self, mods: Mods) {
        let only_shift = mods.shift && !mods.cmd && !mods.alt && !mods.ctrl && !mods.logo;
        let pressed = only_shift && !self.shift_held;
        self.shift_held = mods.shift;
        if !pressed {
            if mods.cmd || mods.alt || mods.ctrl || mods.logo {
                self.shift_tap = None;
            }
            return;
        }
        let now = Instant::now();
        match self.shift_tap {
            Some(first) if now.duration_since(first) <= DOUBLE_SHIFT => {
                self.shift_tap = None;
                self.quick_look();
            }
            _ => self.shift_tap = Some(now),
        }
    }

    fn quick_look(&mut self) {
        let Some(path) = self.results.get(self.picked).and_then(Item::path).map(PathBuf::from) else { return };
        let Some(mut child) = system::quick_look(&path) else { return };
        self.previewing = true;
        let me = self.me.clone();
        std::thread::spawn(move || {
            child.wait().ok();
            me.update(|s: &mut Genie, _| {
                s.previewing = false;
                s.me.focus();
            });
        });
    }
}

fn warning(id: &str, title: &str, detail: &str, action: Action) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        subtitle: detail.into(),
        section: "Genie",
        icon: Icon::Symbol("warning"),
        action,
        tier: Tier::Intent,
        score: 0,
    }
}

fn toggle(s: &mut Genie, tx: &mut Tx) {
    if s.me.is_visible() { s.hide(tx) } else { s.show() }
}

/// Headless snapshots (`--snap out.png --scene calc`): type a query and wait for icons.
fn scene(s: &mut Genie, query: &str) {
    s.engine.wait_ready(query);
    s.connect_icons(Arc::new(|| {}));
    s.set_query(query.to_owned());
    s.query_changed();
    for icon in s.icons.values() {
        icon.wait().ok();
    }
}

/// Hold `~/Library/Application Support/<bundle id>/instance.lock` for the life of the process,
/// or exit if another Genie holds it.
fn instance_lock() -> Option<std::fs::File> {
    let dir = std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support").join(BUNDLE_ID);
    std::fs::create_dir_all(&dir).ok()?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("instance.lock")).ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            eprintln!("genie: another Genie is already running");
            std::process::exit(0);
        }
        Err(err) => {
            eprintln!("genie: instance lock: {err}");
            None
        }
    }
}

/// Rune's headless tooling (`--snap`, `--tree`, ...) renders without a real launcher session.
fn headless() -> bool {
    const FLAGS: &[&str] = &["--snap", "--tree", "--script", "--list-scenes", "--trace", "--strip", "--video", "--html"];
    std::env::args().any(|a| FLAGS.contains(&a.as_str()))
}

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("genie {VERSION}");
        return;
    }
    // One Genie at a time, wherever each copy lives: Launch Services happily runs two bundles
    // with the same id from different paths (an old build next to the installed app), and only
    // one of them can own the hotkey. Bare executables (`cargo run`) also go through Rune's check.
    let _instance = if headless() { None } else { Some(instance_lock()) };
    if !headless() && !rune::single_instance(BUNDLE_ID) {
        eprintln!("genie: already running");
        return;
    }
    let loaded = config::load();
    match &loaded.error {
        Some(err) => eprintln!("genie: config error (using defaults): {err}"),
        None => eprintln!("genie: config {}", loaded.path.display()),
    }
    let spec = AppSpec::<Genie> {
        setup: Some(Genie::connect_icons),
        scenes: &[
            ("empty", |s| scene(s, "")),
            ("apps", |s| scene(s, "saf")),
            ("calc", |s| scene(s, "5 km to mi")),
            ("web", |s| scene(s, "g rune ui framework")),
            ("system", |s| scene(s, "lock")),
            ("power", |s| scene(s, "sh")),
            ("files", |s| scene(s, "genie")),
            ("welcome", |s| scene(s, "welcome")),
            ("google", |s| scene(s, "g ")),
        ],
        // SF Pro, the system UI font.
        families: ("System Font", "ui-monospace"),
        ..AppSpec::without_init("Genie", (view::WIDTH + 2.0 * view::MARGIN, 100.0), view::view)
    };
    let welcome_spec = AppSpec::<Welcome> {
        setup: Some(Welcome::connect),
        on_key: Some(welcome::on_key),
        scenes: &[
            ("hello", |w| welcome::scene(w, 0)),
            ("shortcut", |w| welcome::scene(w, 1)),
            ("waiting", |w| {
                welcome::scene(w, 1);
                w.waiting_for_spotlight = true;
            }),
            ("settings", |w| welcome::scene(w, 2)),
            ("done", |w| welcome::scene(w, 3)),
        ],
        families: ("System Font", "ui-monospace"),
        ..AppSpec::without_init("Welcome to Genie", welcome::SIZE, welcome::view)
    };
    let menubar = loaded.config.menubar;
    if !headless() {
        login::sync(loaded.config.launch_at_login);
    }
    // Reopened after "Quit & Reopen" (granting Full Disk Access): continue where the user was.
    let resume = if headless() { None } else { welcome::take_resume() };
    let first_run = !welcome::welcomed() || resume.is_some();

    let launcher = App::new(spec);
    let mut welcome = App::new(welcome_spec);
    // The "drag Genie in" card: an overlay, so it never takes the keyboard.
    let (helper_spec, helper_state) = helper::overlay();
    let helper_handle = welcome.overlay(helper_spec, helper_state);
    let helper_me = helper_handle.clone();
    helper_handle.update(move |h: &mut Helper, _| h.connect(helper_me));
    let (launcher_handle, welcome_handle) = (launcher.handle(), welcome.handle());
    let config = loaded.config.clone();
    let (me, welcome_for_launcher) = (launcher_handle.clone(), welcome_handle.clone());
    let launcher = launcher
        .init(move || Genie::new(me, welcome_for_launcher, &loaded))
        .windowless()
        .keep_running()
        .fit_content_height()
        .resize_anchor(ResizeAnchor::Top)
        .on_modifiers(|s, mods, _| s.modifiers_changed(mods))
        .on_quit_request(Genie::quit_requested)
        .on_focus(|s, focused, tx| {
            if !focused && !s.previewing {
                s.hide(tx);
            }
        });
    let (me, launcher_for_welcome) = (welcome_handle.clone(), launcher_handle.clone());
    let mut welcome = welcome
        .init(move || {
            let mut w = Welcome::new(launcher_for_welcome, helper_handle, me, &config);
            if let Some(step) = resume {
                w.step = step;
            }
            if first_run && !headless() {
                w.watch();
            }
            w
        })
        .titlebar(Titlebar::new(28.0))
        .centered()
        .keep_running()
        .on_close(|w, _| w.closed());
    if !first_run {
        welcome = welcome.windowless();
    }

    // Shortcuts and the menu bar icon need the running app; ask as soon as it starts.
    if !headless() {
        let start = launcher_handle.clone();
        std::thread::spawn(move || start.update(move |s: &mut Genie, _| s.start(menubar)));
    }
    rune::run_windows_with(RunOptions { accessory: true }, move |_| {
        let windows: Vec<rune::AnyWindowSpec> = vec![
            // No system window shadow: for a transparent window macOS traces it from the content
            // once and doesn't follow the panel as it resizes, leaving a stale outline. The glass
            // shapes draw their own.
            WindowSpec::from_app("launcher", launcher)
                .options(WindowOptions::launcher_panel().macos(|m| m.shadow(false)))
                .into(),
            WindowSpec::from_app("welcome", welcome).options(WindowOptions::default().resizable(false)).into(),
        ];
        windows
    });
}
