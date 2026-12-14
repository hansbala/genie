//! "Drag Genie into the list": a small floating card shown while a System Settings privacy list
//! is open (Full Disk Access), as Raycast and BetterDisplay do. macOS lists an app there only once
//! it's added, and dragging the app in is the quickest way.
//!
//! The card floats above other windows without taking focus, and closes by itself once the
//! access is granted (the welcome window watches for it).

use std::path::PathBuf;

use rune::{
    Align, AppHandle, Color, Cursor, Cx, DisplayTarget, DragItem, El, Image, ImageCache, OverlayPlacement,
    ScreenEdge, SurfaceFit, SystemMaterial, TextStyle, Tx, Waker, col, el, row, spacer, text,
};

pub const SIZE: (f32, f32) = (460.0, 128.0);
/// Room around the card for its shadow.
const MARGIN: f32 = 16.0;

static ICON_PNG: &[u8] = include_bytes!("../../../assets/icon-1024.png");

pub struct Helper {
    app: PathBuf,
    icon: Option<Image>,
    cache: Option<ImageCache>,
    dragging: bool,
    me: AppHandle<Helper>,
}

impl Helper {
    pub fn new(me: AppHandle<Helper>) -> Self {
        Self { app: app_bundle(), icon: None, cache: None, dragging: false, me }
    }

    pub fn connect(&mut self, waker: Waker) {
        if self.cache.is_none() {
            let cache = ImageCache::new(waker);
            self.icon = Some(cache.load_scaled(ICON_PNG, 56.0, 2.0));
            self.cache = Some(cache);
        }
    }

    /// Float the card near the bottom of the screen, below where System Settings opens.
    pub fn show(&mut self) {
        self.me.place(DisplayTarget::Primary, OverlayPlacement::Edge {
            edge: ScreenEdge::Bottom,
            margin: 96.0,
            align: Align::Center,
            inset: 0.0,
        });
        self.me.open();
    }

    pub fn hide(&self) {
        self.me.close();
    }
}

/// This running copy's `Genie.app` (what to drag), or the usual install location.
fn app_bundle() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/Applications/Genie.app"))
}

/// Headless snapshots.
pub fn scene(h: &mut Helper) {
    h.connect(std::sync::Arc::new(|| {}));
    if let Some(icon) = &h.icon {
        icon.wait().ok();
    }
}

pub fn view(s: &Helper, cx: &mut Cx<Helper>) -> El {
    let ink = if cx.system_dark() { Color::WHITE } else { Color::srgb(0x000000) };
    let icon = match s.icon.as_ref().filter(|i| i.size().is_some()) {
        Some(img) => el().size(56.0, 56.0).pixels_fit(img.pixels(), SurfaceFit::Fit),
        None => el().size(56.0, 56.0),
    };
    let grab = el()
        .key("drag-genie")
        .role("button")
        .label("Genie app — drag into the list")
        .size(64.0, 64.0)
        .center()
        .radius(14.0)
        .cursor(Cursor::Grab)
        .hover_fill(ink.alpha(0.06))
        .opacity(if s.dragging { 0.35 } else { 1.0 })
        .child(icon)
        .drag_out(|s: &Helper| Some(DragItem::new().file(&s.app)))
        .on_drag_start(|s: &mut Helper, _| s.dragging = true)
        .on_drag_end(|s: &mut Helper, _, _| s.dragging = false);
    let close = row()
        .key("close")
        .role("button")
        .label("Close")
        .size(22.0, 22.0)
        .radius(11.0)
        .center()
        .fill(ink.alpha(0.08))
        .hover_fill(ink.alpha(0.16))
        .child(text("✕").font(TextStyle::new(11.0, 600.0)).color(ink.alpha(0.6)))
        .on_press(|_: &mut Helper, tx: &mut Tx| tx.close_window());
    let card = row()
        .key("card")
        .w_full()
        .grow(1.0)
        .px(18.0)
        .gap(16.0)
        .center_y()
        .radius(22.0)
        .system_material(SystemMaterial::Glass)
        .child(grab)
        .child(
            col()
                .grow(1.0)
                .gap(3.0)
                .child(text("Drag Genie into the list").font(TextStyle::new(15.0, 600.0)).color(ink.alpha(0.9)))
                .child(
                    text("Then switch it on. This card closes once access is allowed.")
                        .font(TextStyle::new(12.0, 400.0))
                        .color(ink.alpha(0.6))
                        .wrap(),
                ),
        )
        .child(col().h_full().pt(14.0).child(close).child(spacer()));
    col().w_full().h_full().padding(MARGIN).child(card)
}
