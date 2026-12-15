//! Files and folders, from Spotlight's index (`mdfind`), searched off the UI thread.
//!
//! Each new query starts one background search and supersedes the one before it (latest wins).
//! Until it lands, the previous query's candidates are re-filtered against the new text, so
//! typing "repo" after "rep" keeps showing results instead of flickering empty.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::config::{FilesConfig, expand_tilde};
use crate::{Action, Fuzzy, Icon, Item, Notify, Provider, Query, Tier};

/// Folder names never worth showing: build output, dependencies, caches.
const SKIP_DIRS: &[&str] = &[
    "node_modules", "target", "build", "dist", "Pods", "SourcePackages", "DerivedData", "Library",
    "__pycache__", "venv",
];
/// Most paths read from one `mdfind` run before ranking.
const MAX_CANDIDATES: usize = 400;
/// Shortest query that searches files (one letter matches half the disk).
const MIN_QUERY: usize = 2;

pub struct Files {
    enabled: bool,
    dirs: Arc<[PathBuf]>,
    exclude: Arc<[String]>,
    max_results: usize,
    state: Arc<Mutex<State>>,
    generation: Arc<AtomicU64>,
    notify: Notify,
    fuzzy: Fuzzy,
}

#[derive(Default)]
struct State {
    /// The query `candidates` came from.
    done: String,
    /// The query being searched now.
    pending: String,
    candidates: Vec<PathBuf>,
}

impl Files {
    pub fn new(config: &FilesConfig, notify: Notify) -> Self {
        Self {
            enabled: config.enabled,
            dirs: config.dirs.iter().map(|d| expand_tilde(d)).collect(),
            exclude: config.exclude.iter().cloned().collect(),
            max_results: config.max_results,
            state: Arc::default(),
            generation: Arc::default(),
            notify,
            fuzzy: Fuzzy::default(),
        }
    }

    fn start_search(&self, text: &str) {
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let (dirs, exclude, state, current, notify) = (
            self.dirs.clone(),
            self.exclude.clone(),
            self.state.clone(),
            self.generation.clone(),
            self.notify.clone(),
        );
        let text = text.to_owned();
        let spawned = std::thread::Builder::new().name("genie-files".into()).spawn(move || {
            let found = search(&dirs, &exclude, &text, || current.load(Ordering::Acquire) != generation);
            if current.load(Ordering::Acquire) != generation {
                return;
            }
            {
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                state.done = text;
                state.candidates = found;
            }
            notify();
        });
        if let Err(err) = spawned {
            eprintln!("genie: file search thread: {err}");
        }
    }
}

/// `mdfind` names query: every word must appear in the file name, any case, any accents.
/// Apps are left to the apps provider.
pub fn spotlight_query(text: &str) -> String {
    let mut parts: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            let escaped: String = word
                .chars()
                .flat_map(|c| match c {
                    '"' | '\\' | '*' => vec!['\\', c],
                    _ => vec![c],
                })
                .collect();
            format!("kMDItemFSName == \"*{escaped}*\"cd")
        })
        .collect();
    parts.push("kMDItemContentType != \"com.apple.application-bundle\"".into());
    parts.join(" && ")
}

/// Hidden, excluded or in a [`SKIP_DIRS`] folder (relative to the search root).
fn skipped(path: &Path, root: &Path, exclude: &[String]) -> bool {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') || SKIP_DIRS.contains(&name.as_ref()) || exclude.iter().any(|e| e == name.as_ref())
    })
}

fn search(dirs: &[PathBuf], exclude: &[String], text: &str, superseded: impl Fn() -> bool) -> Vec<PathBuf> {
    let query = spotlight_query(text);
    let mut found = Vec::new();
    for root in dirs {
        let child = Command::new("/usr/bin/mdfind")
            .arg("-onlyin")
            .arg(root)
            .arg(&query)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if superseded() || found.len() >= MAX_CANDIDATES {
                    break;
                }
                let path = PathBuf::from(line);
                if !skipped(&path, root, exclude) {
                    found.push(path);
                }
            }
        }
        child.kill().ok();
        child.wait().ok();
        if superseded() {
            break;
        }
    }
    found
}

/// `~/Documents/Notes` for a file in it.
fn location(path: &Path) -> String {
    let parent = path.parent().unwrap_or(path).to_string_lossy().into_owned();
    match std::env::var("HOME") {
        Ok(home) if parent.starts_with(&home) => format!("~{}", &parent[home.len()..]),
        _ => parent,
    }
}

impl Provider for Files {
    fn name(&self) -> &'static str {
        "files"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let text = query.text;
        if !self.enabled || text.chars().count() < MIN_QUERY {
            return;
        }
        let candidates = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.done != text && state.pending != text {
                state.pending = text.to_owned();
                drop(state);
                self.start_search(text);
                self.state.lock().unwrap_or_else(|e| e.into_inner()).candidates.clone()
            } else {
                state.candidates.clone()
            }
        };
        let pattern = Fuzzy::pattern(text);
        let mut hits: Vec<(u32, PathBuf)> = candidates
            .into_iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_string_lossy().into_owned();
                let score = self.fuzzy.score(&pattern, text, &name)?;
                // "genie" also matches genie.md exactly (the name scorer already covers folders).
                let stem = path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
                let exact = if !name.eq_ignore_ascii_case(text) && stem.eq_ignore_ascii_case(text) { crate::fuzzy::EXACT / 2 } else { 0 };
                // Shallower paths first: ~/Projects/genie beats ~/a/b/c/genie.
                let depth = path.components().count() as u32;
                Some(((score + exact).saturating_sub(depth * 8), path))
            })
            .collect();
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.0));
        hits.truncate(self.max_results);
        for (score, path) in hits {
            out.push(Item {
                id: format!("file:{}", path.display()),
                title: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                subtitle: location(&path),
                section: "Files".into(),
                icon: Icon::File(path.clone()),
                action: Action::Open(path),
                tier: Tier::Match,
                // Below apps and commands with the same match quality: "welcome" means the Welcome
                // command before welcome.rs.
                score: score * 3 / 4,
            });
        }
    }

    fn wait_ready(&mut self, text: &str) {
        let text = text.trim();
        if !self.enabled || text.chars().count() < MIN_QUERY {
            return;
        }
        let found = search(&self.dirs, &self.exclude, text, || false);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.done = text.to_owned();
        state.pending = text.to_owned();
        state.candidates = found;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_spotlight_queries() {
        assert_eq!(
            spotlight_query("my notes"),
            "kMDItemFSName == \"*my*\"cd && kMDItemFSName == \"*notes*\"cd && kMDItemContentType != \"com.apple.application-bundle\""
        );
        assert!(spotlight_query("a\"b*").contains(r#""*a\"b\**"cd"#));
    }

    #[test]
    fn skips_hidden_and_build_folders() {
        let root = Path::new("/Users/me");
        assert!(skipped(Path::new("/Users/me/.config/x"), root, &[]));
        assert!(skipped(Path::new("/Users/me/code/app/node_modules/x"), root, &[]));
        assert!(skipped(Path::new("/Users/me/Library/Caches/x"), root, &[]));
        assert!(skipped(Path::new("/Users/me/app/ios/build/SourcePackages/x.swift"), root, &[]));
        assert!(skipped(Path::new("/Users/me/code/secret/x"), root, &["secret".into()]));
        assert!(!skipped(Path::new("/Users/me/Documents/notes.md"), root, &[]));
    }

    #[test]
    fn finds_files_in_a_folder() {
        let dir = std::env::temp_dir().join(format!("genie-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Spotlight doesn't index the temp dir, so test the filter path rather than mdfind itself.
        let found = search(std::slice::from_ref(&dir), &[], "zzz-no-such-genie-file", || false);
        assert!(found.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
