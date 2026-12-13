//! Genie: a fast launcher for macOS.
//!
//! An accessory app (no Dock icon) with one launcher panel that a global shortcut toggles, and an
//! optional menu bar icon. All search logic lives in `genie-core`; this crate is the Rune UI.

#![forbid(unsafe_code)]

mod actions;
mod login;
mod symbols;
mod tray;
mod view;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use genie_core::{Action, Engine, Icon, Item, Tier, config};
use rune::{
    Align, App, AppHandle, AppSpec, DisplayTarget, Image, ImageCache, OverlayPlacement, ResizeAnchor,
    ScreenEdge, TextEdit, Tx, Waker, WindowOptions,
};

/// Must match `CFBundleIdentifier` in `packaging/Info.plist`.
pub const BUNDLE_ID: &str = "com.hansbala.genie";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Distance from the top of the screen to the search bar, in points.
const TOP_MARGIN: f32 = 200.0;

pub struct Genie {
    pub query: TextEdit,
    pub picked: usize,
    pub results: Vec<Item>,
    pub icons: HashMap<PathBuf, Image>,
    engine: Engine,
    cache: Option<ImageCache>,
    config_error: Option<String>,
    me: AppHandle<Genie>,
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
            engine: Engine::new(&config.config, notify),
            cache: None,
            config_error: config.error.clone(),
            me,
        }
    }

    /// Run the current query again (on every edit, and when background data lands).
    pub fn rerun(&mut self) {
        self.results = self.engine.search(&self.query.text);
        if self.query.text.trim().is_empty()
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
        tx.close_window();
    }

    /// Run the picked row's action.
    pub fn activate(&mut self, tx: &mut Tx) {
        if let Some(item) = self.results.get(self.picked) {
            let action = item.action.clone();
            actions::run(self, tx, action);
        }
    }
}

fn toggle(s: &mut Genie, tx: &mut Tx) {
    if s.me.is_visible() { s.hide(tx) } else { s.show() }
}

/// Headless snapshots (`--snap out.png --scene calc`): type a query and wait for icons.
fn scene(s: &mut Genie, query: &str) {
    s.engine.wait_ready();
    s.connect_icons(Arc::new(|| {}));
    s.query = TextEdit::new(query);
    s.query.focused = true;
    s.rerun();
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
            ("apps", |s| scene(s, "saf")),
            ("calc", |s| scene(s, "5 km to mi")),
            ("web", |s| scene(s, "gh anomalyco rune")),
            ("system", |s| scene(s, "genie")),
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
        .on_focus(|s, focused, tx| {
            if !focused {
                s.hide(tx);
            }
        });
    eprintln!("genie: press {hotkey} to search");
    // Kept alive until the app quits; dropping it removes the icon.
    let _tray = (menubar && !headless()).then(|| tray::install(app.handle())).flatten();
    app.run();
}
