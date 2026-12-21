//! The launcher panel, after Spotlight on macOS 26: a Liquid Glass search capsule with the results
//! on a second glass card below it, in SF Pro, following the system appearance and accent colour.

use genie_core::{Action, Icon, Item};
use std::borrow::Cow;

use rune::{
    Color, Cx, El, GrowthSpec, Key, KeyEvent, ScrollSpec, SurfaceFit, SystemMaterial, TextEdit, TextStyle, Tx, col, el, icon, row,
    text, text_input,
};

use crate::{Genie, golink_ui, symbols};

pub const WIDTH: f32 = 680.0;
/// Room around the glass for its shadow; transparent, so clicks there fall through.
pub const MARGIN: f32 = 20.0;
/// App icon size in points.
pub const ICON: f32 = 28.0;

/// Width of the clipboard preview pane (and of the image previews loaded for it).
pub const PREVIEW_W: f32 = 340.0;
/// The emoji grid: columns, rows shown at once (it scrolls with the selection), tile size.
pub const EMOJI_COLS: usize = 9;
const EMOJI_ROWS: usize = 5;
const EMOJI_TILE: (f32, f32) = (70.0, 62.0);
const EMOJI: TextStyle = TextStyle::new(34.0, 400.0);

/// Rows shown at once in the main list; longer lists scroll with the selection.
const LIST_ROWS: usize = 10;
/// Clipboard rows shown at once; the list scrolls with the selection.
const CLIP_ROWS: usize = 9;
const CLIP_ROW_H: f32 = 44.0;

const BAR_H: f32 = 56.0;
const ROW_H: f32 = 40.0;
const CARD_RADIUS: f32 = 22.0;
const ROW_RADIUS: f32 = 10.0;

// Apple's type ramp: a large regular query, body-sized rows, small semibold section headings.
const QUERY: TextStyle = TextStyle::new(22.0, 400.0);
const ROW_TITLE: TextStyle = TextStyle::new(14.0, 400.0);
const ROW_SUBTITLE: TextStyle = TextStyle::new(13.0, 400.0);
const SECTION: TextStyle = TextStyle::new(11.0, 600.0);
const CHIP: TextStyle = TextStyle::new(14.0, 500.0);

/// Semantic colours for text on glass, as AppKit's label colours.
#[derive(Clone, Copy)]
struct Palette {
    label: Color,
    secondary: Color,
    tertiary: Color,
    accent: Color,
    /// A frosted wash inside the glass, so text stays readable over busy or bright content
    /// (Liquid Glass alone shows what's behind it almost unchanged).
    backing: Color,
}

impl Palette {
    fn new(cx: &Cx<Genie>) -> Self {
        let dark = cx.system_dark();
        let ink = if dark { Color::WHITE } else { Color::srgb(0x000000) };
        let backing = if dark { Color::srgb(0x1C1C1E).alpha(0.55) } else { Color::srgb(0xF5F5F7).alpha(0.62) };
        Self { label: ink.alpha(0.9), secondary: ink.alpha(0.58), tertiary: ink.alpha(0.32), accent: cx.accent(), backing }
    }
}

pub fn view(s: &Genie, cx: &mut Cx<Genie>) -> El {
    let p = Palette::new(cx);
    if let Some(form) = &s.form {
        return col().w_full().padding(MARGIN).gap(10.0).child(form_bar(form, &p)).child(golink_form(form, &p));
    }
    // A click anywhere that isn't a row (a heading, the gaps, the card's edge) keeps the keyboard
    // in the search field, so arrows and typing still work.
    let mut root = col()
        .w_full()
        .padding(MARGIN)
        .gap(10.0)
        .on_press(|_: &mut Genie, tx: &mut Tx| tx.focus("query", false))
        .child(search_bar(s, &p));
    if s.in_emoji() {
        root = root.child(emoji_grid(s, &p));
    } else if s.in_clipboard() {
        root = root.child(clipboard(s, &p));
    } else if !s.results.is_empty() {
        root = root.child(results(s, &p));
    }
    root
}

fn search_bar(s: &Genie, p: &Palette) -> El {
    let placeholder = match &s.mode {
        Some(mode) => format!("Search {}", mode.name),
        None => "Genie".to_owned(),
    };
    let field = text_input(&s.query, QUERY.lh(28.0))
        .key("query")
        .label("Search")
        .single_line()
        .grow(1.0)
        // Fill the bar but no more: a long query scrolls under the caret, inside the bar.
        .shrink()
        .color(p.label)
        .placeholder(placeholder, p.tertiary)
        .on_edit(|s: &mut Genie| &mut s.query)
        .on_input_key(on_key)
        .on_input_change(|s: &mut Genie, _| s.query_changed())
        .on_submit(|s: &mut Genie, tx: &mut Tx| s.activate(tx));
    let mut bar = row()
        .key("bar")
        .w_full()
        .h(BAR_H)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .radius(BAR_H / 2.0)
        .system_material(SystemMaterial::Glass)
        .fill(p.backing)
        .shadow(8.0, 28.0, Color::srgb(0x000000).alpha(0.22))
        .window_drag()
        .child(icon(&symbols::SEARCH, 20.0).color(p.secondary));
    if let Some(mode) = &s.mode {
        bar = bar.child(mode_chip(&mode.name, p));
    }
    bar.child(field)
}

/// The search mode's name in an accent capsule, before the query: "Google │ rune ui".
fn mode_chip(name: &str, p: &Palette) -> El {
    row()
        .key("mode")
        .h(28.0)
        .px(12.0)
        .radius(14.0)
        .center_y()
        .fill(p.accent)
        .child(text(name.to_owned()).font(CHIP).color(Color::WHITE))
}

/// The glass card results sit on.
fn card(key: &str, p: &Palette) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .radius(CARD_RADIUS)
        .system_material(SystemMaterial::Glass)
        .fill(p.backing)
        .shadow(10.0, 32.0, Color::srgb(0x000000).alpha(0.22))
}

fn results(s: &Genie, p: &Palette) -> El {
    let mut card = card("results", p).padding(6.0);
    let n = s.results.len();
    if n > LIST_ROWS {
        // A long list (a folder, all go links): one heading, then a real scroll view that
        // trackpads scroll and arrow keys keep the selection inside of. Rows are built only
        // while on screen.
        let heading = &s.results[0].section;
        let palette = *p;
        card = card
            .child(row().h(28.0).px(12.0).center_y().child(text(heading.to_string()).font(SECTION).color(p.secondary)))
            .child(
                col().key("results-scroll").w_full().h(LIST_ROWS as f32 * ROW_H).scroll(ScrollSpec::default()).child(
                    col().w_full().growth(GrowthSpec::default()).virtual_rows(
                        n,
                        ROW_H,
                        |s: &Genie, i| s.results.get(i).map_or(Cow::Borrowed(""), |r| Cow::Borrowed(r.id.as_str())),
                        move |s: &Genie, i| match s.results.get(i) {
                            Some(item) => result_row(s, i, item, &palette),
                            None => el(),
                        },
                    ),
                ),
            );
        return with_hints(s, card, p);
    }
    let mut section = "";
    for (i, item) in s.results.iter().enumerate() {
        if item.section != section {
            section = &item.section;
            card = card.child(
                row().key(format!("section:{section}")).h(28.0).px(12.0).center_y().child(
                    text(section).font(SECTION).color(p.secondary),
                ),
            );
        }
        card = card.child(result_row(s, i, item, p));
    }
    with_hints(s, card, p)
}

/// The path explorer's and go links' key hints along the bottom of the results card.
fn with_hints(s: &Genie, mut card: El, p: &Palette) -> El {
    if s.in_history_search() && !s.results.is_empty() {
        card = card.child(hint_row(&[("↩", "Search Again"), ("⌘↑ ⌘↓", "Step Through History")], p));
    }
    if s.exploring() {
        card = card.child(hint_row(&[("↩", "Open"), ("⌘↩", "Show in Finder"), ("⇥", "Complete"), ("⇧⇥", "Up"), ("⇧⇧", "Quick Look")], p));
    }
    if s.in_golinks() {
        if let Some(status) = &s.status {
            card = card.child(row().h(30.0).px(10.0).center_y().child(text(status.clone()).font(ROW_SUBTITLE).color(p.secondary)));
        }
        let picked = s.results.get(s.picked);
        let creating = picked.is_some_and(|i| matches!(i.action, Action::CreateGoLink(_)));
        let team = picked.is_some_and(|i| i.section == "Tailscale");
        card = card.child(if creating {
            hint_row(&[("↩", "Create"), ("Esc", "Close")], p)
        } else if team {
            hint_row(&[("↩", "Open"), ("⌘↩", "Copy URL"), ("⇥", "Add arguments"), ("⌘E", "Edit on golink")], p)
        } else {
            hint_row(&[("↩", "Open"), ("⌘↩", "Copy URL"), ("⇥", "Add arguments"), ("⌘E", "Edit"), ("⌘⌫", "Delete")], p)
        });
    }
    card
}

fn result_row(s: &Genie, i: usize, item: &Item, p: &Palette) -> El {
    let on = i == s.picked;
    let (fg, fg2) = if on { (Color::WHITE, Color::WHITE.alpha(0.78)) } else { (p.label, p.secondary) };
    let mut r = row()
        .key(item.id.clone())
        .h(ROW_H)
        .px(8.0)
        .gap(10.0)
        .radius(ROW_RADIUS)
        .center_y()
        .fill(if on { p.accent } else { Color::TRANSPARENT })
        .child(row_icon(s, &item.icon))
        .child(text(&item.title).font(ROW_TITLE).color(fg).truncate())
        .on_press(move |s: &mut Genie, tx: &mut Tx| {
            s.picked = i;
            s.activate(tx);
        });
    if !item.subtitle.is_empty() {
        r = r.child(text(&item.subtitle).font(ROW_SUBTITLE).color(fg2).truncate().grow(1.0));
    }
    r
}

// ── Go link form ─────────────────────────────────────────────────────────────────────────────

fn form_bar(form: &crate::golink_ui::GoForm, p: &Palette) -> El {
    let title = match &form.editing {
        Some(name) => format!("Edit go/{name}"),
        None => "New Go Link".to_owned(),
    };
    row()
        .key("bar")
        .w_full()
        .h(BAR_H)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .radius(BAR_H / 2.0)
        .system_material(SystemMaterial::Glass)
        .fill(p.backing)
        .shadow(8.0, 28.0, Color::srgb(0x000000).alpha(0.22))
        .window_drag()
        .child(icon(&symbols::LINK, 20.0).color(p.secondary))
        .child(mode_chip(&title, p))
}

/// Name, URL and notes, a live preview of what the link opens, and what ↩ will do.
fn golink_form(form: &crate::golink_ui::GoForm, p: &Palette) -> El {
    use crate::golink_ui::FIELDS;
    const LABEL_W: f32 = 64.0;
    let field = |i: usize, edit: &TextEdit, placeholder: &str| {
        text_input(edit, ROW_TITLE.lh(22.0))
            .key(FIELDS[i])
            .label(FIELDS[i])
            .single_line()
            .grow(1.0)
            // A long URL scrolls under the caret instead of running past the card.
            .shrink()
            .color(p.label)
            .placeholder(placeholder.to_owned(), p.tertiary)
            .on_edit(move |s: &mut Genie| s.form_field(i))
            .on_input_change(|s: &mut Genie, _| {
                if let Some(form) = &mut s.form {
                    form.error = None;
                    form.confirm_replace = false;
                }
            })
            .on_input_key(move |s: &mut Genie, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                Key::Tab => {
                    let next = if ev.mods.shift { (i + FIELDS.len() - 1) % FIELDS.len() } else { (i + 1) % FIELDS.len() };
                    tx.focus(FIELDS[next], true);
                    true
                }
                Key::Escape => {
                    s.cancel_form(tx);
                    true
                }
                _ => false,
            })
            .on_submit(|s: &mut Genie, tx: &mut Tx| s.save_form(tx))
    };
    let line = |label: &str, prefix: Option<&str>, input: El| {
        let mut r = row()
            .w_full()
            .h(40.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .child(text(label.to_owned()).font(ROW_SUBTITLE).color(p.secondary).w(LABEL_W));
        if let Some(prefix) = prefix {
            r = r.child(text(prefix.to_owned()).font(ROW_TITLE).color(p.tertiary));
        }
        r.child(input)
    };
    let mut card = card("golink-form", p)
        .padding(8.0)
        .child(line("Name", Some("go/"), field(0, &form.name, "prs")))
        .child(line("URL", None, field(1, &form.url, "https://github.com/pulls?q=review-requested:{path:@me}")))
        .child(line("Notes", None, field(2, &form.notes, "Optional")));
    let preview = form.preview();
    if !preview.is_empty() {
        let mut lines = col().w_full().px(12.0).py(8.0).gap(4.0);
        for (from, to) in preview {
            lines = lines.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(text(from).font(ROW_SUBTITLE).color(p.label))
                    .child(text("→").font(ROW_SUBTITLE).color(p.tertiary))
                    .child(text(to).font(ROW_SUBTITLE).color(p.secondary).truncate_middle().w(0.0).grow(1.0)),
            );
        }
        card = card.child(el().h(1.0).w_full().fill(p.tertiary.alpha(0.35))).child(lines);
    }
    if let Some(error) = &form.error {
        card = card.child(
            row().w_full().px(12.0).py(6.0).child(text(error.clone()).font(ROW_SUBTITLE).color(Color::srgb(0xFF9F0A)).wrap()),
        );
    }
    card.child(hint_row(
        &[("↩", if form.confirm_replace { "Replace" } else { "Save" }), ("⇥", "Next field"), ("Esc", "Cancel"), ("{path}", "rest of go/name/…"), ("{1}", "first part")],
        p,
    ))
}

// ── Emoji ────────────────────────────────────────────────────────────────────────────────────

/// Emoji in a grid, the picked one's name and shortcodes below.
fn emoji_grid(s: &Genie, p: &Palette) -> El {
    if s.emojis.is_empty() {
        return card("emoji", p).h(120.0).center().child(text("No emoji found").font(ROW_TITLE).color(p.secondary));
    }
    let n = s.emojis.len();
    let rows = n.div_ceil(EMOJI_COLS);
    // A real scroll view of grid lines (trackpad, momentum), built only while on screen; arrow
    // keys keep the selection inside it.
    let palette = *p;
    let grid = col()
        .key("emoji-grid")
        .w_full()
        .h(EMOJI_ROWS.min(rows) as f32 * (EMOJI_TILE.1 + 2.0) + 12.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().padding(6.0).growth(GrowthSpec::default()).virtual_rows(
            rows,
            EMOJI_TILE.1 + 2.0,
            |_: &Genie, r| Cow::Owned(emoji_row_key(r)),
            move |s: &Genie, r| emoji_line(s, r, &palette),
        ));
    let picked = &s.emojis[s.picked.min(n - 1)];
    let shortcode = picked.aliases.first().map(|a| format!(":{a}:")).unwrap_or_default();
    let mut words = picked.tags.join(", ");
    if words.is_empty() {
        words = picked.category.to_owned();
    }
    let detail = row()
        .key("emoji-detail")
        .w_full()
        .h(44.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .child(text(picked.glyph.clone()).font(TextStyle::new(24.0, 400.0)))
        .child(text(picked.name.to_owned()).font(ROW_TITLE).color(p.label))
        .child(text(shortcode).font(ROW_SUBTITLE).color(p.secondary))
        .child(text(words).font(ROW_SUBTITLE).color(p.tertiary).truncate().w(0.0).grow(1.0));
    card("emoji", p)
        .child(grid)
        .child(el().h(1.0).w_full().fill(p.tertiary.alpha(0.35)))
        .child(detail)
        .child(hint_row(&[("↩", "Paste"), ("⌘↩", "Copy"), ("⌥↩", "Paste :shortcode:"), ("←↑↓→", "Move")], p))
}

pub fn emoji_row_key(row: usize) -> String {
    format!("erow{row}")
}

fn emoji_line(s: &Genie, r: usize, p: &Palette) -> El {
    let n = s.emojis.len();
    let mut line = row().key(emoji_row_key(r)).w_full().pb(2.0).gap(2.0);
    for i in (r * EMOJI_COLS)..((r + 1) * EMOJI_COLS).min(n) {
        let on = i == s.picked;
        line = line.child(
            row()
                .key(format!("e{i}"))
                .size(EMOJI_TILE.0, EMOJI_TILE.1)
                .center()
                .radius(12.0)
                .fill(if on { p.accent } else { Color::TRANSPARENT })
                .hover_fill(if on { p.accent } else { p.tertiary.alpha(0.18) })
                .child(text(s.emojis[i].glyph.clone()).font(EMOJI))
                .on_press(move |s: &mut Genie, tx: &mut Tx| {
                    s.picked = i;
                    s.activate(tx);
                }),
        );
    }
    line
}

// ── Clipboard ────────────────────────────────────────────────────────────────────────────────

/// Clipboard history: the entries on the left, the picked one's preview on the right.
fn clipboard(s: &Genie, p: &Palette) -> El {
    if s.results.is_empty() {
        let message = if s.query.text.trim().is_empty() { "Nothing copied yet" } else { "No matches" };
        return card("clipboard", p).h(120.0).center().child(text(message).font(ROW_TITLE).color(p.secondary));
    }
    // A real scroll view (trackpad, momentum); arrow keys keep the selection inside it.
    let n = s.results.len();
    let height = (CLIP_ROWS.min(n) as f32 * (CLIP_ROW_H + 1.0) + 12.0).max(220.0);
    let palette = *p;
    let list = col().key("clips").w(WIDTH - PREVIEW_W - 1.0).h(height).scroll(ScrollSpec::default()).child(
        col().w_full().padding(6.0).growth(GrowthSpec::default()).virtual_rows(
            n,
            CLIP_ROW_H + 1.0,
            |s: &Genie, i| s.results.get(i).map_or(Cow::Borrowed(""), |r| Cow::Borrowed(r.id.as_str())),
            move |s: &Genie, i| match s.results.get(i) {
                Some(item) => col().w_full().pb(1.0).child(clip_row(s, i, item, &palette)),
                None => el(),
            },
        ),
    );
    card("clipboard", p)
        .child(
            row()
                .w_full()
                .h(height)
                .child(list)
                .child(el().w(1.0).h_full().fill(p.tertiary.alpha(0.35)))
                .child(preview(s, height, p)),
        )
        .child(hints(p))
}

fn clip_row(s: &Genie, i: usize, item: &Item, p: &Palette) -> El {
    let on = i == s.picked;
    let (fg, fg2) = if on { (Color::WHITE, Color::WHITE.alpha(0.78)) } else { (p.label, p.secondary) };
    row()
        .key(item.id.clone())
        .w_full()
        .h(CLIP_ROW_H)
        .px(8.0)
        .gap(10.0)
        .radius(ROW_RADIUS)
        .center_y()
        .fill(if on { p.accent } else { Color::TRANSPARENT })
        .child(row_icon(s, &item.icon))
        .child(
            // Zero basis + grow: the column takes the row's remaining width, so long titles
            // end in "…" instead of running into the preview.
            col()
                .w(0.0)
                .grow(1.0)
                .gap(1.0)
                .child(text(&item.title).font(ROW_TITLE).color(fg).truncate())
                .child(text(&item.subtitle).font(TextStyle::new(11.5, 400.0)).color(fg2).truncate()),
        )
        .on_press(move |s: &mut Genie, tx: &mut Tx| {
            s.picked = i;
            s.activate(tx);
        })
}

/// The picked entry in full: the image, or the text as it will paste.
fn preview(s: &Genie, height: f32, p: &Palette) -> El {
    const PAD: f32 = 16.0;
    // What's left for the image or text once the two detail lines are placed.
    let (body_w, body_h) = (PREVIEW_W - 2.0 * PAD, height - 2.0 * PAD - 52.0);
    let pane = col().key("preview").w(PREVIEW_W).h_full().padding(PAD).gap(12.0);
    let Some(clip) = s.picked_clip() else { return pane };
    let body: El = match (&clip.image, clip.kind) {
        (Some(path), _) => match s.previews.get(path).filter(|i| i.size().is_some()) {
            Some(img) => row().size(body_w, body_h).center().child(
                el().size(body_w, body_h).radius(8.0).clip_rounded(8.0).pixels_fit(img.pixels(), SurfaceFit::Fit),
            ),
            None => el().size(body_w, body_h),
        },
        (None, genie_core::clipboard::ClipKind::Files) => {
            let mut files = col().w_full().grow(1.0).gap(6.0);
            for path in clip.content().lines().take(12) {
                files = files.child(text(path.to_owned()).font(ROW_SUBTITLE).color(p.label).truncate_middle());
            }
            files
        }
        _ => {
            let shown: String = clip.content().chars().take(2_000).collect();
            let lines = ((body_h / 18.0) as usize).max(1);
            text(shown).font(TextStyle::new(12.5, 400.0).lh(18.0)).color(p.label).wrap().max_lines(lines).w(body_w).h(body_h)
        }
    };
    let detail = match (clip.kind, clip.size) {
        (genie_core::clipboard::ClipKind::Image, Some((w, h))) => format!("{w} × {h} pixels"),
        (genie_core::clipboard::ClipKind::Files, _) => {
            let n = clip.content().lines().count();
            if n == 1 { "1 file".into() } else { format!("{n} files") }
        }
        _ => {
            let chars = clip.content().chars().count();
            let lines = clip.content().lines().count();
            if lines > 1 { format!("{chars} characters · {lines} lines") } else { format!("{chars} characters") }
        }
    };
    pane.child(body).child(
        col()
            .gap(2.0)
            .child(text(detail).font(TextStyle::new(11.5, 500.0)).color(p.secondary))
            .child(text(s.results[s.picked].subtitle.clone()).font(TextStyle::new(11.5, 400.0)).color(p.tertiary)),
    )
}

/// Keys that work in the clipboard, along the bottom of the card.
fn hints(p: &Palette) -> El {
    hint_row(&[("↩", "Paste"), ("⌘↩", "Copy"), ("⇧⇧", "Quick Look"), ("⌘⌫", "Delete")], p)
}

fn hint_row(hints: &[(&str, &str)], p: &Palette) -> El {
    let mut bar = row().key("hints").w_full().h(30.0).px(10.0).gap(18.0).center_y();
    for (keys, what) in hints {
        bar = bar.child(
            row()
                .gap(5.0)
                .center_y()
                .child(text((*keys).to_owned()).font(TextStyle::new(11.5, 600.0)).color(p.secondary))
                .child(text((*what).to_owned()).font(TextStyle::new(11.5, 400.0)).color(p.tertiary)),
        );
    }
    bar
}

fn row_icon(s: &Genie, icon_kind: &Icon) -> El {
    match icon_kind {
        Icon::File(path) | Icon::Image(path) => match s.icons.get(path) {
            Some(img) if img.size().is_some() => el().size(ICON, ICON).pixels_fit(img.pixels(), SurfaceFit::Fit),
            // Still loading: an empty slot keeps rows aligned without flashing a placeholder.
            _ => el().size(ICON, ICON),
        },
        Icon::Symbol(name) => symbol_tile(name),
        Icon::None => el().size(ICON, ICON),
    }
}

/// A white symbol on a coloured rounded square, as System Settings draws its panes.
fn symbol_tile(name: &str) -> El {
    // Apple's system colours, as System Settings tints its panes.
    let (art, tint) = match name {
        "globe" => (&symbols::GLOBE, 0x0A84FF),
        "link" => (&symbols::LINK, 0x0A84FF),
        "gear" => (&symbols::GEAR, 0x8E8E93),
        "welcome" => (&symbols::WAVE, 0xFF9F0A),
        "reload" => (&symbols::RELOAD, 0x30D158),
        "quit" => (&symbols::QUIT, 0x8E8E93),
        "lock" => (&symbols::LOCK, 0x5E5CE6),
        "display" => (&symbols::DISPLAY, 0x64D2FF),
        "moon" => (&symbols::MOON, 0x5E5CE6),
        "restart" => (&symbols::RESTART, 0xFF9F0A),
        "power" => (&symbols::POWER, 0xFF453A),
        "logout" => (&symbols::LOGOUT, 0x8E8E93),
        "warning" => (&symbols::WARNING, 0xFF9F0A),
        "calc" => (&symbols::CALC, 0xFF9F0A),
        "clipboard" => (&symbols::CLIPBOARD, 0x30B0C7),
        "window" => (&symbols::WINDOW, 0x5E5CE6),
        "plus" => (&symbols::PLUS, 0x30D158),
        "trash" => (&symbols::TRASH, 0x8E8E93),
        "text" => (&symbols::TEXT, 0x8E8E93),
        "history" => (&symbols::HISTORY, 0x8E8E93),
        _ => (&symbols::DOT, 0x8E8E93),
    };
    // Inset like a macOS icon: the tile sits inside the 28-point slot.
    el().size(ICON, ICON).center().child(
        el().size(24.0, 24.0)
            .radius(6.0)
            .fill(Color::srgb(tint))
            .center()
            .child(icon(art, 15.0).color(Color::WHITE)),
    )
}

/// Scroll just enough to show the picked row (the list doesn't move while it's in view).
fn reveal_picked(s: &Genie, tx: &mut Tx) {
    if let Some(item) = s.results.get(s.picked) {
        let scope = if s.in_clipboard() { "clips" } else { "results-scroll" };
        tx.scroll_into_view_in(scope, item.id.clone());
    }
}

/// Keys that arrive while nothing has focus (a click on the panel's background took it from
/// the search field): give it back and handle the key as the field would.
pub fn unfocused_key(s: &mut Genie, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.form.is_some() {
        tx.focus(crate::golink_ui::FIELDS[0], false);
        return false;
    }
    tx.focus("query", false);
    match &ev.key {
        Key::Text(typed) if !ev.mods.cmd && !ev.mods.ctrl => {
            s.type_text(typed);
            true
        }
        Key::Enter => {
            s.activate(tx);
            true
        }
        _ => on_key(s, ev, tx),
    }
}

fn on_key(s: &mut Genie, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.other_key();
    let n = s.results.len();
    let clipboard = s.in_clipboard();
    // Query history: ⌘↑ / ⌘↓ step through it any time; a plain ↑ does in an empty search, and
    // keeps going while you're on a recalled query's first row.
    if !clipboard && s.form.is_none() {
        let plain = !(ev.mods.cmd || ev.mods.alt || ev.mods.ctrl || ev.mods.shift);
        match ev.key {
            Key::Up if ev.mods.cmd && s.step_history(true) => return true,
            Key::Down if ev.mods.cmd && s.step_history(false) => return true,
            Key::Up
                if plain
                    && s.picked == 0
                    && (s.recalling() || (s.mode.is_none() && s.query.text.is_empty()))
                    && s.step_history(true) =>
            {
                return true;
            }
            _ => {}
        }
    }
    if s.in_emoji() {
        // A grid: arrows move in four directions (so ← → don't move the text caret here).
        let cols = EMOJI_COLS;
        let picked = s.picked;
        let moved = |s: &mut Genie, to: usize, tx: &mut Tx| {
            s.picked = to;
            tx.scroll_into_view_in("emoji-grid", emoji_row_key(to / cols));
        };
        match ev.key {
            Key::Right if n > 0 => moved(s, (picked + 1).min(n - 1), tx),
            Key::Left => moved(s, picked.saturating_sub(1), tx),
            Key::Down if n > 0 => moved(s, (picked + cols).min(n - 1), tx),
            Key::Up => moved(s, picked.saturating_sub(cols), tx),
            Key::Enter if n > 0 => {
                let glyph = s.emojis[picked.min(n - 1)].glyph.clone();
                let shortcode = s.emojis[picked.min(n - 1)].aliases.first().map(|a| format!(":{a}:"));
                match (ev.mods.cmd, ev.mods.alt, shortcode) {
                    (true, _, _) => s.paste_text(&glyph, true, tx),
                    (false, true, Some(code)) => s.paste_text(&code, false, tx),
                    _ => s.paste_text(&glyph, false, tx),
                }
            }
            Key::Backspace if s.query.text.is_empty() => s.exit_mode(),
            Key::Escape => s.exit_mode(),
            _ => return false,
        }
        return true;
    }
    match ev.key {
        Key::Down if n > 0 => {
            s.picked = (s.picked + 1) % n;
            s.request_icons();
            reveal_picked(s, tx);
        }
        Key::Up if n > 0 => {
            s.picked = (s.picked + n - 1) % n;
            s.request_icons();
            reveal_picked(s, tx);
        }
        // Clipboard: ⌘↩ copies without pasting, ⌘⌫ forgets the entry, Esc closes.
        Key::Enter if ev.mods.cmd && clipboard => {
            if let Some(id) = s.picked_clip().map(|c| c.id) {
                s.paste_clip(id, true, tx);
            }
        }
        Key::Backspace if ev.mods.cmd && clipboard => s.delete_picked_clip(),
        // Go links: ⇥ adds arguments, ⌘E edits, ⌘⌫ deletes (asks first), ⌘↩ copies the URL.
        Key::Tab if s.in_golinks() => s.complete_golink(),
        Key::Command('e') if s.in_golinks() => s.edit_picked_golink(tx),
        Key::Backspace if ev.mods.cmd && s.in_golinks() => s.delete_picked_golink(),
        Key::Enter if ev.mods.cmd && s.in_golinks() => {
            if let Some(Action::OpenUrl(url)) = s.results.get(s.picked).map(|i| i.action.clone()) {
                // A server's link: its final URL if the server answered, else the go/ URL
                // (which redirects there anyway).
                let url = match &s.golink_preview {
                    Some(golink_ui::Preview { url: asked, target: Some(target) }) if *asked == url => target.clone(),
                    _ => url,
                };
                s.paste_text(&url, true, tx);
            }
        }
        // Path explorer: ⇥ completes the picked entry, ⇧⇥ goes up a folder.
        Key::Tab if s.exploring() && ev.mods.shift => s.path_up(),
        Key::Tab if s.exploring() => s.complete_path(),
        Key::Escape if clipboard => s.hide(tx),
        // In a search mode, Backspace on an empty query and Esc leave the mode first.
        Key::Backspace if s.mode.is_some() && s.query.text.is_empty() => s.exit_mode(),
        Key::Escape if s.mode.is_some() => s.exit_mode(),
        Key::Escape => s.hide(tx),
        Key::Enter if ev.mods.cmd => s.reveal(tx),
        Key::Command(c @ '1'..='9') => {
            let i = c as usize - '1' as usize;
            if i < n {
                s.picked = i;
                s.activate(tx);
            }
        }
        _ => return false,
    }
    true
}
