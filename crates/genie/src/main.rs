//! Genie: a fast launcher for macOS.
//!
//! An accessory app (no Dock icon) with one launcher panel that a global shortcut toggles, and an
//! optional menu bar icon. All search logic lives in `genie-core`; this crate is the Rune UI.

// Only `system::lock`, `pasteboard` and `window_manager` may use `unsafe` (calls into system
// frameworks).
#![deny(unsafe_code)]

mod actions;
mod golink_ui;
mod helper;
mod login;
#[allow(unsafe_code)]
mod pasteboard;
mod symbols;
mod system;
mod tray;
mod view;
mod welcome;
#[allow(unsafe_code)]
mod window_manager;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use genie_core::clipboard::{Clip, History, NewClip, Scaled};
use genie_core::emoji::{Emoji, Picker, SkinTone};
use genie_core::golinks::GoLinks;
use genie_core::query_history::QueryHistory;
use golink_ui::GoForm;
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

/// A search mode entered by typing a prefix and a space (`g ` → Google, `clip ` → clipboard
/// history), or by the clipboard hotkey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub keyword: String,
    pub name: String,
    pub kind: ModeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeKind {
    /// A search engine (`g`, `gh`, ...).
    Web,
    Clipboard,
    Emoji,
}

impl Mode {
    fn clipboard() -> Self {
        Self { keyword: CLIP_PREFIX.into(), name: "Clipboard".into(), kind: ModeKind::Clipboard }
    }

    fn emoji(prefix: &str) -> Self {
        Self { keyword: prefix.into(), name: "Emoji".into(), kind: ModeKind::Emoji }
    }
}

/// Typing this and a space in the launcher opens the clipboard history.
const CLIP_PREFIX: &str = "clip";
/// Icons kept before the cache starts over (app and file icons are about 12 KB each).
const MAX_ICONS: usize = 400;
/// Clipboard previews fit in this many points square: the preview pane, at most.
const PREVIEW_MAX: f32 = 400.0;
/// Most clipboard entries listed for one query.
const CLIP_RESULTS: usize = 200;
/// Most past queries listed for one `!` search.
const HISTORY_RESULTS: usize = 50;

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
    /// Clipboard history (None when turned off or it couldn't open), its settings and hotkey.
    history: Option<History>,
    clip_config: config::ClipboardConfig,
    clip_hotkey_id: Option<ShortcutId>,
    clip_problem: Option<String>,
    /// Larger images for the clipboard preview pane, by file.
    pub previews: HashMap<PathBuf, Image>,
    /// Which of `icons` are clipboard image thumbnails: dropped when the launcher closes.
    thumbnails: Vec<PathBuf>,
    /// Clipboard images whose small copies are being made.
    scaling: std::collections::HashSet<(PathBuf, Scaled)>,
    /// Window management: its settings, registered shortcuts, frames to restore, and why some
    /// shortcuts couldn't register.
    windows_config: config::WindowsConfig,
    /// The emoji picker, its prefix, and what the grid shows for the current query.
    emoji: Picker,
    emoji_prefix: String,
    emoji_hotkey: String,
    pub emojis: Vec<Emoji>,
    /// Go links, the inline create/edit form, a one-line status, and a delete waiting for ⌘⌫ again.
    pub golinks: GoLinks,
    pub form: Option<GoForm>,
    pub status: Option<String>,
    golink_delete: Option<String>,
    /// Empty Trash was picked once: ↩ again empties it.
    trash_confirm: bool,
    /// A golink server's answer for the link being typed (`go/prs/bradfitz` → its final URL).
    pub golink_preview: Option<golink_ui::Preview>,
    fuzzy: genie_core::Fuzzy,
    window_hotkeys: Vec<ShortcutId>,
    restore: window_manager::Restore,
    windows_problem: Option<String>,
    /// Query history (None when turned off or it couldn't open), its settings, which past query
    /// ↑ / ⌘↑ is showing (0 = newest), and the last query with when the launcher closed on it.
    queries: Option<QueryHistory>,
    history_config: config::HistoryConfig,
    recall: Option<usize>,
    last_query: Option<(String, Instant)>,
    /// The search shows a restored last query: the first edit replaces it whole, mode and all.
    restored: bool,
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
            history: None,
            clip_config: config.config.clipboard.clone(),
            clip_hotkey_id: None,
            clip_problem: None,
            previews: HashMap::new(),
            thumbnails: Vec::new(),
            scaling: Default::default(),
            windows_config: config.config.windows.clone(),
            emoji: Picker::new(
                SkinTone::parse(&config.config.emoji.skin_tone).unwrap_or_default(),
                state_dir().map(|d| d.join("emoji-recent")),
            ),
            emoji_prefix: config.config.emoji.prefix.clone(),
            emoji_hotkey: config.config.emoji.hotkey.clone(),
            golinks: GoLinks::load_cached(&config.config.golinks.paths(), state_dir()),
            golink_preview: None,
            form: None,
            status: None,
            golink_delete: None,
            trash_confirm: false,
            fuzzy: genie_core::Fuzzy::default(),
            emojis: Vec::new(),
            window_hotkeys: Vec::new(),
            restore: window_manager::Restore::default(),
            windows_problem: None,
            queries: open_query_history(&config.config.history),
            history_config: config.config.history.clone(),
            recall: None,
            last_query: None,
            restored: false,
        }
    }

    /// The query as typed, with its mode's prefix (`g rust`, `:fire`), for the history. None in
    /// the clipboard, for `!` history searches, and when there's nothing but a prefix.
    fn full_query(&self) -> Option<String> {
        let text = self.query.text.trim();
        if text.is_empty() || self.form.is_some() {
            return None;
        }
        let full = match &self.mode {
            Some(mode) if mode.kind == ModeKind::Clipboard => return None,
            Some(mode) if mode.kind == ModeKind::Emoji && !mode.keyword.starts_with(char::is_alphanumeric) => {
                format!("{}{text}", mode.keyword)
            }
            Some(mode) => format!("{} {text}", mode.keyword),
            None if self.history_search_text().is_some() => return None,
            None => text.to_owned(),
        };
        Some(full)
    }

    /// Something was picked for this query: remember it.
    fn record_query(&mut self) {
        if let Some(query) = self.full_query()
            && let Some(history) = &mut self.queries
            && let Err(err) = history.record(&query)
        {
            eprintln!("genie: query history: {err}");
        }
    }

    /// ↑ / ⌘↑ (`older`) or ⌘↓ through past queries; past the newest the search is empty again.
    /// False when there's no history to step through.
    pub fn step_history(&mut self, older: bool) -> bool {
        let Some(history) = &self.queries else { return false };
        let n = history.recent().len();
        let next = match (self.recall, older) {
            _ if n == 0 => return false,
            (None, true) => Some(0),
            (None, false) => return false,
            (Some(i), true) => Some((i + 1).min(n - 1)),
            (Some(0), false) => None,
            (Some(i), false) => Some(i - 1),
        };
        let text = next.map_or_else(String::new, |i| history.recent()[i].clone());
        self.recall_query(&text);
        self.recall = next;
        true
    }

    /// The search shows a query recalled from the history (until you edit it).
    pub fn recalling(&self) -> bool {
        self.recall.is_some()
    }

    /// Put a past query in the search field, entering its mode (`g rust` → Google: rust).
    pub fn recall_query(&mut self, text: &str) {
        self.mode = None;
        self.set_query(text.to_owned());
        self.query_changed();
    }

    pub fn clear_query_history(&mut self) {
        if let Some(history) = &mut self.queries
            && let Err(err) = history.clear()
        {
            eprintln!("genie: query history: {err}");
        }
        self.recall = None;
        // Closing next: with an empty search, there's no last query to bring back.
        self.set_query(String::new());
    }

    /// The search lists past queries (`!…`).
    pub fn in_history_search(&self) -> bool {
        self.history_search_text().is_some()
    }

    /// What follows `history.prefix` in the search: a symbol works on its own (`!rust`), a word
    /// needs a space (`h rust`). None when that isn't what's typed, or the prefix is "".
    fn history_search_text(&self) -> Option<&str> {
        let prefix = self.history_config.prefix.as_str();
        if prefix.is_empty() || self.mode.is_some() || self.queries.is_none() {
            return None;
        }
        let text = self.query.text.trim_start();
        let rest = text.strip_prefix(prefix)?;
        if prefix.ends_with(char::is_alphanumeric) {
            rest.strip_prefix(' ')
        } else {
            Some(rest)
        }
    }

    /// Opened by the main shortcut shortly after closing: bring back the last query, selected,
    /// so typing replaces it (as Spotlight does).
    fn restore_last_query(&mut self) {
        let within = Duration::from_secs(self.history_config.restore_within);
        let Some((text, closed)) = self.last_query.clone() else { return };
        if self.queries.is_none() || within.is_zero() || closed.elapsed() > within {
            return;
        }
        self.recall_query(&text);
        self.query.anchor = 0;
        self.query.focus = self.query.text.len();
        self.restored = true;
    }

    /// Turn window management on or off: its shortcuts and launcher commands, at once.
    pub fn set_windows_enabled(&mut self, on: bool) {
        for id in self.window_hotkeys.drain(..) {
            self.me.unregister_shortcut(id).ok();
        }
        self.windows_problem = None;
        self.windows_config.enabled = on;
        self.engine.set_windows(on);
        if !on {
            return;
        }
        let bindings = match self.windows_config.bindings() {
            Ok(bindings) => bindings,
            Err(err) => {
                self.windows_problem = Some(err);
                return;
            }
        };
        let mut taken = Vec::new();
        for (command, accel) in bindings {
            let Ok(shortcut) = accel.parse::<Shortcut>() else {
                taken.push(format!("“{accel}” isn't a shortcut"));
                continue;
            };
            match self.me.register_shortcut(shortcut, move |s: &mut Genie, _| s.run_window(command)) {
                Ok(id) => self.window_hotkeys.push(id),
                Err(_) => taken.push(welcome::caps(&accel).join("")),
            }
        }
        if !taken.is_empty() {
            let by = if window_manager::rectangle_running() { " (Rectangle is running and uses the same ones)" } else { "" };
            self.windows_problem = Some(format!("Some window shortcuts are taken{by}: {}", taken.join(", ")));
        }
    }

    /// Move or resize the front window.
    pub fn run_window(&mut self, command: genie_core::windows::WindowCommand) {
        if let Err(err) = window_manager::run(command, self.windows_config.gap, self.windows_config.cycle, &mut self.restore) {
            eprintln!("genie: {}: {err}", command.title());
        }
    }

    /// Open the clipboard history and start watching the clipboard.
    fn start_clipboard(&mut self) {
        if !self.clip_config.enabled {
            return;
        }
        let Some(dir) = state_dir() else { return };
        match History::open(&dir, &self.clip_config) {
            Ok(history) => self.history = Some(history),
            Err(err) => {
                self.clip_problem = Some(format!("Clipboard history couldn't open: {err}"));
                return;
            }
        }
        let me = self.me.clone();
        pasteboard::watch(self.clip_config.clone(), move |clip| me.update(move |s: &mut Genie, _| s.copied(clip)));
        let accel = self.clip_config.hotkey.clone();
        match accel.parse::<Shortcut>() {
            Ok(shortcut) => match self.me.register_shortcut(shortcut.clone(), toggle_clipboard) {
                Ok(id) => self.clip_hotkey_id = Some(id),
                Err(err) => {
                    let keys = welcome::caps(&accel).join(" ");
                    let owner = self.me.shortcut_owner(&shortcut).unwrap_or_else(|| "another app".into());
                    self.clip_problem = Some(match err {
                        ShortcutError::Conflict => format!("The clipboard shortcut {keys} is used by {owner}."),
                        err => format!("The clipboard shortcut {keys} can't be used: {err}"),
                    });
                }
            },
            Err(err) => self.clip_problem = Some(format!("“{accel}” isn't a shortcut: {err}")),
        }
    }

    /// Something was just copied.
    fn copied(&mut self, clip: NewClip) {
        let Some(history) = &mut self.history else { return };
        match history.add(clip) {
            Ok(true) if self.in_clipboard() && self.me.is_visible() => self.rerun(),
            Ok(_) => {}
            Err(err) => eprintln!("genie: clipboard history: {err}"),
        }
    }

    pub fn in_clipboard(&self) -> bool {
        self.mode.as_ref().is_some_and(|m| m.kind == ModeKind::Clipboard)
    }

    /// The optional emoji hotkey; a problem shows in the clipboard/emoji warning row.
    fn start_emoji_hotkey(&mut self) {
        let accel = self.emoji_hotkey.clone();
        if accel.is_empty() {
            return;
        }
        let result = accel.parse::<Shortcut>().map_err(|e| e.to_string()).and_then(|shortcut| {
            self.me.register_shortcut(shortcut.clone(), toggle_emoji).map_err(|err| match err {
                ShortcutError::Conflict => {
                    format!("used by {}", self.me.shortcut_owner(&shortcut).unwrap_or_else(|| "another app".into()))
                }
                err => err.to_string(),
            })
        });
        if let Err(err) = result {
            let keys = welcome::caps(&accel).join(" ");
            self.clip_problem = Some(format!("The emoji shortcut {keys} can't be used: {err}"));
        }
    }

    /// Open the launcher on the emoji picker.
    pub fn show_emoji(&mut self) {
        let prefix = self.emoji_prefix.clone();
        self.mode = Some(Mode::emoji(&prefix));
        self.set_query(String::new());
        self.picked = 0;
        self.show();
    }

    /// The form's text fields, by index (name, URL, notes); the query when there's no form.
    pub fn form_field(&mut self, i: usize) -> &mut TextEdit {
        match &mut self.form {
            Some(form) => match i {
                0 => &mut form.name,
                1 => &mut form.url,
                _ => &mut form.notes,
            },
            None => &mut self.query,
        }
    }

    pub fn me_handle(&self) -> AppHandle<Genie> {
        self.me.clone()
    }

    /// The query lists go links (`go/…`).
    pub fn in_golinks(&self) -> bool {
        self.mode.is_none() && self.form.is_none() && golink_ui::is_go_query(self.query.text.trim_start())
    }

    /// ⇥ on a go link row: complete its name, so arguments can follow.
    pub fn complete_golink(&mut self) {
        if let Some(name) = self.results.get(self.picked).and_then(golink_ui::row_name) {
            self.set_query(format!("go/{name}/"));
            self.query_changed();
        }
    }

    /// ⌘⌫ on a go link row: ask, then delete on the second press.
    pub fn delete_picked_golink(&mut self) {
        let Some(name) = self.results.get(self.picked).and_then(golink_ui::row_name) else { return };
        if self.golink_delete.as_deref() != Some(name.as_str()) {
            self.status = Some(format!("Press ⌘⌫ again to delete go/{name}"));
            self.golink_delete = Some(name);
            return;
        }
        self.golink_delete = None;
        self.trash_confirm = false;
        self.status = match self.golinks.delete(&name) {
            Ok(()) => Some(format!("Deleted go/{name}")),
            Err(err) => Some(err),
        };
        self.rerun();
    }

    /// ⌘E on a go link row.
    pub fn edit_picked_golink(&mut self, tx: &mut Tx) {
        if let Some(name) = self.results.get(self.picked).and_then(golink_ui::row_name) {
            self.edit_golink(&name, tx);
        }
    }

    pub fn in_emoji(&self) -> bool {
        self.mode.as_ref().is_some_and(|m| m.kind == ModeKind::Emoji)
    }

    /// Paste `text` into the app in front (or only copy it), as clipboard entries paste.
    pub fn paste_text(&mut self, text: &str, copy_only: bool, tx: &mut Tx) {
        self.record_query();
        if self.in_emoji()
            && let Some(emoji) = self.emojis.get(self.picked).cloned()
        {
            self.emoji.used(&emoji);
        }
        pasteboard::write(genie_core::clipboard::ClipKind::Text, text, None);
        self.hide(tx);
        if copy_only {
            return;
        }
        if pasteboard::accessibility_trusted() {
            pasteboard::paste_soon();
        } else {
            pasteboard::request_accessibility();
        }
    }

    /// The clipboard entry the picked row shows.
    pub fn picked_clip(&self) -> Option<&Clip> {
        let id = self.results.get(self.picked)?.id.strip_prefix("clip:")?.parse().ok()?;
        self.history.as_ref()?.get(id)
    }

    /// Open the launcher on the clipboard history.
    pub fn show_clipboard(&mut self) {
        self.mode = Some(Mode::clipboard());
        self.set_query(String::new());
        self.picked = 0;
        self.show();
    }

    /// Put clip `id` back on the clipboard and (unless `copy_only`) paste it into the app in
    /// front. Without the Accessibility permission it's only copied, and macOS is asked once.
    pub fn paste_clip(&mut self, id: i64, copy_only: bool, tx: &mut Tx) {
        let Some(clip) = self.history.as_ref().and_then(|h| h.get(id)).cloned() else { return };
        pasteboard::write(clip.kind, clip.content(), clip.image.as_deref());
        self.hide(tx);
        if copy_only {
            return;
        }
        if pasteboard::accessibility_trusted() {
            pasteboard::paste_soon();
        } else {
            pasteboard::request_accessibility();
        }
    }

    /// ⌘⌫ on a clipboard row: forget it.
    pub fn delete_picked_clip(&mut self) {
        let Some(id) = self.picked_clip().map(|c| c.id) else { return };
        if let Some(history) = &mut self.history
            && let Err(err) = history.delete(id)
        {
            eprintln!("genie: clipboard history: {err}");
        }
        self.rerun();
    }

    pub fn clear_clipboard(&mut self) {
        if let Some(history) = &mut self.history
            && let Err(err) = history.clear()
        {
            eprintln!("genie: clipboard history: {err}");
        }
        self.previews.clear();
        self.rerun();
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
        self.start_clipboard();
        if self.windows_config.enabled {
            self.set_windows_enabled(true);
        }
        self.start_emoji_hotkey();
        self.refresh_golink_servers();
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
        self.emojis.clear();
        self.results = match &self.mode {
            Some(mode) if mode.kind == ModeKind::Emoji => {
                self.emojis = self.emoji.search(&self.query.text);
                self.emojis
                    .iter()
                    .map(|e| Item {
                        id: format!("emoji:{}", e.glyph),
                        title: e.glyph.clone(),
                        subtitle: e.name.into(),
                        section: e.category.into(),
                        icon: Icon::None,
                        action: Action::Paste(e.glyph.clone()),
                        tier: Tier::Intent,
                        score: 0,
                    })
                    .collect()
            }
            Some(mode) if mode.kind == ModeKind::Clipboard => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                match &mut self.history {
                    Some(history) => history.search(&self.query.text, CLIP_RESULTS).iter().map(|c| c.item(now)).collect(),
                    None => vec![warning(
                        "clipboard-off",
                        "Clipboard history is off",
                        self.clip_problem.as_deref().unwrap_or("Turn it on with clipboard = { enabled = true } in init.lua"),
                        Action::EditConfig,
                    )],
                }
            }
            Some(mode) => self.engine.search_mode(&mode.keyword, &self.query.text),
            None if golink_ui::is_go_query(self.query.text.trim_start()) => {
                let input = self.query.text.trim_start()[3..].to_owned();
                // A server's link with arguments: ask the server where it really goes.
                if input.contains('/')
                    && let genie_core::golinks::Resolved::Server { url, .. } = self.golinks.resolve(&input)
                {
                    self.ask_golink_server(url);
                }
                golink_ui::results(&self.golinks, &input, &mut self.fuzzy, self.golink_preview.as_ref())
            }
            None if self.in_history_search() => {
                let rest = self.history_search_text().unwrap_or_default().to_owned();
                let past = self.queries.as_mut().map(|h| h.search(&rest, HISTORY_RESULTS)).unwrap_or_default();
                past.into_iter()
                    .map(|q| Item {
                        id: format!("history:{q}"),
                        title: q.clone(),
                        subtitle: String::new(),
                        section: "Query History".into(),
                        icon: Icon::Symbol("history"),
                        action: Action::Recall(q),
                        tier: Tier::Intent,
                        score: 0,
                    })
                    .collect()
            }
            None => self.engine.search(&self.query.text),
        };
        if self.mode.is_none() && self.query.text.trim().is_empty() {
            if let Some(error) = &self.config_error {
                self.results.push(warning("config-error", "Config error — ↩ to edit init.lua", error, Action::EditConfig));
            }
            if let Some(problem) = &self.hotkey_problem {
                self.results.push(warning("hotkey", "Genie's shortcut isn't working — ↩ to fix", problem, Action::ShowWelcome));
            }
            if let Some(problem) = &self.windows_problem {
                self.results.push(warning("windows", "Window shortcuts aren't all working — ↩ to edit init.lua", problem, Action::EditConfig));
            }
            if let Some(problem) = &self.clip_problem {
                self.results.push(warning("clipboard", "Clipboard history isn't working — ↩ to edit init.lua", problem, Action::EditConfig));
            }
        }
        self.describe_trash();
        self.picked = self.picked.min(self.results.len().saturating_sub(1));
        self.request_icons();
    }

    /// Empty Trash's row says what it would delete, and asks once more before it does.
    fn describe_trash(&mut self) {
        let empty_trash = Action::System(genie_core::SystemCommand::EmptyTrash);
        let Some(item) = self.results.iter_mut().find(|i| i.action == empty_trash) else { return };
        let count = system::trash_count();
        let items = |n: usize| if n == 1 { "1 item".to_owned() } else { format!("{n} items") };
        item.subtitle = match (self.trash_confirm, count) {
            (_, Some(0)) => "The Trash is empty".into(),
            (true, Some(n)) => format!("↩ again to delete {} for good", items(n)),
            (true, None) => "↩ again to delete everything in it for good".into(),
            (false, Some(n)) => items(n),
            (false, None) => String::new(),
        };
        if self.trash_confirm && count != Some(0) {
            item.title = "Empty Trash?".into();
        }
    }

    /// ↩ on Empty Trash: the first time asks, the second empties it.
    pub fn empty_trash(&mut self, tx: &mut Tx) {
        if system::trash_count() == Some(0) {
            return self.hide(tx);
        }
        if !self.trash_confirm {
            self.trash_confirm = true;
            return self.rerun();
        }
        system::run(genie_core::SystemCommand::EmptyTrash);
        self.hide(tx);
    }

    /// The query changed: enter a search mode on `<prefix><space>`, then search.
    pub fn query_changed(&mut self) {
        self.picked = 0;
        self.recall = None;
        // Typing over a restored query starts a new search: out of its mode too.
        if std::mem::take(&mut self.restored) {
            self.mode = None;
        }
        self.status = None;
        self.golink_delete = None;
        self.trash_confirm = false;
        // The emoji prefix: a symbol (":") opens the picker at once, a word needs a space.
        let prefix = self.emoji_prefix.clone();
        let symbol = prefix.chars().next().is_some_and(|c| !c.is_alphanumeric());
        let emoji_rest = if prefix.is_empty() {
            None
        } else if symbol {
            self.query.text.strip_prefix(prefix.as_str()).map(str::to_owned)
        } else {
            self.query.text.strip_prefix(&format!("{prefix} ")).map(str::to_owned)
        };
        if self.mode.is_none()
            && let Some(rest) = emoji_rest
        {
            self.mode = Some(Mode::emoji(&prefix));
            self.set_query(rest);
        } else if self.mode.is_none()
            && let Some((keyword, rest)) = self.query.text.split_once(' ')
        {
            let mode = if keyword == CLIP_PREFIX {
                Some(Mode::clipboard())
            } else {
                self.engine.mode_name(keyword).map(|name| Mode { keyword: keyword.to_owned(), name: name.to_owned(), kind: ModeKind::Web })
            };
            if let Some(mode) = mode {
                self.mode = Some(mode);
                self.set_query(rest.trim_start().to_owned());
            }
        }
        self.rerun();
    }

    /// Leave the search mode, keeping what was typed.
    pub fn exit_mode(&mut self) {
        self.mode = None;
        self.rerun();
    }

    /// Typed text that arrived while the search field didn't have focus: add it to the query.
    pub fn type_text(&mut self, typed: &str) {
        let text = format!("{}{typed}", self.query.text);
        self.set_query(text);
        self.query_changed();
    }

    fn set_query(&mut self, text: String) {
        let end = text.len();
        self.query = TextEdit::new(text);
        self.query.set_caret(end);
        self.query.focused = true;
    }

    /// The query browses folders (`/…` or `~/…`).
    pub fn exploring(&self) -> bool {
        self.mode.is_none() && genie_core::providers::paths::is_path_query(self.query.text.trim())
    }

    /// ⇥: complete the picked entry into the query (folders get a `/`, so the next list is
    /// their contents).
    pub fn complete_path(&mut self) {
        let Some(path) = self.results.get(self.picked).and_then(Item::path).map(PathBuf::from) else { return };
        self.set_query(genie_core::providers::paths::completion(&path));
        self.query_changed();
    }

    /// ⇧⇥: up one folder.
    pub fn path_up(&mut self) {
        if let Some(parent) = genie_core::providers::paths::parent(self.query.text.trim()) {
            self.set_query(parent);
            self.query_changed();
        }
    }

    pub fn request_icons(&mut self) {
        if self.cache.is_none() {
            return;
        }
        // Icons of everything ever shown would add up over days of searching: start over past
        // a few hundred (the ones on screen load again at once).
        if self.icons.len() > MAX_ICONS {
            self.icons.clear();
            self.thumbnails.clear();
        }
        let mut images = Vec::new();
        for item in &self.results {
            match &item.icon {
                Icon::File(path) if !self.icons.contains_key(path) => {
                    let icon = self.cache.as_ref().map(|c| c.app_icon(path, view::ICON));
                    self.icons.extend(icon.map(|i| (path.clone(), i)));
                }
                Icon::Image(path) if !self.icons.contains_key(path) => images.push(path.clone()),
                _ => {}
            }
        }
        // Clipboard images load from small copies: a screenshot decodes to tens of MB, and
        // macOS keeps the memory a decode used with the process.
        let mut missing = Vec::new();
        for path in images {
            match self.scaled_image(&path, Scaled::Thumbnail) {
                Some(scaled) => {
                    let icon = self.cache.as_ref().map(|c| c.file_scaled(&scaled, view::ICON, 2.0));
                    self.icons.extend(icon.map(|i| (path.clone(), i)));
                    self.thumbnails.push(path);
                }
                None => missing.push((path, Scaled::Thumbnail)),
            }
        }
        // The picked image clip, larger, for the preview pane (only a few kept).
        if let Some(path) = self.picked_clip().and_then(|c| c.image.clone())
            && !self.previews.contains_key(&path)
        {
            match self.scaled_image(&path, Scaled::Preview) {
                Some(scaled) => {
                    if self.previews.len() > 24 {
                        self.previews.clear();
                    }
                    let image = self.cache.as_ref().map(|c| c.file_scaled(&scaled, PREVIEW_MAX, 2.0));
                    self.previews.extend(image.map(|i| (path, i)));
                }
                None => missing.insert(0, (path, Scaled::Preview)),
            }
        }
        self.make_scaled(missing);
    }

    /// `image`'s small copy to load, if it's made.
    fn scaled_image(&self, image: &Path, size: Scaled) -> Option<PathBuf> {
        let scaled = genie_core::clipboard::scaled_path(image, size);
        if scaled.exists() {
            return Some(scaled);
        }
        // Headless renders wait for it.
        headless().then(|| genie_core::clipboard::ensure_scaled(image, size)).flatten()
    }

    /// Make missing small copies one at a time in the background (each in its own `sips`), then
    /// load them.
    fn make_scaled(&mut self, images: Vec<(PathBuf, Scaled)>) {
        let images: Vec<_> = images.into_iter().filter(|(path, size)| self.scaling.insert((path.clone(), *size))).collect();
        if images.is_empty() {
            return;
        }
        let me = self.me.clone();
        std::thread::spawn(move || {
            for (path, size) in &images {
                genie_core::clipboard::ensure_scaled(path, *size);
            }
            me.update(move |s: &mut Genie, _| {
                for done in &images {
                    s.scaling.remove(done);
                }
                s.request_icons();
            });
        });
    }

    fn connect_icons(&mut self, waker: Waker) {
        if self.cache.is_none() {
            self.cache = Some(ImageCache::new(waker));
            self.request_icons();
        }
    }

    pub fn show(&mut self) {
        self.engine.refresh();
        // Links files may have changed (edited, or pulled with your dotfiles), and golink
        // servers may have new links.
        self.golinks.reload_if_changed();
        self.refresh_golink_servers();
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
        // The clipboard doesn't count: closing it keeps the last query from before.
        if !self.in_clipboard() {
            self.last_query = self.full_query().map(|q| (q, Instant::now()));
        }
        self.recall = None;
        self.restored = false;
        self.query.clear();
        self.results.clear();
        self.picked = 0;
        self.mode = None;
        self.shift_tap = None;
        // Images are the big ones: let them go until the clipboard opens again.
        self.previews.clear();
        for path in self.thumbnails.drain(..) {
            self.icons.remove(&path);
        }
        self.form = None;
        self.status = None;
        self.golink_delete = None;
        self.trash_confirm = false;
        tx.close_window();
    }

    /// Run the picked row's action.
    pub fn activate(&mut self, tx: &mut Tx) {
        if let Some(item) = self.results.get(self.picked) {
            let action = item.action.clone();
            self.record_query();
            actions::run(self, tx, action);
        }
    }

    /// ⌘↩: show the picked file or folder in Finder.
    pub fn reveal(&mut self, tx: &mut Tx) {
        if let Some(path) = self.results.get(self.picked).and_then(Item::path).map(PathBuf::from) {
            self.record_query();
            system::reveal(&path);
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
        let clip_path = self.picked_clip().and_then(|c| {
            c.image.clone().or_else(|| {
                (c.kind == genie_core::clipboard::ClipKind::Files).then(|| PathBuf::from(c.content().lines().next().unwrap_or("")))
            })
        });
        let Some(path) = clip_path.or_else(|| self.results.get(self.picked).and_then(Item::path).map(PathBuf::from)) else {
            return;
        };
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
        section: "Genie".into(),
        icon: Icon::Symbol("warning"),
        action,
        tier: Tier::Intent,
        score: 0,
    }
}

fn toggle(s: &mut Genie, tx: &mut Tx) {
    if s.me.is_visible() {
        s.hide(tx);
    } else {
        s.restore_last_query();
        s.show();
    }
}

/// Saved in `history.db` (headless renders keep theirs in memory), or None when it's off.
fn open_query_history(config: &config::HistoryConfig) -> Option<QueryHistory> {
    if !config.enabled {
        return None;
    }
    let dir = if config.save && !headless() { state_dir() } else { None };
    QueryHistory::open(dir.as_deref(), config.max_items)
        .map_err(|err| eprintln!("genie: query history: {err}"))
        .ok()
}

fn toggle_emoji(s: &mut Genie, tx: &mut Tx) {
    if s.me.is_visible() && s.in_emoji() { s.hide(tx) } else { s.show_emoji() }
}

fn toggle_clipboard(s: &mut Genie, tx: &mut Tx) {
    if s.me.is_visible() && s.in_clipboard() { s.hide(tx) } else { s.show_clipboard() }
}

/// `~/Library/Application Support/<bundle id>`: state Genie keeps (not settings).
pub fn state_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support").join(BUNDLE_ID);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Headless snapshots (`--snap out.png --scene calc`): type a query and wait for icons.
fn scene(s: &mut Genie, query: &str) {
    s.engine.wait_ready(query);
    s.connect_icons(Arc::new(|| {}));
    s.set_query(query.to_owned());
    s.query_changed();
    // Shown, so `--desktop` renders (README screenshots) composite it over the backdrop.
    s.me.open();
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

/// Headless snapshot of the clipboard history, with sample entries in a throwaway history.
fn clipboard_scene(s: &mut Genie) {
    let dir = std::env::temp_dir().join(format!("genie-clip-scene-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).ok();
    let Ok(mut history) = History::open(&dir, &config::ClipboardConfig::default()) else { return };
    let safari = Some(PathBuf::from("/Applications/Safari.app"));
    let notes = Some(PathBuf::from("/System/Applications/Notes.app"));
    let entries = [
        NewClip { files: vec![PathBuf::from("/Applications/Safari.app")], app_name: "Finder".into(), ..NewClip::default() },
        NewClip {
            png: Some(include_bytes!("../../../assets/icon-1024.png").to_vec()),
            size: Some((1024, 1024)),
            app_name: "Preview".into(),
            ..NewClip::default()
        },
        NewClip {
            text: Some("fn main() {\n    println!(\"hello, genie\");\n}\n".into()),
            app_name: "Notes".into(),
            app_path: notes.clone(),
            ..NewClip::default()
        },
        NewClip { text: Some("https://github.com/hansbala/genie".into()), app_name: "Safari".into(), app_path: safari, ..NewClip::default() },
        NewClip { text: Some("Pick up oat milk, lemons and basil on the way home.".into()), app_name: "Notes".into(), app_path: notes, ..NewClip::default() },
    ];
    for entry in entries {
        history.add(entry).ok();
    }
    s.history = Some(history);
    s.connect_icons(Arc::new(|| {}));
    s.mode = Some(Mode::clipboard());
    s.set_query(String::new());
    s.picked = 0;
    s.rerun();
    s.me.open();
    for _ in 0..2 {
        for icon in s.icons.values().chain(s.previews.values()) {
            icon.wait().ok();
        }
        s.request_icons();
    }
}

/// Headless snapshots of go links, from a throwaway links file.
fn golinks_scene(s: &mut Genie, query: &str) {
    let file = std::env::temp_dir().join(format!("genie-golinks-scene-{}.lua", std::process::id()));
    std::fs::write(
        &file,
        r#"return {
  code = "https://github.com/hansbala/genie",
  logs = { url = "https://grafana.example.com/explore?query={query}", notes = "Production logs" },
  prs = { url = "https://github.com/pulls?q=is:open+is:pr+review-requested:{path:@me}", notes = "Waiting for my review" },
  standup = { url = "https://meet.google.com/abc-defg-hij", notes = "Daily standup" },
  ["team/oncall"] = { url = "https://pagerduty.example.com/schedules/{1:platform}", notes = "Who's on call" },
}
"#,
    )
    .ok();
    s.golinks = GoLinks::load(&[file.display().to_string()]);
    scene(s, query);
}

fn golink_server_scene(s: &mut Genie, query: &str) {
    let Some(server) = std::env::var("GENIE_TEST_GOLINK").ok().filter(|_| cfg!(debug_assertions)) else { return };
    let file = std::env::temp_dir().join(format!("genie-golinks-mine-{}.lua", std::process::id()));
    std::fs::write(&file, "return {\n  standup = { url = \"https://meet.google.com/abc-defg-hij\", notes = \"Mine\" },\n}\n").ok();
    s.golinks = GoLinks::load(&[server.clone(), file.display().to_string()]);
    if let Ok(links) = genie_core::golinks::fetch_server(&server) {
        s.golinks.set_server_links(&server, links);
    }
    let input = query.trim_start_matches("go/");
    if let genie_core::golinks::Resolved::Server { url, .. } = s.golinks.resolve(input) {
        let target = genie_core::golinks::ask_server(&url);
        s.golink_preview = Some(golink_ui::Preview { url, target });
    }
    scene(s, query);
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
        on_key: Some(view::unfocused_key),
        scenes: &[
            ("empty", |s| scene(s, "")),
            ("apps", |s| scene(s, "saf")),
            ("calc", |s| scene(s, "5 km to mi")),
            ("web", |s| scene(s, "g rune ui framework")),
            ("system", |s| scene(s, "lock")),
            ("system-settings", |s| scene(s, "login")),
            ("power", |s| scene(s, "sh")),
            ("files", |s| scene(s, "genie")),
            ("welcome", |s| scene(s, "welcome")),
            ("google", |s| scene(s, "g ")),
            ("clipboard", clipboard_scene),
            ("history-restore", |s| {
                // Closed on "g rust lifetimes" a moment ago, then opened with the main shortcut.
                s.last_query = Some(("g rust lifetimes".into(), Instant::now()));
                scene(s, "");
                s.restore_last_query();
            }),
            ("history-search", |s| {
                if let Some(history) = &mut s.queries {
                    for q in ["~/Downloads/", "g rust lifetimes", "15% of 80", "go/standup", ":tada", "safari", "5 km to mi"] {
                        history.record(q).ok();
                    }
                }
                scene(s, "!");
            }),
            ("history", |s| {
                if let Some(history) = &mut s.queries {
                    for q in ["safari", "g rust lifetimes", "23 * 4", "go/prs", ":fire", "~/Downloads/"] {
                        history.record(q).ok();
                    }
                }
                scene(s, "");
            }),
            // Memory check: every PNG in $GENIE_TEST_IMAGES as an image clip (screenshot-sized
            // ones show what a long clipboard history of screenshots costs).
            ("clipboard-images", |s| {
                clipboard_scene(s);
                let dir = std::env::var_os("GENIE_TEST_IMAGES").map(PathBuf::from).unwrap_or_default();
                let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
                files.sort();
                if let Some(history) = &mut s.history {
                    for file in files.iter().filter(|f| f.extension().is_some_and(|x| x == "png")) {
                        let Ok(png) = std::fs::read(file) else { continue };
                        history.add(NewClip { png: Some(png), size: Some((3456, 2234)), app_name: "Screenshot".into(), ..NewClip::default() }).ok();
                    }
                }
                s.rerun();
            }),
            ("clipboard-many", |s| {
                clipboard_scene(s);
                if let Some(history) = &mut s.history {
                    for i in (1..=40).rev() {
                        history
                            .add(NewClip { text: Some(format!("Copied line number {i}")), app_name: "Notes".into(), ..NewClip::default() })
                            .ok();
                    }
                }
                s.rerun();
            }),
            ("golinks", |s| golinks_scene(s, "go/")),
            ("golinks-args", |s| golinks_scene(s, "go/prs/bradfitz")),
            ("golinks-missing", |s| golinks_scene(s, "go/roadmap")),
            // Debug builds: links from the golink server in GENIE_TEST_GOLINK (a fake one, in tests).
            ("golinks-server", |s| golink_server_scene(s, "go/")),
            ("golinks-server-args", |s| golink_server_scene(s, "go/prs/bradfitz")),
            ("golinks-form", |s| {
                golinks_scene(s, "go/");
                let mut form = GoForm::new("docs", "https://docs.rs/releases/search?query={query}", "Search docs.rs", None);
                form.error = None;
                s.form = Some(form);
            }),
            ("golinks-taken", |s| {
                golinks_scene(s, "go/");
                let mut form = GoForm::new("prs", "https://github.com/pulls", "", None);
                form.confirm_replace = true;
                form.error = Some("go/prs already exists — ↩ again to replace it.".into());
                s.form = Some(form);
            }),
            ("emoji", |s| scene(s, ":")),
            ("emoji-search", |s| scene(s, ":party")),
            ("paths", |s| scene(s, "/Applications/")),
            ("windows", |s| {
                s.engine.set_windows(true);
                scene(s, "half");
            }),
            // For the README: apps and commands only, so no personal file names show.
            ("showcase", |s| {
                let mut config = config::Config::default();
                config.files.enabled = false;
                s.engine = Engine::new(&config, Arc::new(|| {}));
                scene(s, "s");
            }),
            ("paths-filter", |s| scene(s, "~/Desk")),
            ("clipboard-image", |s| {
                clipboard_scene(s);
                s.picked = 3;
                s.request_icons();
                for icon in s.previews.values() {
                    icon.wait().ok();
                }
            }),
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
