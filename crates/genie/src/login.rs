//! Launch at login, as a per-user LaunchAgent (`~/Library/LaunchAgents/<bundle id>.plist`).
//!
//! The agent runs `open -b <bundle id>`, so it follows the app wherever it's installed and starts
//! the one copy Launch Services knows. `AssociatedBundleIdentifiers` makes System Settings › General
//! › Login Items list it as Genie rather than as `open`.

use std::path::PathBuf;

use crate::BUNDLE_ID;

/// Install or remove the agent to match `enabled`, off the UI thread. Only the bundled app
/// registers itself; `cargo run` builds leave an existing agent alone.
pub fn sync(enabled: bool) {
    if !running_from_bundle() {
        return;
    }
    std::thread::spawn(move || {
        let Some(path) = agent_path() else { return };
        let result = if enabled {
            let plist = agent_plist();
            match std::fs::read_to_string(&path) {
                Ok(existing) if existing == plist => Ok(()),
                _ => path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, plist)),
            }
        } else {
            match std::fs::remove_file(&path) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        };
        if let Err(err) = result {
            eprintln!("genie: launch at login: {}: {err}", path.display());
        }
    });
}

fn running_from_bundle() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}

fn agent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{BUNDLE_ID}.plist")))
}

fn agent_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{BUNDLE_ID}</string>
	<key>ProgramArguments</key>
	<array>
		<string>/usr/bin/open</string>
		<string>-b</string>
		<string>{BUNDLE_ID}</string>
	</array>
	<key>AssociatedBundleIdentifiers</key>
	<array>
		<string>{BUNDLE_ID}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#
    )
}
