//! Go links in the launcher: the `go/` list, and the inline form that creates and edits them.

use std::process::Command;

use genie_core::golinks::{self, GoLinks, Resolved};
use genie_core::{Action, Fuzzy, Icon, Item, Tier};
use rune::{AppHandle, TextEdit, Tx};

use crate::Genie;

/// The query browses go links: `go/…`.
pub fn is_go_query(text: &str) -> bool {
    text.len() >= 3 && text[..3].eq_ignore_ascii_case("go/")
}

/// Where a golink server says a link goes, once asked (`url` → its redirect target).
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub url: String,
    pub target: Option<String>,
}

/// Results for `go/<input>`: the link it resolves to (with its arguments), then other links whose
/// names match, or "Create go/<name>" when there's no such link.
pub fn results(store: &GoLinks, input: &str, fuzzy: &mut Fuzzy, preview: Option<&Preview>) -> Vec<Item> {
    let input = input.trim();
    let mut out = Vec::new();
    for error in store.errors() {
        out.push(Item {
            id: format!("golink-error:{error}"),
            title: "A go links file has an error — ↩ to edit init.lua".into(),
            subtitle: error.clone(),
            section: "Go Links".into(),
            icon: Icon::Symbol("warning"),
            action: Action::EditConfig,
            tier: Tier::Intent,
            score: 0,
        });
    }
    // `go/prs+`: what go/prs points at, to edit it.
    if let Some(name) = input.strip_suffix('+')
        && let Some(link) = store.get(name)
    {
        let from = match &link.server {
            Some(server) => format!("{server} · {}", link.owner),
            None => genie_core::providers::paths::tilde(&link.file),
        };
        out.push(Item {
            id: format!("golink-info:{}", link.name),
            title: format!("go/{}", link.name),
            subtitle: format!("{} · {from}", link.shown_target()),
            section: "Go Links".into(),
            icon: Icon::Symbol("link"),
            action: Action::EditGoLink(link.name.clone()),
            tier: Tier::Intent,
            score: 0,
        });
        return out;
    }
    let name = input.split('/').next().unwrap_or("");
    let resolved = (!input.is_empty()).then(|| store.resolve(input));
    let mut exact = None;
    match &resolved {
        Some(Resolved::Found { name: found, url }) => {
            exact = Some(golinks::normalize(found));
            out.push(row(&format!("go/{input}"), url, Action::OpenUrl(url.clone()), "Go Links", 0));
        }
        Some(Resolved::Server { name: found, url }) => {
            exact = Some(golinks::normalize(found));
            let shown = match preview.filter(|p| p.url == *url) {
                Some(Preview { target: Some(target), .. }) => target.clone(),
                _ => format!("{url}  (asking golink…)"),
            };
            out.push(row(&format!("go/{input}"), &shown, Action::OpenUrl(url.clone()), "Tailscale", 0));
        }
        Some(Resolved::Missing { name: missing, .. }) => {
            // A server may know links newer than its cached copy.
            if let Some(server) = store.links().iter().find_map(|l| l.server.clone()) {
                out.push(row(
                    &format!("go/{input}"),
                    &format!("Open on {server}"),
                    Action::OpenUrl(format!("{server}/{input}")),
                    "Tailscale",
                    0,
                ));
            }
            out.push(Item {
                id: format!("golink-create:{missing}"),
                title: format!("Create go/{missing}"),
                subtitle: "No such go link yet".into(),
                section: "Go Links".into(),
                icon: Icon::Symbol("plus"),
                action: Action::CreateGoLink(missing.clone()),
                tier: Tier::Intent,
                score: 0,
            });
        }
        None => {}
    }
    // Other links: all of them for `go/`, else those whose names match what's typed.
    let pattern = Fuzzy::pattern(name);
    let mut others: Vec<(u32, Item)> = store
        .links()
        .iter()
        .filter(|l| exact.as_deref() != Some(golinks::normalize(&l.name).as_str()))
        .filter_map(|l| {
            // Names first; notes, owners and targets match too, below them.
            let score = if name.is_empty() {
                Some(0)
            } else {
                // Notes, owners and targets: as text, not scattered letters ("prs" shouldn't
                // find "pagerduty…schedules").
                fuzzy.score(&pattern, name, &l.name).or_else(|| {
                    let about = format!("{} {} {}", l.notes, l.owner, l.shown_target()).to_lowercase();
                    about.contains(&name.to_lowercase()).then_some(1)
                })
            }?;
            let url = match store.resolve(&l.name) {
                Resolved::Found { url, .. } | Resolved::Server { url, .. } => url,
                Resolved::Missing { .. } => String::new(),
            };
            // The template as written (`…?query={query}`) says more than it filled with nothing.
            let target = l.shown_target();
            let mut about: Vec<&str> = Vec::new();
            if !l.notes.is_empty() {
                about.push(&l.notes);
            }
            if !l.owner.is_empty() {
                about.push(&l.owner);
            }
            about.push(target);
            let section = if l.server.is_some() { "Tailscale" } else { "Go Links" };
            Some((score, row(&format!("go/{}", l.name), &about.join(" · "), Action::OpenUrl(url), section, score)))
        })
        .collect();
    others.sort_by_key(|o| std::cmp::Reverse(o.0));
    out.extend(others.into_iter().map(|(_, item)| item));
    out
}

fn row(title: &str, subtitle: &str, action: Action, section: &'static str, score: u32) -> Item {
    Item {
        id: format!("golink:{title}"),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        section: section.into(),
        icon: Icon::Symbol("link"),
        action,
        tier: Tier::Intent,
        score,
    }
}

/// The go link name a row stands for (`go/prs/bradfitz` → `prs`), for ⌘E, ⌘⌫ and ⇥.
pub fn row_name(item: &Item) -> Option<String> {
    let title = item.title.strip_prefix("go/")?;
    if item.id.starts_with("golink-create:") {
        return None;
    }
    Some(title.split('/').next().unwrap_or(title).to_owned())
}

// ── The form ─────────────────────────────────────────────────────────────────────────────────

pub struct GoForm {
    pub name: TextEdit,
    pub url: TextEdit,
    pub notes: TextEdit,
    /// The link being edited (its name before any rename), or None for a new one.
    pub editing: Option<String>,
    pub error: Option<String>,
    /// The name is taken: the next ↩ replaces it.
    pub confirm_replace: bool,
}

pub const FIELDS: [&str; 3] = ["golink-name", "golink-url", "golink-notes"];

impl GoForm {
    pub fn new(name: &str, url: &str, notes: &str, editing: Option<String>) -> Self {
        let field = |text: &str| {
            let mut edit = TextEdit::new(text);
            edit.set_caret(text.len());
            edit
        };
        Self { name: field(name), url: field(url), notes: field(notes), editing, error: None, confirm_replace: false }
    }

    /// `go/name → url` lines for the preview: without arguments, and with an example one when
    /// the template takes one.
    pub fn preview(&self) -> Vec<(String, String)> {
        let name = self.name.text.trim().trim_matches('/');
        let url = self.url.text.trim();
        if name.is_empty() || url.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![(format!("go/{name}"), golinks::expand(url, &[]))];
        if url.contains('{') {
            lines.push((format!("go/{name}/example"), golinks::expand(url, &["example"])));
        }
        lines
    }

    /// Check the form; Ok((name, url, notes)) to save.
    fn validate(&self) -> Result<(String, String, String), String> {
        let name = self.name.text.trim().trim_start_matches("go/").trim_matches('/').to_owned();
        let url = self.url.text.trim().to_owned();
        if name.is_empty() {
            return Err("Give it a name, like prs or team/oncall.".into());
        }
        if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.')) {
            return Err("Names can use letters, digits, - _ . and /.".into());
        }
        if !url.contains("://") && !url.starts_with("mailto:") {
            return Err("The URL needs a scheme, like https://".into());
        }
        Ok((name, url, self.notes.text.trim().to_owned()))
    }
}

impl Genie {
    /// Open the form for a new link named `name`, its URL from the front browser tab.
    pub fn create_golink(&mut self, name: &str, tx: &mut Tx) {
        self.form = Some(GoForm::new(name, "", "", None));
        // The browser is still the app in front: Genie's panel never takes that from it.
        fill_from_front_tab(self.me_handle());
        tx.focus_when_shown(if name.is_empty() { FIELDS[0] } else { FIELDS[1] }, false);
        self.show();
    }

    pub fn edit_golink(&mut self, name: &str, tx: &mut Tx) {
        let Some(link) = self.golinks.get(name) else { return };
        // A server's links are edited on the server, where its owner rules apply.
        if let Some(server) = &link.server {
            let url = format!("{server}/.detail/{}", link.name);
            if let Err(err) = tx.open_url(&url) {
                eprintln!("genie: can't open {url}: {err:?}");
            }
            return self.hide(tx);
        }
        if matches!(link.target, golinks::Target::Function(_)) {
            self.status = Some(format!("go/{} is a Lua function in its file; edit it there", link.name));
            return;
        }
        let form = GoForm::new(&link.name, link.shown_target(), &link.notes, Some(link.name.clone()));
        self.form = Some(form);
        tx.focus_when_shown(FIELDS[1], false);
        self.show();
    }

    /// ↩ in the form.
    pub fn save_form(&mut self, tx: &mut Tx) {
        let Some(form) = &mut self.form else { return };
        let (name, url, notes) = match form.validate() {
            Ok(fields) => fields,
            Err(err) => {
                form.error = Some(err);
                return;
            }
        };
        let renamed = form.editing.as_deref().is_some_and(|old| golinks::normalize(old) != golinks::normalize(&name));
        let taken = self.golinks.get(&name).is_some() && (form.editing.is_none() || renamed);
        if taken && !form.confirm_replace {
            form.confirm_replace = true;
            form.error = Some(format!("go/{name} already exists — ↩ again to replace it."));
            return;
        }
        let old = form.editing.clone().filter(|_| renamed);
        if let Err(err) = self.golinks.save(&name, &url, &notes) {
            if let Some(form) = &mut self.form {
                form.error = Some(err);
            }
            return;
        }
        if let Some(old) = old {
            self.golinks.delete(&old).ok();
        }
        self.form = None;
        // Back to the list, on the link just saved.
        self.set_query(format!("go/{name}"));
        self.query_changed();
        tx.focus_when_shown("query", false);
    }

    pub fn cancel_form(&mut self, tx: &mut Tx) {
        self.form = None;
        tx.focus_when_shown("query", false);
        self.rerun();
    }
}

impl Genie {
    /// Refresh golink servers' links in the background when they're stale.
    pub fn refresh_golink_servers(&mut self) {
        for server in self.golinks.stale_servers(std::time::Duration::from_secs(5 * 60)) {
            let me = self.me_handle();
            // Marked as tried now, so opening Genie again doesn't start another fetch.
            self.golinks.server_failed(&server);
            std::thread::spawn(move || {
                let result = golinks::fetch_server(&server);
                me.update(move |s: &mut Genie, _| {
                    match result {
                        Ok(links) => s.golinks.set_server_links(&server, links),
                        Err(err) => eprintln!("genie: golinks {server}: {err}"),
                    }
                    if s.in_golinks() {
                        s.rerun();
                    }
                });
            });
        }
    }

    /// Ask the server where `url` goes, for the preview row (latest wins).
    pub fn ask_golink_server(&mut self, url: String) {
        if self.golink_preview.as_ref().is_some_and(|p| p.url == url) {
            return;
        }
        self.golink_preview = Some(Preview { url: url.clone(), target: None });
        let me = self.me_handle();
        std::thread::spawn(move || {
            let target = golinks::ask_server(&url);
            me.update(move |s: &mut Genie, _| {
                if let Some(preview) = &mut s.golink_preview
                    && preview.url == url
                {
                    preview.target = target;
                    if s.in_golinks() {
                        s.rerun();
                    }
                }
            });
        });
    }
}

/// Ask the front browser for its tab's URL and title, off the UI thread (AppleScript can take a
/// moment, and asks for permission the first time). Fills the form if its URL is still empty.
fn fill_from_front_tab(me: AppHandle<Genie>) {
    let Some(app) = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication() else { return };
    let Some(id) = app.bundleIdentifier().map(|s| s.to_string()) else { return };
    let script = match id.as_str() {
        "com.apple.Safari" | "com.apple.SafariTechnologyPreview" => {
            format!("tell application id \"{id}\" to return (URL of front document) & \"\\n\" & (name of front document)")
        }
        "com.google.Chrome" | "com.brave.Browser" | "com.microsoft.edgemac" | "company.thebrowser.Browser"
        | "com.vivaldi.Vivaldi" | "org.chromium.Chromium" => format!(
            "tell application id \"{id}\" to return (URL of active tab of front window) & \"\\n\" & (title of active tab of front window)"
        ),
        _ => return,
    };
    std::thread::spawn(move || {
        let Ok(out) = Command::new("/usr/bin/osascript").args(["-e", &script]).output() else { return };
        if !out.status.success() {
            return;
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mut lines = text.lines();
        let (url, title) = (lines.next().unwrap_or("").trim().to_owned(), lines.next().unwrap_or("").trim().to_owned());
        if !url.contains("://") {
            return;
        }
        me.update(move |s: &mut Genie, _| {
            if let Some(form) = &mut s.form
                && form.url.text.is_empty()
            {
                form.url = TextEdit::new(url.clone());
                form.url.set_caret(url.len());
                if form.notes.text.is_empty() {
                    form.notes = TextEdit::new(title);
                }
            }
        });
    });
}
