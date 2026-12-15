//! The welcome window: four steps, as macOS's Setup Assistant does.
//!
//! Welcome → Pick your shortcut → Make it yours → You're all set.
//!
//! It opens by itself on first launch, and again from "Welcome to Genie" (search or menu bar).
//! Every choice applies at once (no restart) and is written into `init.lua`, which stays the one
//! place Genie's settings live.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use genie_core::config::{self, Value};
use rune::{
    Align, AppHandle, Color, Cx, El, Image, ImageCache, Key, KeyEvent, OverlayHandle, Shortcut, SurfaceFit, TextStyle,
    Transition, Tx, Waker, col, el, icon, row, spacer, text,
};

use crate::helper::Helper;
use crate::system::{self, Settings};
use crate::{Genie, login, symbols};

pub const SIZE: (f32, f32) = (560.0, 600.0);
const STEPS: usize = 4;
pub const CMD_SPACE: &str = "cmd+space";
pub const CMD_SHIFT_SPACE: &str = "cmd+shift+space";

const TITLE: TextStyle = TextStyle::new(26.0, 700.0);
const LEAD: TextStyle = TextStyle::new(15.0, 400.0);
const BODY: TextStyle = TextStyle::new(13.0, 400.0);
const BODY_STRONG: TextStyle = TextStyle::new(13.0, 600.0);
const SMALL: TextStyle = TextStyle::new(11.5, 400.0);
const CAP: TextStyle = TextStyle::new(13.0, 500.0);
const BUTTON: TextStyle = TextStyle::new(13.0, 600.0);

static ICON_PNG: &[u8] = include_bytes!("../../../assets/icon-1024.png");

pub struct Welcome {
    pub step: usize,
    /// Which way the last step change went, so pages slide in from the right going forward.
    forward: bool,
    pub hotkey: String,
    pub hotkey_problem: Option<String>,
    pub spotlight_has_cmd_space: bool,
    /// The user picked ⌘Space and was sent to System Settings to turn Spotlight's off.
    pub waiting_for_spotlight: bool,
    pub launch_at_login: bool,
    pub menubar: bool,
    pub full_disk_access: bool,
    /// Accessibility: lets Genie press ⌘V to paste clipboard history into other apps.
    pub accessibility: bool,
    clip_hotkey: String,
    /// Window management (off until turned on), and whether Rectangle is running alongside.
    pub windows: bool,
    pub rectangle_running: bool,
    /// A setting couldn't be written to init.lua.
    pub error: Option<String>,
    icon: Option<Image>,
    cache: Option<ImageCache>,
    watching: Arc<AtomicBool>,
    launcher: AppHandle<Genie>,
    helper: OverlayHandle<Helper>,
    me: AppHandle<Welcome>,
}

impl Welcome {
    pub fn new(launcher: AppHandle<Genie>, helper: OverlayHandle<Helper>, me: AppHandle<Welcome>, config: &config::Config) -> Self {
        Self {
            step: 0,
            forward: true,
            hotkey: config.hotkey.clone(),
            hotkey_problem: None,
            spotlight_has_cmd_space: true,
            waiting_for_spotlight: false,
            launch_at_login: config.launch_at_login,
            menubar: config.menubar,
            full_disk_access: false,
            accessibility: false,
            clip_hotkey: config.clipboard.hotkey.clone(),
            windows: config.windows.enabled,
            rectangle_running: false,
            error: None,
            icon: None,
            cache: None,
            watching: Arc::new(AtomicBool::new(false)),
            launcher,
            helper,
            me,
        }
    }

    pub fn connect(&mut self, waker: Waker) {
        if self.cache.is_some() {
            return;
        }
        let cache = ImageCache::new(waker);
        self.icon = Some(cache.load_scaled(ICON_PNG, 112.0, 2.0));
        self.cache = Some(cache);
    }

    /// Show the window from the start and watch Spotlight's shortcut and Full Disk Access
    /// while it's open, so the steps react the moment you change them in System Settings.
    pub fn open(&mut self) {
        self.step = 0;
        self.error = None;
        self.watch();
        self.me.open();
        self.me.focus();
    }

    pub fn watch(&mut self) {
        if self.watching.swap(true, Ordering::AcqRel) {
            return;
        }
        let (watching, me) = (self.watching.clone(), self.me.clone());
        std::thread::spawn(move || {
            while watching.load(Ordering::Acquire) {
                let (spotlight, full_disk) = (system::spotlight_has_cmd_space(), system::full_disk_access());
                let accessibility = crate::pasteboard::accessibility_trusted();
                let rectangle = crate::window_manager::rectangle_running();
                me.update(move |w: &mut Welcome, _| {
                    w.rectangle_running = rectangle;
                    w.observed(spotlight, full_disk, accessibility);
                });
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    fn observed(&mut self, spotlight_has_cmd_space: bool, full_disk_access: bool, accessibility: bool) {
        self.spotlight_has_cmd_space = spotlight_has_cmd_space;
        if (full_disk_access && !self.full_disk_access) || (accessibility && !self.accessibility) {
            self.helper.update(|h: &mut Helper, _| h.hide());
        }
        self.full_disk_access = full_disk_access;
        self.accessibility = accessibility;
        if self.waiting_for_spotlight && !spotlight_has_cmd_space {
            self.apply_hotkey(CMD_SPACE.to_owned());
        }
    }

    /// Open Full Disk Access with the "drag Genie in" card beside it. Granting it makes System
    /// Settings offer "Quit & Reopen"; Genie takes that quit as a restart.
    fn request_full_disk_access(&mut self) {
        system::open_settings(Settings::FullDiskAccess);
        self.helper.update(|h: &mut Helper, _| h.show());
        self.launcher.update(|g: &mut Genie, _| g.expect_permission_restart());
    }

    /// Open Accessibility with the "drag Genie in" card. Takes effect without a restart.
    fn request_accessibility(&mut self) {
        system::open_settings(Settings::Accessibility);
        self.helper.update(|h: &mut Helper, _| h.show());
    }

    pub fn closed(&mut self) {
        self.watching.store(false, Ordering::Release);
        self.helper.update(|h: &mut Helper, _| h.hide());
        self.waiting_for_spotlight = false;
        mark_welcomed();
    }

    fn choose_hotkey(&mut self, accel: &str) {
        if accel == CMD_SPACE && self.spotlight_has_cmd_space && self.hotkey != CMD_SPACE {
            self.waiting_for_spotlight = true;
            system::open_settings(Settings::KeyboardShortcuts);
            return;
        }
        self.waiting_for_spotlight = false;
        self.apply_hotkey(accel.to_owned());
    }

    fn apply_hotkey(&mut self, accel: String) {
        self.waiting_for_spotlight = false;
        let me = self.me.clone();
        self.launcher.update(move |g: &mut Genie, _| {
            let result = g.set_hotkey(&accel);
            me.update(move |w: &mut Welcome, _| w.hotkey_applied(accel, result));
        });
    }

    fn hotkey_applied(&mut self, accel: String, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.hotkey_problem = None;
                self.save("hotkey", Value::Str(accel.clone()));
                self.hotkey = accel;
            }
            Err(problem) => self.hotkey_problem = Some(problem),
        }
    }

    fn set_launch_at_login(&mut self, on: bool) {
        self.launch_at_login = on;
        login::sync(on);
        self.save("launch_at_login", Value::Bool(on));
    }

    fn set_windows(&mut self, on: bool) {
        self.windows = on;
        self.launcher.update(move |g: &mut Genie, _| g.set_windows_enabled(on));
        self.save("windows.enabled", Value::Bool(on));
    }

    fn set_menubar(&mut self, on: bool) {
        self.menubar = on;
        self.launcher.update(move |g: &mut Genie, _| g.set_menubar(on));
        self.save("menubar", Value::Bool(on));
    }

    fn save(&mut self, key: &str, value: Value) {
        self.error = config::set_option(key, &value).err();
    }

    fn next(&mut self, tx: &mut Tx) {
        if self.step + 1 < STEPS {
            self.forward = true;
            self.step += 1;
        } else {
            self.finish(tx);
        }
    }

    fn back(&mut self) {
        self.forward = false;
        self.step = self.step.saturating_sub(1);
    }

    fn finish(&mut self, tx: &mut Tx) {
        tx.close_window();
        self.launcher.update(|g: &mut Genie, _| g.show());
    }
}

/// Whether the welcome window was already shown once (it opens by itself only the first time).
pub fn welcomed() -> bool {
    marker().is_some_and(|m| m.exists())
}

fn mark_welcomed() {
    if let Some(path) = marker() {
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, ""));
        if let Err(err) = written {
            eprintln!("genie: {}: {err}", path.display());
        }
    }
}

fn marker() -> Option<PathBuf> {
    state_file("welcomed")
}

fn state_file(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support").join(crate::BUNDLE_ID).join(name))
}

/// The settings step, where the user granted Full Disk Access.
const RESUME_STEP: usize = 2;

/// Before restarting for a permission: reopen the welcome window on the settings step.
pub fn resume_after_restart() {
    if let Some(path) = state_file("resume-welcome") {
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, ""));
        if let Err(err) = written {
            eprintln!("genie: {}: {err}", path.display());
        }
    }
}

/// The step to reopen the welcome window on after a permission restart, once.
pub fn take_resume() -> Option<usize> {
    let path = state_file("resume-welcome")?;
    std::fs::remove_file(path).ok().map(|()| RESUME_STEP)
}

/// Headless snapshots: show `step` with the icon loaded.
pub fn scene(w: &mut Welcome, step: usize) {
    w.connect(std::sync::Arc::new(|| {}));
    if let Some(icon) = &w.icon {
        icon.wait().ok();
    }
    w.step = step;
    // Shown, so `--desktop` renders (README screenshots) composite it over the backdrop.
    w.me.open();
}

pub fn on_key(s: &mut Welcome, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Enter | Key::Right => s.next(tx),
        Key::Left => s.back(),
        Key::Escape => tx.close_window(),
        _ => return false,
    }
    true
}

// ── View ────────────────────────────────────────────────────────────────────────────────────

/// Window colours, as AppKit's window background, grouped-list fill and label colours.
struct Palette {
    bg: Color,
    group: Color,
    ink: Color,
    secondary: Color,
    tertiary: Color,
    separator: Color,
    accent: Color,
}

impl Palette {
    fn new(cx: &Cx<Welcome>) -> Self {
        let dark = cx.system_dark();
        let ink = if dark { Color::WHITE } else { Color::srgb(0x000000) };
        Self {
            bg: Color::srgb(if dark { 0x1F1F21 } else { 0xF4F4F6 }),
            group: if dark { Color::WHITE.alpha(0.06) } else { Color::WHITE },
            ink: ink.alpha(0.88),
            secondary: ink.alpha(0.55),
            tertiary: ink.alpha(0.3),
            separator: ink.alpha(0.08),
            accent: cx.accent(),
        }
    }
}

pub fn view(s: &Welcome, cx: &mut Cx<Welcome>) -> El {
    let p = Palette::new(cx);
    let page = match s.step {
        0 => hello(s, &p),
        1 => shortcut(s, &p),
        2 => settings(s, &p),
        _ => done(s, &p),
    };
    col()
        .w_full()
        .h_full()
        .fill(p.bg)
        // The titlebar band: the window moves from here, traffic lights sit on it.
        .child(el().key("drag").w_full().h(28.0).window_drag())
        .child(
            col()
                .key(format!("page-{}", s.step))
                .transition(page_transition(s.forward))
                .grow(1.0)
                .w_full()
                .px(48.0)
                .pt(20.0)
                .gap(14.0)
                .items_center()
                .child(page),
        )
        .child(footer(s, &p))
}

/// The new page slides a little in from the side it comes from (right going forward, left going
/// back) while it fades in; the old one just fades, so a change of direction never looks crossed.
fn page_transition(forward: bool) -> Transition {
    let from = if forward { 60.0 } else { -60.0 };
    Transition::asymmetric(Transition::offset(from, 0.0).combined(Transition::opacity()), Transition::opacity())
}

fn heading(title: &str, lead: &str, p: &Palette) -> El {
    col()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(title.to_owned()).font(TITLE).color(p.ink).align(Align::Center))
        .child(text(lead.to_owned()).font(LEAD).color(p.secondary).align(Align::Center).wrap().max_w(400.0))
}

fn hello(s: &Welcome, p: &Palette) -> El {
    let icon = match s.icon.as_ref().filter(|i| i.size().is_some()) {
        Some(img) => el().size(112.0, 112.0).pixels_fit(img.pixels(), SurfaceFit::Fit),
        None => el().size(112.0, 112.0),
    };
    col()
        .w_full()
        .gap(18.0)
        .items_center()
        .child(el().h(36.0))
        .child(icon)
        .child(heading("Welcome to Genie", "Apps, files, math and the web — one shortcut away.", p))
        .child(el().h(8.0))
        .child(feature_list(p))
}

fn feature_list(p: &Palette) -> El {
    let line = |symbol: &'static rune::Icon, tint: u32, title: &str, detail: &str| {
        row()
            .gap(12.0)
            .center_y()
            .child(
                el().size(30.0, 30.0)
                    .radius(8.0)
                    .fill(Color::srgb(tint))
                    .center()
                    .child(icon(symbol, 17.0).color(Color::WHITE)),
            )
            .child(
                col()
                    .gap(1.0)
                    .child(text(title.to_owned()).font(BODY_STRONG).color(p.ink))
                    .child(text(detail.to_owned()).font(SMALL).color(p.secondary)),
            )
    };
    col()
        .gap(14.0)
        .child(line(&symbols::SEARCH_FILL, 0x0A84FF, "Find anything", "Apps, files and folders as you type"))
        .child(line(&symbols::CALC, 0xFF9F0A, "Calculate", "Sums, percentages and unit conversions"))
        .child(line(&symbols::BOLT, 0x5E5CE6, "Do things", "Lock, sleep, restart — or search the web"))
}

fn shortcut(s: &Welcome, p: &Palette) -> El {
    let card = |accel: &'static str, title: &'static str, detail: &'static str| {
        let on = s.hotkey == accel || (accel == CMD_SPACE && s.waiting_for_spotlight);
        col()
            .key(format!("hotkey-{accel}"))
            .role("button")
            .label(title)
            .focusable(true)
            .grow(1.0)
            .padding(18.0)
            .gap(12.0)
            .items_center()
            .radius(14.0)
            .fill(p.group)
            .border(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.separator })
            .hover_border(if on { p.accent } else { p.tertiary })
            .press_scale(0.98)
            .child(keycaps(&caps(accel), p))
            .child(
                col()
                    .gap(2.0)
                    .items_center()
                    .child(text(title).font(BODY_STRONG).color(p.ink))
                    .child(text(detail).font(SMALL).color(p.secondary)),
            )
            .on_press(move |s: &mut Welcome| s.choose_hotkey(accel))
    };
    let status: El = if s.waiting_for_spotlight {
        status_line(
            "⏳",
            "In System Settings, open Keyboard Shortcuts… › Spotlight and turn off “Show Spotlight search”. Genie switches to ⌘ Space the moment it’s off.",
            p.secondary,
            p,
        )
    } else if let Some(problem) = &s.hotkey_problem {
        status_line("⚠︎", problem, Color::srgb(0xFF9F0A), p)
    } else {
        row()
            .gap(8.0)
            .center_y()
            .child(text("Try it now — press").font(BODY).color(p.secondary))
            .child(keycaps(&caps(&s.hotkey), p))
    };
    col()
        .w_full()
        .gap(22.0)
        .items_center()
        .child(el().h(12.0))
        .child(heading("Pick your shortcut", "Press it anywhere to open Genie. You can change it later in init.lua.", p))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(card(CMD_SPACE, "Replace Spotlight", "Recommended"))
                .child(card(CMD_SHIFT_SPACE, "Keep Spotlight", "Use both side by side")),
        )
        .child(status)
}

fn status_line(symbol: &str, message: &str, color: Color, p: &Palette) -> El {
    row()
        .w_full()
        .gap(8.0)
        .child(text(symbol.to_owned()).font(BODY).color(color))
        .child(text(message.to_owned()).font(BODY).color(p.secondary).wrap().grow(1.0))
}

fn settings(s: &Welcome, p: &Palette) -> El {
    let allowed = || text("✓ Allowed").font(BODY_STRONG).color(Color::srgb(0x30D158));
    let full_disk: El = if s.full_disk_access {
        allowed()
    } else {
        button("full-disk", "Open Settings…", false, p).on_press(|s: &mut Welcome| s.request_full_disk_access())
    };
    let accessibility: El = if s.accessibility {
        allowed()
    } else {
        button("accessibility", "Open Settings…", false, p).on_press(|s: &mut Welcome| s.request_accessibility())
    };
    let rows = group(
        vec![
            setting_row(
                "Open at login",
                "Genie is ready whenever your Mac is.",
                switch("login", s.launch_at_login, p).on_press(|s: &mut Welcome| s.set_launch_at_login(!s.launch_at_login)),
                p,
            ),
            setting_row(
                "Show in menu bar",
                "Hidden? Search “Welcome to Genie” to get back here.",
                switch("menubar", s.menubar, p).on_press(|s: &mut Welcome| s.set_menubar(!s.menubar)),
                p,
            ),
            setting_row(
                "Window management",
                match (s.windows, s.rectangle_running) {
                    (true, true) => "Rectangle is running and uses the same shortcuts — quit it to use Genie’s.",
                    _ => "Snap windows with ⌃⌥ + arrows, using Rectangle’s shortcuts.",
                },
                switch("windows", s.windows, p).on_press(|s: &mut Welcome| s.set_windows(!s.windows)),
                p,
            ),
            setting_row(
                "Accessibility",
                "Lets Genie paste clipboard history and move windows.",
                accessibility,
                p,
            ),
            setting_row(
                "Full Disk Access",
                "Optional. Also search Desktop, Documents, iCloud Drive and other drives.",
                full_disk,
                p,
            ),
        ],
        p,
    );
    let mut page = col()
        .w_full()
        .gap(22.0)
        .items_center()
        .child(el().h(12.0))
        .child(heading("Make it yours", "Change these any time here or in init.lua.", p))
        .child(rows);
    if let Some(error) = &s.error {
        page = page.child(status_line("⚠︎", error, Color::srgb(0xFF9F0A), p));
    }
    page
}

fn done(s: &Welcome, p: &Palette) -> El {
    let tip = |keys: Vec<String>, title: &str, detail: &str| {
        row()
            .w_full()
            .h(52.0)
            .px(16.0)
            .gap(14.0)
            .center_y()
            .child(row().w(112.0).child(keycaps(&keys, p)))
            .child(
                col()
                    .grow(1.0)
                    .gap(1.0)
                    .child(text(title.to_owned()).font(BODY_STRONG).color(p.ink))
                    .child(text(detail.to_owned()).font(SMALL).color(p.secondary).truncate()),
            )
    };
    let owned = |keys: &[&str]| keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    col()
        .w_full()
        .gap(22.0)
        .items_center()
        .child(el().h(12.0))
        .child(heading("You’re all set", "A few things worth knowing:", p))
        .child(group(
            vec![
                tip(caps(&s.hotkey), "Open Genie", "From anywhere, in any app"),
                tip(caps(&s.clip_hotkey), "Clipboard history", "Everything you copied — text, images, files"),
                tip(owned(&["g", "Space"]), "Search Google from Genie", "Type g and a space in Genie — gh, yt, w work too"),
                tip(owned(&["⇧", "⇧"]), "Quick Look", "Preview the selected file"),
                tip(owned(&["⌘", "↩"]), "Show in Finder", "Reveal the selected file or folder"),
            ],
            p,
        ))
}

/// Rows in one rounded card with hairlines between them, as System Settings groups its options.
fn group(rows: Vec<El>, p: &Palette) -> El {
    let count = rows.len();
    let mut card = col().w_full().radius(12.0).clip_rounded(12.0).fill(p.group).border(1.0, p.separator);
    for (i, r) in rows.into_iter().enumerate() {
        card = card.child(r);
        if i + 1 < count {
            card = card.child(el().h(1.0).w_full().fill(p.separator));
        }
    }
    card
}

fn setting_row(title: &str, detail: &str, control: El, p: &Palette) -> El {
    row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(BODY_STRONG).color(p.ink))
                .child(text(detail.to_owned()).font(SMALL).color(p.secondary).wrap()),
        )
        .child(control)
}

/// An AppKit-style switch that springs between off and on.
fn switch(key: &str, on: bool, p: &Palette) -> El {
    let knob = el()
        .key(format!("{key}-knob"))
        .size(18.0, 18.0)
        .radius(9.0)
        .fill(Color::WHITE)
        .absolute(if on { 18.0 } else { 2.0 }, 2.0)
        .motion(rune::tok::motion::SNAPPY);
    el().key(format!("{key}-switch"))
        .role("switch")
        .checked(on)
        .focusable(true)
        .size(38.0, 22.0)
        .radius(11.0)
        .fill(if on { p.accent } else { p.tertiary })
        .motion(rune::tok::motion::SNAPPY)
        .child(knob)
}

fn button(key: &str, label: &str, primary: bool, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(30.0)
        .px(16.0)
        .radius(8.0)
        .center()
        .fill(if primary { p.accent } else { p.separator })
        .hover_brightness(1.08)
        .press_scale(0.97)
        .child(text(label.to_owned()).font(BUTTON).color(if primary { Color::WHITE } else { p.ink }))
}

fn keycaps(keys: &[String], p: &Palette) -> El {
    let mut caps = row().gap(4.0).center_y();
    for key in keys {
        caps = caps.child(
            row()
                .h(26.0)
                .px(8.0)
                .center()
                .radius(6.0)
                .fill(p.separator)
                .border(1.0, p.separator)
                .child(text(key.clone()).font(CAP).color(p.ink)),
        );
    }
    caps
}

/// `"cmd+shift+space"` → `["⌘", "⇧", "Space"]`.
pub fn caps(accel: &str) -> Vec<String> {
    accel.parse::<Shortcut>().map(|s| s.keycaps()).unwrap_or_else(|_| vec![accel.to_owned()])
}

fn footer(s: &Welcome, p: &Palette) -> El {
    let mut dots = row().gap(7.0).center();
    for i in 0..STEPS {
        dots = dots.child(
            el().key(format!("dot-{i}"))
                .size(7.0, 7.0)
                .radius(3.5)
                .fill(if i == s.step { p.ink } else { p.tertiary })
                .motion(rune::tok::motion::SNAPPY),
        );
    }
    let back: El = if s.step > 0 {
        button("back", "Back", false, p).on_press(|s: &mut Welcome| s.back())
    } else {
        el().w(64.0)
    };
    let next_label = match s.step {
        0 => "Get Started",
        3 => "Start Using Genie",
        _ => "Continue",
    };
    row()
        .w_full()
        .px(28.0)
        .pb(24.0)
        .pt(12.0)
        .center_y()
        .child(row().w(150.0).child(back))
        .child(spacer())
        .child(dots)
        .child(spacer())
        .child(
            row()
                .w(150.0)
                .child(spacer())
                .child(button("next", next_label, true, p).on_press(|s: &mut Welcome, tx: &mut Tx| s.next(tx))),
        )
}
