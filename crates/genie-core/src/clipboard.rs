//! Clipboard history: what was copied, when and from which app, in a local SQLite database.
//!
//! Text, images (kept as PNG files beside the database) and copied files. Copying the same thing
//! again moves it to the top instead of adding a duplicate. The whole history is kept in memory
//! too (text cut to a searchable prefix), so fuzzy search over 10,000 entries runs per keystroke.
//! Nothing ever leaves the Mac.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::config::ClipboardConfig;
use crate::{Action, Fuzzy, Icon, Item, Tier};

/// Characters of each entry the fuzzy matcher looks at (keeps search fast on huge clips).
const SEARCHABLE: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Text = 0,
    Image = 1,
    /// One or more copied files; `text` holds their paths, one per line.
    Files = 2,
}

impl ClipKind {
    fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Image,
            2 => Self::Files,
            _ => Self::Text,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: i64,
    pub kind: ClipKind,
    /// The text, or file paths (one per line); empty for images.
    pub text: String,
    /// The PNG file of an image clip.
    pub image: Option<PathBuf>,
    pub size: Option<(u32, u32)>,
    /// The app it was copied from.
    pub app_name: String,
    pub app_path: Option<PathBuf>,
    /// Seconds since the Unix epoch.
    pub copied_at: i64,
    hash: i64,
    searchable: String,
}

/// Something just copied, as the clipboard watcher read it.
#[derive(Clone, Debug, Default)]
pub struct NewClip {
    pub text: Option<String>,
    pub png: Option<Vec<u8>>,
    pub size: Option<(u32, u32)>,
    pub files: Vec<PathBuf>,
    pub app_name: String,
    pub app_path: Option<PathBuf>,
}

pub struct History {
    db: Connection,
    images: PathBuf,
    /// Newest first.
    clips: Vec<Clip>,
    max_items: usize,
    keep_secs: i64,
    fuzzy: Fuzzy,
}

impl History {
    /// Open (or create) the history in `dir`: `clipboard.db` and an `images/` folder.
    pub fn open(dir: &Path, config: &ClipboardConfig) -> Result<Self, String> {
        let images = dir.join("clipboard-images");
        std::fs::create_dir_all(&images).map_err(|e| format!("{}: {e}", images.display()))?;
        let path = dir.join("clipboard.db");
        let db = Connection::open(&path).map_err(|e| e.to_string())?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS clips (
               id INTEGER PRIMARY KEY,
               kind INTEGER NOT NULL,
               text TEXT NOT NULL,
               image TEXT,
               width INTEGER,
               height INTEGER,
               app_name TEXT NOT NULL,
               app_path TEXT,
               hash INTEGER NOT NULL UNIQUE,
               copied_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS clips_copied_at ON clips (copied_at);",
        )
        .map_err(|e| e.to_string())?;
        crate::owner_only(&path);
        let mut history = Self {
            db,
            images,
            clips: Vec::new(),
            max_items: config.max_items.max(1),
            keep_secs: config.keep_days as i64 * 86_400,
            fuzzy: Fuzzy::default(),
        };
        history.prune(now());
        history.load()?;
        Ok(history)
    }

    fn load(&mut self) -> Result<(), String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT id, kind, text, image, width, height, app_name, app_path, hash, copied_at
                 FROM clips ORDER BY copied_at DESC, id DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = statement
            .query_map([], |r| {
                let kind = ClipKind::from_i64(r.get(1)?);
                let text: String = r.get(2)?;
                let width: Option<u32> = r.get(4)?;
                let height: Option<u32> = r.get(5)?;
                let app_name: String = r.get(6)?;
                Ok(Clip {
                    id: r.get(0)?,
                    searchable: searchable(kind, &text, &app_name),
                    kind,
                    text,
                    image: r.get::<_, Option<String>>(3)?.map(PathBuf::from),
                    size: width.zip(height),
                    app_name,
                    app_path: r.get::<_, Option<String>>(7)?.map(PathBuf::from),
                    hash: r.get(8)?,
                    copied_at: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        self.clips = rows.filter_map(Result::ok).collect();
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    pub fn get(&self, id: i64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// Record a copy. Returns whether the history changed (false for empty copies).
    pub fn add(&mut self, new: NewClip) -> Result<bool, String> {
        self.add_at(new, now())
    }

    fn add_at(&mut self, new: NewClip, at: i64) -> Result<bool, String> {
        let (kind, text) = if !new.files.is_empty() {
            (ClipKind::Files, new.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
        } else if new.png.is_some() && new.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
            (ClipKind::Image, String::new())
        } else {
            match new.text {
                Some(text) if !text.trim().is_empty() => (ClipKind::Text, text),
                _ => return Ok(false),
            }
        };
        let hash = content_hash(kind, &text, new.png.as_deref());

        // Copied again: move it to the top.
        if let Some(index) = self.clips.iter().position(|c| c.hash == hash) {
            self.db.execute("UPDATE clips SET copied_at = ?1 WHERE hash = ?2", params![at, hash]).map_err(|e| e.to_string())?;
            let mut clip = self.clips.remove(index);
            clip.copied_at = at;
            self.clips.insert(0, clip);
            return Ok(true);
        }

        let image = match (&new.png, kind) {
            (Some(png), ClipKind::Image) => {
                let path = self.images.join(format!("{:016x}.png", hash as u64));
                std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
                Some(path)
            }
            _ => None,
        };
        let (width, height) = new.size.unzip();
        self.db
            .execute(
                "INSERT INTO clips (kind, text, image, width, height, app_name, app_path, hash, copied_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    kind as i64,
                    text,
                    image.as_ref().map(|p| p.display().to_string()),
                    width,
                    height,
                    new.app_name,
                    new.app_path.as_ref().map(|p| p.display().to_string()),
                    hash,
                    at
                ],
            )
            .map_err(|e| e.to_string())?;
        let id = self.db.last_insert_rowid();
        self.clips.insert(0, Clip {
            id,
            kind,
            searchable: searchable(kind, &text, &new.app_name),
            text,
            image,
            size: new.size,
            app_name: new.app_name,
            app_path: new.app_path,
            copied_at: at,
            hash,
        });
        let expired = self.clips.last().is_some_and(|oldest| oldest.copied_at < at - self.keep_secs);
        if self.clips.len() > self.max_items || expired {
            self.prune(at);
        }
        Ok(true)
    }

    /// Entries matching `query` (fuzzy, best first; ties newest first), or the newest entries
    /// for an empty query.
    pub fn search(&mut self, query: &str, limit: usize) -> Vec<Clip> {
        let query = query.trim();
        if query.is_empty() {
            return self.clips.iter().take(limit).cloned().collect();
        }
        let pattern = Fuzzy::pattern(query);
        let mut hits: Vec<(u32, usize)> = self
            .clips
            .iter()
            .enumerate()
            .filter_map(|(i, c)| self.fuzzy.score(&pattern, query, &c.searchable).map(|s| (s, i)))
            .collect();
        // Higher score first; among equals, the list's order (newest first) wins.
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        hits.into_iter().take(limit).map(|(_, i)| self.clips[i].clone()).collect()
    }

    pub fn delete(&mut self, id: i64) -> Result<(), String> {
        if let Some(index) = self.clips.iter().position(|c| c.id == id) {
            let clip = self.clips.remove(index);
            self.db.execute("DELETE FROM clips WHERE id = ?1", params![id]).map_err(|e| e.to_string())?;
            if let Some(image) = clip.image {
                remove_image(&image);
            }
        }
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.db.execute("DELETE FROM clips", []).map_err(|e| e.to_string())?;
        for clip in self.clips.drain(..) {
            if let Some(image) = clip.image {
                remove_image(&image);
            }
        }
        Ok(())
    }

    /// Drop entries past `max_items` and older than `keep_days`.
    fn prune(&mut self, at: i64) {
        let cutoff = at - self.keep_secs;
        let doomed: Vec<(i64, Option<String>)> = self
            .db
            .prepare(
                "SELECT id, image FROM clips WHERE copied_at < ?1
                 OR id NOT IN (SELECT id FROM clips ORDER BY copied_at DESC, id DESC LIMIT ?2)",
            )
            .and_then(|mut s| {
                s.query_map(params![cutoff, self.max_items as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
            })
            .unwrap_or_default();
        if doomed.is_empty() {
            return;
        }
        for (id, image) in &doomed {
            self.db.execute("DELETE FROM clips WHERE id = ?1", params![id]).ok();
            if let Some(image) = image {
                remove_image(Path::new(image));
            }
        }
        let ids: std::collections::HashSet<i64> = doomed.iter().map(|(id, _)| *id).collect();
        self.clips.retain(|c| !ids.contains(&c.id));
    }

    /// The newest stored clip, if it equals what's described (to skip re-adding Genie's own pastes).
    pub fn newest_hash(&self) -> Option<i64> {
        self.clips.first().map(|c| c.hash)
    }

    /// Look up a clip stored with this exact content.
    pub fn find_hash(&self, hash: i64) -> Option<i64> {
        self.db.query_row("SELECT id FROM clips WHERE hash = ?1", params![hash], |r| r.get(0)).optional().ok().flatten()
    }
}

fn searchable(kind: ClipKind, text: &str, app: &str) -> String {
    match kind {
        ClipKind::Image => format!("image {app}"),
        ClipKind::Files => text
            .lines()
            .map(|p| Path::new(p).file_name().map_or(p.to_owned(), |n| n.to_string_lossy().into_owned()))
            .collect::<Vec<_>>()
            .join(" "),
        ClipKind::Text => text.chars().take(SEARCHABLE).map(|c| if c.is_whitespace() { ' ' } else { c }).collect(),
    }
}

fn content_hash(kind: ClipKind, text: &str, png: Option<&[u8]>) -> i64 {
    let mut hasher = DefaultHasher::new();
    (kind as u8).hash(&mut hasher);
    text.hash(&mut hasher);
    if kind == ClipKind::Image {
        png.hash(&mut hasher);
    }
    hasher.finish() as i64
}

/// A smaller copy of an image clip, for showing it: a screenshot decodes to tens of MB, and
/// the memory a decode used stays with the process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scaled {
    /// A row's icon (28 points).
    Thumbnail,
    /// The preview pane (up to 400 points).
    Preview,
}

impl Scaled {
    /// Longest side in pixels (2× the points it draws at).
    pub fn max_px(self) -> u32 {
        match self {
            Self::Thumbnail => 64,
            Self::Preview => 800,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumb.png",
            Self::Preview => "preview.png",
        }
    }
}

/// Where `image`'s scaled copy goes (`abc.png` → `abc.thumb.png`), or `image` itself when it's
/// small enough already.
pub fn scaled_path(image: &Path, size: Scaled) -> PathBuf {
    match png_size(image) {
        Some((w, h)) if w.max(h) <= size.max_px() => image.to_owned(),
        _ => image.with_extension(size.suffix()),
    }
}

/// The scaled copy of `image`, made now if it's missing. Blocking: macOS's `sips` scales it in
/// its own process, so the full-size pixels never live in Genie's memory.
pub fn ensure_scaled(image: &Path, size: Scaled) -> Option<PathBuf> {
    let scaled = scaled_path(image, size);
    if scaled.exists() {
        return Some(scaled);
    }
    let made = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", &size.max_px().to_string()])
        .arg(image)
        .arg("--out")
        .arg(&scaled)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    (made && scaled.exists()).then_some(scaled)
}

/// A PNG's width and height, from its header.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut header = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    Some((side(16), side(20)))
}

/// An image clip's file and its scaled copies.
fn remove_image(image: &Path) {
    std::fs::remove_file(image).ok();
    for size in [Scaled::Thumbnail, Scaled::Preview] {
        std::fs::remove_file(image.with_extension(size.suffix())).ok();
    }
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// "just now", "5m ago", "3h ago", "2d ago".
pub fn ago(copied_at: i64, at: i64) -> String {
    let secs = (at - copied_at).max(0);
    match secs {
        0..60 => "just now".into(),
        60..3_600 => format!("{}m ago", secs / 60),
        3_600..86_400 => format!("{}h ago", secs / 3_600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

impl Clip {
    /// One line for the results list.
    pub fn title(&self) -> String {
        match self.kind {
            ClipKind::Image => match self.size {
                Some((w, h)) => format!("Image  {w}×{h}"),
                None => "Image".into(),
            },
            ClipKind::Files => {
                let names: Vec<String> = self
                    .text
                    .lines()
                    .map(|p| Path::new(p).file_name().map_or(p.to_owned(), |n| n.to_string_lossy().into_owned()))
                    .collect();
                match names.len() {
                    1 => names[0].clone(),
                    n => format!("{} and {} more", names[0], n - 1),
                }
            }
            ClipKind::Text => {
                let line = self.text.trim().lines().next().unwrap_or("").trim();
                let mut title: String = line.chars().take(120).collect();
                if line.chars().count() > 120 || self.text.trim().lines().nth(1).is_some() {
                    title.push('…');
                }
                title
            }
        }
    }

    pub fn item(&self, at: i64) -> Item {
        let mut subtitle = ago(self.copied_at, at);
        if !self.app_name.is_empty() {
            subtitle = format!("{} · {subtitle}", self.app_name);
        }
        let icon = match (&self.image, &self.app_path, self.kind) {
            (Some(image), _, _) => Icon::Image(image.clone()),
            (_, _, ClipKind::Files) => {
                Icon::File(PathBuf::from(self.text.lines().next().unwrap_or_default()))
            }
            (_, Some(app), _) => Icon::File(app.clone()),
            _ => Icon::Symbol("text"),
        };
        Item {
            id: format!("clip:{}", self.id),
            title: self.title(),
            subtitle,
            section: "Clipboard".into(),
            icon,
            action: Action::PasteClip(self.id),
            tier: Tier::Match,
            score: 0,
        }
    }

    /// The text to preview or paste (file paths for files).
    pub fn content(&self) -> &str {
        &self.text
    }
}

impl History {
    /// The hash a fresh copy of `new` would get, to recognise Genie's own pastes.
    pub fn hash_of(new: &NewClip) -> Option<i64> {
        if !new.files.is_empty() {
            let text = new.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
            Some(content_hash(ClipKind::Files, &text, None))
        } else if new.png.is_some() && new.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
            Some(content_hash(ClipKind::Image, "", new.png.as_deref()))
        } else {
            new.text.as_deref().filter(|t| !t.trim().is_empty()).map(|t| content_hash(ClipKind::Text, t, None))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(max_items: usize, keep_days: u32) -> (History, PathBuf) {
        let dir = std::env::temp_dir().join(format!("genie-clip-{}-{}", std::process::id(), rand_suffix()));
        let config = ClipboardConfig { max_items, keep_days, ..ClipboardConfig::default() };
        (History::open(&dir, &config).unwrap(), dir)
    }

    /// Unique per test: tests run in parallel, and the clock can read the same for two of them.
    fn rand_suffix() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    fn text(t: &str) -> NewClip {
        NewClip { text: Some(t.into()), app_name: "Notes".into(), ..NewClip::default() }
    }

    #[test]
    fn adds_dedups_and_orders_newest_first() {
        let (mut h, dir) = history(100, 60);
        h.add_at(text("first"), 100).unwrap();
        h.add_at(text("second"), 200).unwrap();
        h.add_at(text("first"), 300).unwrap();
        let titles: Vec<String> = h.search("", 10).iter().map(Clip::title).collect();
        assert_eq!(titles, ["first", "second"]);
        assert!(!h.add_at(text("   "), 400).unwrap(), "blank copies are ignored");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn fuzzy_search_and_persistence() {
        let (mut h, dir) = history(100, 60);
        let t = now();
        h.add_at(text("SELECT * FROM users WHERE id = 42"), t - 30).unwrap();
        h.add_at(text("https://github.com/hansbala/genie"), t - 20).unwrap();
        h.add_at(text("buy oat milk"), t - 10).unwrap();
        assert_eq!(h.search("ghgenie", 5).first().map(Clip::title).as_deref(), Some("https://github.com/hansbala/genie"));
        assert_eq!(h.search("select users", 5).len(), 1);
        drop(h);
        let reopened = History::open(&dir, &ClipboardConfig::default()).unwrap();
        assert_eq!(reopened.len(), 3);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn images_get_small_copies_made_outside_genie_and_removed_with_them() {
        let dir = std::env::temp_dir().join(format!("genie-scaled-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.png");
        // A 300×200 PNG, made by sips from the app icon.
        std::fs::write(dir.join("icon.png"), include_bytes!("../../../assets/icon-1024.png")).unwrap();
        let ok = std::process::Command::new("/usr/bin/sips")
            .args(["-z", "200", "300"]).arg(dir.join("icon.png")).arg("--out").arg(&big)
            .stdout(std::process::Stdio::null()).status().unwrap().success();
        assert!(ok);
        assert_eq!(png_size(&big), Some((300, 200)));
        let thumb = ensure_scaled(&big, Scaled::Thumbnail).unwrap();
        assert_eq!(thumb, dir.join("big.thumb.png"));
        assert_eq!(png_size(&thumb).map(|(w, _)| w), Some(64));
        // Small enough already: the image itself.
        assert_eq!(ensure_scaled(&big, Scaled::Preview), Some(big.clone()));
        remove_image(&big);
        assert!(!big.exists() && !thumb.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn images_and_files() {
        let (mut h, dir) = history(100, 60);
        let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
        h.add_at(NewClip { png: Some(png.clone()), size: Some((640, 480)), app_name: "Preview".into(), ..NewClip::default() }, 100).unwrap();
        h.add_at(NewClip { files: vec!["/tmp/a.txt".into(), "/tmp/b.txt".into()], ..NewClip::default() }, 200).unwrap();
        let clips = h.search("", 10);
        assert_eq!(clips[0].title(), "a.txt and 1 more");
        assert_eq!(clips[1].title(), "Image  640×480");
        let image = clips[1].image.clone().unwrap();
        assert_eq!(std::fs::read(&image).unwrap(), png);
        h.delete(clips[1].id).unwrap();
        assert!(!image.exists(), "deleting an image clip removes its file");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn prunes_by_count_and_age() {
        let (mut h, dir) = history(3, 1);
        for i in 0..5 {
            h.add_at(text(&format!("clip {i}")), 1_000 + i).unwrap();
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.search("", 1)[0].title(), "clip 4");
        h.add_at(text("much later"), 1_000 + 2 * 86_400).unwrap();
        assert_eq!(h.len(), 1, "a day-old limit drops everything older");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn formats_age() {
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(0, 300), "5m ago");
        assert_eq!(ago(0, 3 * 3_600), "3h ago");
        assert_eq!(ago(0, 2 * 86_400), "2d ago");
    }
}
