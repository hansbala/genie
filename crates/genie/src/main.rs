//! Genie: a fast launcher for macOS.
//!
//! An accessory app (no Dock icon) with one launcher panel that a global shortcut toggles, and an
//! optional menu bar icon. All search logic lives in `genie-core`; this crate is the Rune UI.

// Only `system::lock` may use `unsafe` (one call into a system framework).
#![deny(unsafe_code)]

mod actions;
mod login;
mod symbols;
mod system;
mod tray;
mod view;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use genie_core::{Action, Engine, Icon, Item, Tier, config};
use rune::{
    Align, App, AppHandle, AppSpec, DisplayTarget, Image, ImageCache, Mods, OverlayPlacement,
    ResizeAnchor, ScreenEdge, TextEdit, Tx, Waker, WindowOptions,
};

/// Must match `CFBundleIdentifier` in `packaging/Info.plist`.
pub const BUNDLE_ID: &str = "com.hansbala.genie";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Distance from the top of the screen to the search bar, in points.
const TOP_MARGIN: f32 = 200.0;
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
}

impl Genie {
    fn new(me: AppHandle<Genie>, config: &config::Loaded) -> Self {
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
        }
    }

    /// Run the current query again (on every edit, and when background data lands).
    pub fn rerun(&mut self) {
        self.results = match &self.mode {
            Some(mode) => self.engine.search_mode(&mode.keyword, &self.query.text),
            None => self.engine.search(&self.query.text),
        };
        if self.mode.is_none()
            && self.query.text.trim().is_empty()
            && let Some(error) = &self.config_error
        {
            self.results.push(Item {
                id: "config-error".into(),
                title: "Config error — ↩ to edit init.lua".into(),
                subtitle: error.clone(),
                section: "Genie",
                icon: Icon::Symbol("warning"),
                action: Action::EditConfig,
                tier: Tier::Intent,
                score: 0,
            });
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
    // From the app bundle, Launch Services already keeps one copy running; this covers bare
    // executables (`cargo run`), so two never fight over the hotkey.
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
        ],
        // SF Pro, the system UI font.
        families: ("System Font", "ui-monospace"),
        ..AppSpec::without_init("Genie", (view::WIDTH + 2.0 * view::MARGIN, 100.0), view::view)
    };
    let app = App::new(spec);
    let me = app.handle();
    let hotkey = loaded.config.hotkey.clone();
    let menubar = loaded.config.menubar;
    if !headless() {
        login::sync(loaded.config.launch_at_login);
    }
    let app = app
        .init(move || Genie::new(me, &loaded))
        .windowless()
        .accessory()
        .keep_running()
        .window_options(WindowOptions::launcher_panel())
        .fit_content_height()
        .resize_anchor(ResizeAnchor::Top)
        .global_shortcut(&hotkey, toggle)
        .on_modifiers(|s, mods, _| s.modifiers_changed(mods))
        .on_focus(|s, focused, tx| {
            if !focused && !s.previewing {
                s.hide(tx);
            }
        });
    eprintln!("genie: press {hotkey} to search");
    // Kept alive until the app quits; dropping it removes the icon.
    let _tray = (menubar && !headless()).then(|| tray::install(app.handle())).flatten();
    app.run();
}
