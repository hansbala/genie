use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// One row in the results list.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique and stable across queries (used as the row key and, later, for frecency).
    pub id: String,
    pub title: String,
    /// Secondary text after the title; empty for none.
    pub subtitle: String,
    /// Heading the row is grouped under ("Applications", "Calculator", ...).
    /// A fixed name, or one made per query (the path explorer's folder).
    pub section: Cow<'static, str>,
    pub icon: Icon,
    pub action: Action,
    pub tier: Tier,
    /// Ordering within a tier; higher is better.
    pub score: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    None,
    /// The Finder icon of this file or bundle.
    File(PathBuf),
    /// A thumbnail of this image file.
    Image(PathBuf),
    /// A named symbol drawn white on a coloured tile, as System Settings does. The UI maps names
    /// to artwork: `globe`, `link`, `gear`, `reload`, `power`, `warning`; unknown names draw `dot`.
    Symbol(&'static str),
}

/// What happens when an item is picked. Only the UI performs actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a file, folder or app bundle with its default handler.
    Open(PathBuf),
    OpenUrl(String),
    Copy(String),
    /// Open `init.lua` in the default text editor, creating a starter one if missing.
    EditConfig,
    /// Open the welcome window (setup: shortcut, login item, menu bar, permissions).
    ShowWelcome,
    ReloadConfig,
    Quit,
    System(SystemCommand),
    /// Paste clipboard history entry `id` into the app in front (or copy it, with ⌘↩).
    PasteClip(i64),
    /// Open the launcher on the clipboard history.
    ShowClipboard,
    /// Move or resize the front window.
    Window(crate::windows::WindowCommand),
    /// Paste this text into the app in front (or copy it, with ⌘↩).
    Paste(String),
    /// Open the go link form for a new link (with this name, if any).
    CreateGoLink(String),
    EditGoLink(String),
    ClearClipboard,
    /// Put this past query back in the search field (from `!` history search).
    Recall(String),
    ClearQueryHistory,
}

/// macOS session and power commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemCommand {
    LockScreen,
    ScreenSaver,
    Sleep,
    /// Asks first (↩ twice): it can't be undone.
    EmptyTrash,
    /// These three show macOS's own confirmation dialog.
    Restart,
    ShutDown,
    LogOut,
}

impl Item {
    /// The file or folder this item opens, for Quick Look and "Reveal in Finder".
    pub fn path(&self) -> Option<&Path> {
        match &self.action {
            Action::Open(path) => Some(path),
            _ => None,
        }
    }
}

/// Coarse ranking bucket; [`Item::score`] orders items inside one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// Always-available catch-alls ("Search the web for …").
    Fallback = 0,
    /// Fuzzy name matches.
    Match = 1,
    /// The query is clearly addressed to this item (a calculation, a `g foo` keyword search).
    Intent = 2,
}
