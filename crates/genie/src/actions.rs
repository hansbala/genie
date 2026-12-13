//! Performing an item's [`Action`]. The only place Genie touches the outside world.

use std::path::Path;
use std::process::Command;

use genie_core::{Action, config};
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
        Action::ReloadConfig => return tx.relaunch(),
        Action::Quit => return tx.quit(),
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

/// Start `command` and reap it off the UI thread.
fn spawn(command: &mut Command) {
    match command.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(err) => eprintln!("genie: {command:?} failed: {err}"),
    }
}
