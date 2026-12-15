//! Path explorer: a query that starts with `/` or `~` browses the file system, like a shell's
//! tab completion. `~/Desk` lists `~/` filtered by "Desk" (fuzzy); `~/Desktop/` lists Desktop.
//! Folders come first; hidden entries only show when the name being typed starts with `.`.

use std::path::{Path, PathBuf};

use crate::{Action, Fuzzy, Icon, Item, Tier};

/// Most entries listed for one folder.
const LIMIT: usize = 500;

/// Whether `text` is a path to explore rather than a search.
pub fn is_path_query(text: &str) -> bool {
    text.starts_with('/') || text == "~" || text.starts_with("~/")
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    path: PathBuf,
    /// A folder to browse into. Apps are folders on disk, but not here: they open.
    is_dir: bool,
    is_app: bool,
}

#[derive(Default)]
pub struct Explorer {
    /// The folder last listed, and its entries (listing a folder again per keystroke is wasteful).
    listed: Option<(PathBuf, Vec<Entry>)>,
    fuzzy: Fuzzy,
}

impl Explorer {
    /// Entries for `text`, the folder's own contents filtered by the name being typed.
    pub fn query(&mut self, text: &str) -> Vec<Item> {
        let (dir, partial) = split(text);
        let section = section_name(&dir);
        self.list(&dir);
        // Borrow the two fields apart: the listing to read, the matcher to score with.
        let entries: &[Entry] = self.listed.as_ref().map(|(_, e)| e.as_slice()).unwrap_or(&[]);
        let fuzzy = &mut self.fuzzy;
        let show_hidden = partial.starts_with('.');
        let mut hits: Vec<(u32, &Entry)> = if partial.is_empty() {
            entries.iter().filter(|e| show_hidden || !e.name.starts_with('.')).map(|e| (0, e)).collect()
        } else {
            let pattern = Fuzzy::pattern(partial);
            entries
                .iter()
                .filter(|e| show_hidden || !e.name.starts_with('.'))
                .filter_map(|e| fuzzy.score(&pattern, partial, &e.name).map(|s| (s, e)))
                .collect()
        };
        // Best match first; then folders before files; then by name.
        hits.sort_by(|a, b| {
            b.0.cmp(&a.0).then(b.1.is_dir.cmp(&a.1.is_dir)).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
        });
        hits.into_iter()
            .take(LIMIT)
            .map(|(score, e)| Item {
                id: format!("path:{}", e.path.display()),
                title: e.name.clone(),
                subtitle: if e.is_app {
                    "Application".into()
                } else if e.is_dir {
                    "Folder".into()
                } else {
                    describe(&e.path)
                },
                section: section.clone().into(),
                icon: Icon::File(e.path.clone()),
                action: Action::Open(e.path.clone()),
                tier: Tier::Intent,
                score,
            })
            .collect()
    }

    /// Make sure `listed` holds `dir`'s entries.
    fn list(&mut self, dir: &Path) {
        let fresh = !matches!(&self.listed, Some((listed, _)) if listed == dir);
        if fresh {
            let entries = std::fs::read_dir(dir)
                .map(|it| {
                    it.flatten()
                        .filter_map(|e| {
                            let name = e.file_name().to_string_lossy().into_owned();
                            // `Icon\r` is Finder's custom-folder-icon file.
                            (name != "Icon\r").then(|| {
                                let path = e.path();
                                // Follows symlinks, so a link to a folder lists as one.
                                let is_app = path.extension().is_some_and(|x| x == "app");
                                let is_dir = path.is_dir() && !is_app;
                                Entry { name, path, is_dir, is_app }
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.listed = Some((dir.to_owned(), entries));
        }
    }

    /// The launcher is about to show: list folders afresh.
    pub fn forget(&mut self) {
        self.listed = None;
    }
}

/// `~/Desktop/rep` → (`$HOME/Desktop`, `rep`); `/Applications/` → (`/Applications`, ``).
fn split(text: &str) -> (PathBuf, &str) {
    let (dir, partial) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => (text, ""), // just "~"
    };
    (expand(dir), partial)
}

fn expand(dir: &str) -> PathBuf {
    match dir.strip_prefix('~') {
        Some(rest) => home().join(rest.trim_start_matches('/')),
        None => PathBuf::from(dir),
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `$HOME/Desktop` → `~/Desktop`.
pub fn tilde(path: &Path) -> String {
    let home = home();
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn section_name(dir: &Path) -> String {
    let shown = tilde(dir);
    match shown.trim_end_matches('/') {
        "" => "/".into(),
        trimmed => trimmed.to_owned(),
    }
}

/// "12 KB" for a file.
fn describe(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else { return String::new() };
    let bytes = meta.len() as f64;
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut size = bytes;
    let mut unit = 0;
    while size >= 1000.0 && unit + 1 < UNITS.len() {
        size /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{} bytes", bytes as u64) } else { format!("{size:.1} {}", UNITS[unit]) }
}

/// What Tab puts in the query for `path`: its `~` form, with a trailing `/` for folders so the
/// next keystroke lists their contents.
pub fn completion(path: &Path) -> String {
    let mut text = tilde(path);
    let browsable = path.is_dir() && path.extension().is_none_or(|x| x != "app");
    if browsable && !text.ends_with('/') {
        text.push('/');
    }
    text
}

/// What ⇧Tab puts in the query: the folder above the one being listed.
pub fn parent(text: &str) -> Option<String> {
    let (dir, partial) = split(text);
    // "~/Desktop/rep" goes to "~/Desktop/" first, then up.
    if !partial.is_empty() {
        return Some(completion(&dir));
    }
    dir.parent().map(completion)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("genie-paths-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        for d in ["Desktop", "Documents", "Downloads", ".config"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("notes.md"), "hello").unwrap();
        std::fs::write(dir.join("Desktop/report.pdf"), vec![0u8; 2048]).unwrap();
        dir
    }

    #[test]
    fn recognises_paths() {
        assert!(is_path_query("/Applications"));
        assert!(is_path_query("~"));
        assert!(is_path_query("~/Desk"));
        assert!(!is_path_query("~foo"));
        assert!(!is_path_query("safari"));
    }

    #[test]
    fn lists_filters_and_orders() {
        let root = temp_tree("list");
        let mut ex = Explorer::default();
        let all: Vec<String> = ex.query(&format!("{}/", root.display())).into_iter().map(|i| i.title).collect();
        assert_eq!(all, ["Desktop", "Documents", "Downloads", "notes.md"], "folders first, hidden left out");
        let desk = ex.query(&format!("{}/Desk", root.display()));
        assert_eq!(desk[0].title, "Desktop");
        let hidden: Vec<String> = ex.query(&format!("{}/.c", root.display())).into_iter().map(|i| i.title).collect();
        assert_eq!(hidden, [".config"]);
        let inside = ex.query(&format!("{}/Desktop/", root.display()));
        assert_eq!(inside[0].title, "report.pdf");
        assert_eq!(inside[0].subtitle, "2.0 KB");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn completes_and_goes_up() {
        let root = temp_tree("up");
        let desktop = root.join("Desktop");
        assert_eq!(completion(&desktop), format!("{}/", desktop.display()));
        assert_eq!(parent(&format!("{}/Desktop/rep", root.display())), Some(format!("{}/", desktop.display())));
        assert_eq!(parent(&format!("{}/Desktop/", root.display())), Some(format!("{}/", root.display())));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn tilde_round_trips() {
        let home = home();
        assert_eq!(tilde(&home.join("Desktop")), "~/Desktop");
        assert_eq!(tilde(&home), "~");
        assert_eq!(split("~/Desktop/rep"), (home.join("Desktop/"), "rep"));
        assert_eq!(split("~"), (home.clone(), ""));
    }
}
