//! System Settings: its pages ("Login Items & Extensions") and the sections inside them ("Open at
//! Login", "Full Disk Access"), read from the settings extensions macOS ships and opened with
//! `x-apple.systempreferences:` URLs, as System Settings' own search finds them.
//!
//! Each page is an ExtensionKit extension in `/System/Library/ExtensionKit/Extensions`. Its
//! `Info.plist` says whether it opens by URL and names its `.searchTerms` file, which lists the
//! page's sections: an anchor (the URL's `?part`), a title and search words.

use std::path::Path;
use std::sync::{Arc, RwLock};

use plist::{Dictionary, Value};

use crate::{Action, Fuzzy, Icon, Item, Provider, Query, Tier};

const EXTENSIONS: &str = "/System/Library/ExtensionKit/Extensions";
const SETTINGS_APP: &str = "/System/Applications/System Settings.app";
const EXTENSION_POINT: &str = "com.apple.Settings.extension.ui";
/// Most settings rows in one search, so they don't crowd out apps and files.
const MAX_ROWS: usize = 4;
/// Pages not worth listing: for schools, or for hardware almost no Mac has.
const SKIP: &[&str] = &[
    "com.apple.ClassKit-Settings.extension",
    "com.apple.Classroom-Settings.extension",
    "com.apple.FollowUpSettings.FollowUpSettingsExtension",
    "com.apple.Touch-Settings.extension",
    "com.apple.CD-DVD-Settings.extension",
];
/// Pages whose bundle has no English name of its own (only an internal one).
const NAMES: &[(&str, &str)] = &[
    ("com.apple.Battery-Settings.extension", "Battery"),
    ("com.apple.HeadphoneSettings", "Headphones"),
    ("com.apple.systempreferences.AppleIDSettings", "Apple Account"),
    ("com.apple.BluetoothSettings", "Bluetooth"),
    ("com.apple.settings.Storage", "Storage"),
    ("com.apple.Touch-ID-Settings.extension", "Touch ID & Password"),
    ("com.apple.Wallpaper-Settings.extension", "Wallpaper"),
    ("com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension", "VPN"),
    ("com.apple.SecurityImprovements-Settings.extension", "Background Security Improvements"),
];

/// Privacy & Security's sections by the names its sidebar shows: their search titles describe
/// them instead ("Allow applications to access all user files" is Full Disk Access).
const SECTION_NAMES: &[(&str, &str)] = &[
    ("Allow assistive applications to control the computer", "Accessibility"),
    ("Allow applications to access user files", "Files & Folders"),
    ("Allow applications to access all user files", "Full Disk Access"),
    ("Allow applications to update or delete other apps", "App Management"),
    ("Allow applications to access Calendar", "Calendars"),
    ("Allow applications to access the camera", "Camera"),
    ("Allow applications to access your motion and fitness activity", "Motion & Fitness"),
    ("Allow applications to access Contacts", "Contacts"),
    ("Allow applications to access your location", "Location Services"),
    ("Allow applications to access the microphone", "Microphone"),
    ("Allow applications to access Reminders", "Reminders"),
    ("Allow applications to access Photos", "Photos"),
    ("Allow applications to access Bluetooth", "Bluetooth"),
    ("Allow applications to access Home data", "Home"),
    ("Allow applications to access speech recognition", "Speech Recognition"),
    ("Allow applications to access Media Library", "Media & Apple Music"),
    ("Allow applications to access your Focus", "Focus"),
    ("Allow applications to monitor keyboard input", "Input Monitoring"),
    ("Allow applications to record your screen", "Screen & System Audio Recording"),
    ("Allow applications to record your system audio", "Screen & System Audio Recording"),
    ("Allow applications to automate your Mac", "Automation"),
    ("Allow applications to use developer tools", "Developer Tools"),
    ("Allow web browsers to use passkeys", "Passkey Access for Web Browsers"),
];

/// A page of System Settings, or a section on one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub title: String,
    /// The page a section is on; None for a page itself.
    pub page: Option<String>,
    pub url: String,
    /// Other names for a page (its sidebar name), matched like the title.
    pub aliases: Vec<String>,
    /// A section's search words ("log in, start up, automatically"), matched by word starts.
    pub keywords: Vec<String>,
}

pub struct Settings {
    list: Arc<RwLock<Arc<[Setting]>>>,
    fuzzy: Fuzzy,
}

impl Default for Settings {
    /// Reads the settings pages in the background; until then searches just don't list them.
    fn default() -> Self {
        let list: Arc<RwLock<Arc<[Setting]>>> = Arc::new(RwLock::new(Arc::from([])));
        let filled = list.clone();
        std::thread::Builder::new()
            .name("genie-settings-scan".into())
            .spawn(move || {
                let found = scan(Path::new(EXTENSIONS));
                *filled.write().unwrap_or_else(|e| e.into_inner()) = found.into();
            })
            .ok();
        Self { list, fuzzy: Fuzzy::default() }
    }
}

impl Provider for Settings {
    fn name(&self) -> &'static str {
        "settings"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let text = query.text;
        // One letter would match half of System Settings.
        if text.chars().count() < 2 {
            return;
        }
        let list = self.list.read().unwrap_or_else(|e| e.into_inner()).clone();
        let pattern = Fuzzy::pattern(text);
        let typed: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let mut found: Vec<(u32, &Setting)> = Vec::new();
        for setting in list.iter() {
            let names = std::iter::once(&setting.title).chain(&setting.aliases);
            let named = if setting.page.is_none() {
                // Pages (a few dozen names) match like apps: "wifi", "logn itm".
                names.filter_map(|name| self.fuzzy.score(&pattern, text, name)).max()
            } else {
                // Sections (hundreds) only where each typed word starts a word of the name
                // ("full disk", "night sh"), so scattered letters ("term") don't match.
                names.filter(|name| typed.iter().all(|t| words(name).any(|w| w.starts_with(t.as_str())))).filter_map(|name| self.fuzzy.score(&pattern, text, name)).max()
            };
            // Search words only count whole ("login", "screen recording"): "saf" isn't
            // "safari", which half the pages mention.
            let by_keyword = setting
                .keywords
                .iter()
                .any(|k| typed.iter().all(|t| words(k).any(|w| w == *t)))
                .then(|| self.fuzzy.score(&pattern, text, text).unwrap_or(0) / 2);
            let Some(score) = named.max(by_keyword) else { continue };
            // A page beats one of its sections at the same score.
            let score = if setting.page.is_some() { score * 9 / 10 } else { score };
            found.push((score, setting));
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        let mut shown: Vec<(&str, Option<&str>)> = Vec::new();
        for (score, setting) in found {
            let key = (setting.title.as_str(), setting.page.as_deref());
            if shown.contains(&key) {
                continue;
            }
            shown.push(key);
            out.push(Item {
                id: format!("setting:{}#{}", setting.url, setting.title),
                title: setting.title.clone(),
                subtitle: setting.page.clone().unwrap_or_else(|| "System Settings".into()),
                section: "System Settings".into(),
                icon: Icon::File(SETTINGS_APP.into()),
                action: Action::OpenUrl(setting.url.clone()),
                tier: Tier::Match,
                score,
            });
            if shown.len() == MAX_ROWS {
                break;
            }
        }
    }

    fn wait_ready(&mut self, _query: &str) {
        *self.list.write().unwrap_or_else(|e| e.into_inner()) = scan(Path::new(EXTENSIONS)).into();
    }
}

/// Every page that opens by URL, then its sections.
pub fn scan(dir: &Path) -> Vec<Setting> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut appexes: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "appex")).collect();
    appexes.sort();
    let mut settings = Vec::new();
    for appex in appexes {
        read_page(&appex, &mut settings);
    }
    settings
}

fn read_page(appex: &Path, out: &mut Vec<Setting>) {
    let contents = appex.join("Contents");
    let Some(info) = read_dict(&contents.join("Info.plist")) else { return };
    let Some(extension) = info.get("EXAppExtensionAttributes").and_then(Value::as_dictionary) else { return };
    if extension.get("EXExtensionPointIdentifier").and_then(Value::as_string) != Some(EXTENSION_POINT) {
        return;
    }
    let Some(id) = info.get("CFBundleIdentifier").and_then(Value::as_string) else { return };
    let attributes = extension.get("SettingsExtensionAttributes").and_then(Value::as_dictionary);
    let attr = |key: &str| attributes.and_then(|a| a.get(key));
    if SKIP.contains(&id) || attr("allowsXAppleSystemPreferencesURLScheme").and_then(Value::as_boolean) != Some(true) {
        return;
    }
    // The English name (InfoPlist.loctable), else one we know, else the bundle's if it reads
    // like a name rather than a class ("PowerPreferences").
    let localized = read_dict(&contents.join("Resources/InfoPlist.loctable"))
        .and_then(|t| t.get("en").and_then(Value::as_dictionary).and_then(|en| en.get("CFBundleDisplayName")).and_then(Value::as_string).map(str::to_owned));
    let known = NAMES.iter().find(|(known, _)| *known == id).map(|(_, name)| (*name).to_owned());
    let bundle = info.get("CFBundleDisplayName").and_then(Value::as_string).filter(|n| n.contains(' ')).map(str::to_owned);
    let Some(name) = known.or(localized).or(bundle).map(|n| tidy(&n)) else { return };
    // The sidebar's name where it differs ("Login Items & Extensions" for "Login Items").
    let alt = attr("alt_name").and_then(Value::as_string).map(tidy);
    let (title, aliases) = match alt {
        Some(alt) if alt != name => (alt, vec![name]),
        _ => (name, Vec::new()),
    };
    let url = format!("x-apple.systempreferences:{id}");
    out.push(Setting { title: title.clone(), page: None, url: url.clone(), aliases, keywords: Vec::new() });

    let Some(terms) = attr("searchTermsFileName").and_then(Value::as_string) else { return };
    let Some(sections) = read_dict(&contents.join(format!("Resources/en.lproj/{terms}.searchTerms"))) else { return };
    for (anchor, section) in &sections {
        let strings = section.as_dictionary().and_then(|s| s.get("localizableStrings")).and_then(Value::as_array);
        for entry in strings.into_iter().flatten().filter_map(Value::as_dictionary) {
            let Some(section_title) = entry.get("title").and_then(Value::as_string).map(tidy) else { continue };
            if section_title.is_empty() || section_title == title {
                continue;
            }
            let keywords = entry.get("index").and_then(Value::as_string).map(|k| vec![tidy(k)]).unwrap_or_default();
            // The sidebar's name, with Apple's description still searchable.
            let (section_title, aliases) = match SECTION_NAMES.iter().find(|(described, _)| *described == section_title) {
                Some((_, name)) => ((*name).to_owned(), vec![section_title]),
                None => (section_title, Vec::new()),
            };
            out.push(Setting {
                title: section_title,
                page: Some(title.clone()),
                url: format!("{url}?{anchor}"),
                aliases,
                keywords,
            });
        }
    }
}

/// Lowercased words of `text` (letters and digits).
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
}

fn read_dict(path: &Path) -> Option<Dictionary> {
    Value::from_file(path).ok()?.into_dictionary()
}

/// Apple's names use a non-breaking hyphen ("Wi‑Fi") and spaces ("Apple Pay"): plain ones
/// match what you type.
fn tidy(name: &str) -> String {
    name.replace(['\u{2011}', '\u{2010}'], "-").replace('\u{a0}', " ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(text: &str) -> Vec<(String, String)> {
        let mut settings = Settings::default();
        settings.wait_ready(text);
        let mut out = Vec::new();
        settings.query(&Query::new(text), &mut out);
        out.sort_by_key(|i| std::cmp::Reverse(i.score));
        out.into_iter().map(|i| (i.title, i.subtitle)).collect()
    }

    // These read the settings pages of the Mac running the tests (macOS 13 or later).
    #[test]
    fn finds_pages_by_name_and_sidebar_name() {
        let login = search("login items");
        assert_eq!(login.first().map(|r| r.0.as_str()), Some("Login Items & Extensions"), "{login:?}");
        let wifi = search("wifi");
        assert!(wifi.iter().any(|r| r.0 == "Wi-Fi"), "{wifi:?}");
        let battery = search("battery");
        assert!(battery.iter().any(|r| r.0 == "Battery"), "{battery:?}");
    }

    #[test]
    fn finds_sections_with_their_page() {
        let fda = search("full disk");
        assert_eq!(fda.first(), Some(&("Full Disk Access".to_owned(), "Privacy & Security".to_owned())), "{fda:?}");
        let described = search("access all user files");
        assert!(described.iter().any(|r| r.0 == "Full Disk Access"), "{described:?}");
        let screen = search("screen recording");
        assert!(screen.iter().any(|r| r.0 == "Screen & System Audio Recording"), "{screen:?}");
        let open = search("open at login");
        assert_eq!(open.first(), Some(&("Open at Login".to_owned(), "Login Items & Extensions".to_owned())), "{open:?}");
    }

    #[test]
    fn stays_quiet_for_short_or_unrelated_queries() {
        assert!(search("s").is_empty());
        assert!(search("zzqx").is_empty());
        // Scattered letters and parts of search words don't match sections.
        assert!(search("term").iter().all(|r| r.1 == "System Settings"), "{:?}", search("term"));
        assert!(search("saf").is_empty(), "{:?}", search("saf"));
        assert!(search("privacy").len() <= MAX_ROWS);
    }

    #[test]
    fn urls_open_the_page_and_section() {
        let all = scan(Path::new(EXTENSIONS));
        let page = all.iter().find(|s| s.title == "Login Items & Extensions").expect("login items page");
        assert_eq!(page.url, "x-apple.systempreferences:com.apple.LoginItems-Settings.extension");
        let section = all.iter().find(|s| s.title == "Open at Login").expect("open at login");
        assert_eq!(section.url, "x-apple.systempreferences:com.apple.LoginItems-Settings.extension?startupItemsPref");
        assert!(all.iter().all(|s| !s.title.contains('\u{a0}') && !s.title.contains('\u{2011}')));
    }
}
