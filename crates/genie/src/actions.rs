//! Performing an item's [`Action`]. The only place Genie touches the outside world.

use std::path::Path;
use std::process::Command;

use genie_core::{Action, config};

use crate::system::{self, spawn};
use rune::Tx;

use crate::Genie;

pub fn run(s: &mut Genie, tx: &mut Tx, action: Action) {
    match action {
        Action::Open(path) => open(&path),
        Action::OpenUrl(url) => {
            if let Err(err) = tx.open_url(&url) {
                eprintln!("genie: can't open {url}: {err:?}");
            }
        }
        Action::Copy(text) => tx.copy(text),
        Action::EditConfig => edit_config(),
        Action::ShowWelcome => s.open_welcome(),
        Action::ReloadConfig => return tx.relaunch(),
        Action::Quit => return tx.quit(),
        Action::System(genie_core::SystemCommand::EmptyTrash) => return s.empty_trash(tx),
        Action::System(command) => system::run(command),
        Action::PasteClip(id) => return s.paste_clip(id, false, tx),
        Action::ShowClipboard => return s.show_clipboard(),
        Action::Paste(text) => return s.paste_text(&text, false, tx),
        Action::CreateGoLink(name) => return s.create_golink(&name, tx),
        Action::EditGoLink(name) => return s.edit_golink(&name, tx),
        // Hide first, so the window moved is the app's, not Genie's.
        Action::Window(command) => {
            s.hide(tx);
            return s.run_window(command);
        }
        Action::ClearClipboard => return s.clear_clipboard(),
        Action::Recall(query) => return s.recall_query(&query),
        Action::ClearQueryHistory => s.clear_query_history(),
    }
    s.hide(tx);
}

/// `open <path>`: apps launch, folders show in Finder, files open in their default app.
fn open(path: &Path) {
    spawn(Command::new("/usr/bin/open").arg(path));
}

/// Open `init.lua` in the default text editor, writing the starter config first if there is none.
pub fn edit_config() {
    std::thread::spawn(|| {
        let path = config::config_path();
        if !path.exists() {
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, config::STARTER));
            if let Err(err) = written {
                eprintln!("genie: can't create {}: {err}", path.display());
                return;
            }
        }
        spawn(Command::new("/usr/bin/open").arg("-t").arg(&path));
    });
}
