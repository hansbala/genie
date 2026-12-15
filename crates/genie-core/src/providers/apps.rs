//! Application search: scans the standard app folders off-thread and fuzzy-matches names.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use crate::config::{AppsConfig, expand_tilde};
use crate::{Action, Fuzzy, Icon, Item, Notify, Provider, Query, Tier};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub path: PathBuf,
}

pub struct Apps {
    dirs: Arc<[PathBuf]>,
    list: Arc<RwLock<Arc<[AppEntry]>>>,
    scanning: Arc<AtomicBool>,
    notify: Notify,
    fuzzy: Fuzzy,
}

impl Apps {
    pub fn new(config: &AppsConfig, notify: Notify) -> Self {
        let mut dirs: Vec<PathBuf> = DEFAULT_DIRS.iter().map(|d| expand_tilde(d)).collect();
        dirs.extend(config.dirs.iter().map(|d| expand_tilde(d)));
        let apps = Self {
            dirs: dirs.into(),
            list: Arc::new(RwLock::new(Arc::from([]))),
            scanning: Arc::new(AtomicBool::new(false)),
            notify,
            fuzzy: Fuzzy::default(),
        };
        apps.rescan();
        apps
    }

    /// Rescan in the background; the current query reruns when the list changes.
    fn rescan(&self) {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        let (dirs, list, scanning, notify) =
            (self.dirs.clone(), self.list.clone(), self.scanning.clone(), self.notify.clone());
        std::thread::Builder::new()
            .name("genie-apps-scan".into())
            .spawn(move || {
                let started = Instant::now();
                let found = scan(&dirs);
                let changed = {
                    let mut guard = list.write().unwrap_or_else(|e| e.into_inner());
                    let changed = **guard != *found;
                    if changed {
                        *guard = found.into();
                    }
                    changed
                };
                scanning.store(false, Ordering::Release);
                if changed {
                    eprintln!("genie: indexed apps in {:.1?}", started.elapsed());
                    notify();
                }
            })
            .expect("spawn app scanner");
    }
}

/// Searched in order; the first app with a given name wins.
const DEFAULT_DIRS: &[&str] = &[
    "/Applications",
    "/System/Applications",
    "~/Applications",
    "/System/Library/CoreServices/Applications",
    "/System/Library/CoreServices/Finder.app",
];

/// Every `.app` bundle in `dirs`, one folder level deep (for `Utilities/` and vendor folders).
pub fn scan(dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(256);
    for dir in dirs {
        if is_app(dir) {
            push(dir, &mut seen, &mut out);
        } else {
            scan_dir(dir, 1, &mut seen, &mut out);
        }
    }
    out.sort_by_cached_key(|a| a.name.to_lowercase());
    out
}

fn scan_dir(dir: &Path, depth: u8, seen: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = entry.file_name().as_encoded_bytes().first() == Some(&b'.');
        if hidden {
            continue;
        }
        if is_app(&path) {
            push(&path, seen, out);
        } else if depth > 0 && entry.file_type().is_ok_and(|t| t.is_dir()) {
            scan_dir(&path, depth - 1, seen, out);
        }
    }
}

fn is_app(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "app")
}

fn push(path: &Path, seen: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { return };
    if seen.insert(name.to_lowercase()) {
        out.push(AppEntry { name: name.to_owned(), path: path.to_owned() });
    }
}

impl Provider for Apps {
    fn name(&self) -> &'static str {
        "apps"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let list = self.list.read().unwrap_or_else(|e| e.into_inner()).clone();
        let pattern = Fuzzy::pattern(query.text);
        for app in list.iter() {
            let Some(score) = self.fuzzy.score(&pattern, query.text, &app.name) else { continue };
            out.push(Item {
                id: format!("app:{}", app.path.display()),
                title: app.name.clone(),
                subtitle: String::new(),
                section: "Applications".into(),
                icon: Icon::File(app.path.clone()),
                action: Action::Open(app.path.clone()),
                tier: Tier::Match,
                score,
            });
        }
    }

    fn refresh(&mut self) {
        self.rescan();
    }

    fn wait_ready(&mut self, _query: &str) {
        *self.list.write().unwrap_or_else(|e| e.into_inner()) = scan(&self.dirs).into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_system_apps() {
        let apps = scan(&DEFAULT_DIRS.iter().map(|d| expand_tilde(d)).collect::<Vec<_>>());
        assert!(apps.iter().any(|a| a.name == "Finder"), "{apps:?}");
        assert!(apps.iter().any(|a| a.name == "Calculator"), "{apps:?}");
    }
}
