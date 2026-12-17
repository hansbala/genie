//! macOS session and power commands, Quick Look, and Reveal in Finder.

use std::path::Path;
use std::process::{Child, Command, Stdio};

use genie_core::SystemCommand;

pub fn run(command: SystemCommand) {
    match command {
        SystemCommand::LockScreen => {
            if !lock::now() {
                // Sleeping the display locks too when a password is required after sleep.
                spawn(Command::new("/usr/bin/pmset").arg("displaysleepnow"));
            }
        }
        SystemCommand::ScreenSaver => spawn(Command::new("/usr/bin/open").args(["-a", "ScreenSaverEngine"])),
        SystemCommand::Sleep => spawn(Command::new("/usr/bin/pmset").arg("sleepnow")),
        // Finder empties every Trash (on other disks too) as its menu command does.
        SystemCommand::EmptyTrash => {
            spawn(Command::new("/usr/bin/osascript").args(["-e", "tell application \"Finder\" to empty trash"]));
        }
        // Ask loginwindow for the same confirmation dialogs as the  menu (Apple's
        // kAEShowRestartDialog / kAEShowShutdownDialog / kAELogOut), so nothing happens unconfirmed.
        SystemCommand::Restart => loginwindow("rrst"),
        SystemCommand::ShutDown => loginwindow("rsdn"),
        SystemCommand::LogOut => loginwindow("logo"),
    }
}

/// Items in your Trash, or None when Genie can't look (it needs Full Disk Access to).
pub fn trash_count() -> Option<usize> {
    let trash = Path::new(&std::env::var_os("HOME")?).join(".Trash");
    let entries = std::fs::read_dir(trash).ok()?;
    Some(entries.flatten().filter(|e| e.file_name() != ".DS_Store").count())
}

fn loginwindow(event: &str) {
    let script = format!("tell application \"loginwindow\" to «event aevt{event}»");
    spawn(Command::new("/usr/bin/osascript").args(["-e", &script]));
}

/// Whether Spotlight's "Show Spotlight search" shortcut is on and still ⌘Space.
/// Reads the same preference System Settings › Keyboard Shortcuts › Spotlight writes.
pub fn spotlight_has_cmd_space() -> bool {
    let Some(home) = std::env::var_os("HOME") else { return true };
    let prefs = Path::new(&home).join("Library/Preferences/com.apple.symbolichotkeys.plist");
    let read = |key: &str| {
        Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&prefs)
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    // Hotkey 64 is "Show Spotlight search". Missing means macOS's default: on, ⌘Space.
    let enabled = read("AppleSymbolicHotKeys.64.enabled").is_none_or(|v| v == "true" || v == "1");
    let key_code = read("AppleSymbolicHotKeys.64.value.parameters.1");
    let modifiers = read("AppleSymbolicHotKeys.64.value.parameters.2");
    let is_cmd_space = key_code.is_none_or(|k| k == "49") && modifiers.is_none_or(|m| m == "1048576");
    enabled && is_cmd_space
}

/// Whether Genie has Full Disk Access. There's no API to ask, so try what only it unlocks: these
/// folders refuse to list (silently, with no prompt) without it. Folders that don't exist on
/// this Mac don't count either way. (Not `~/Library/Containers`: probing that prompts.)
pub fn full_disk_access() -> bool {
    const PROTECTED: &[&str] = &[
        "Library/Safari",
        "Library/Mail",
        "Library/Messages",
        // Where older macOS kept the privacy database.
        "Library/Application Support/com.apple.TCC",
    ];
    let Some(home) = std::env::var_os("HOME") else { return false };
    PROTECTED
        .iter()
        .map(|p| Path::new(&home).join(p))
        .filter(|p| p.exists())
        .any(|p| std::fs::read_dir(p).is_ok())
}

/// A System Settings pane.
pub enum Settings {
    KeyboardShortcuts,
    FullDiskAccess,
    Accessibility,
}

pub fn open_settings(pane: Settings) {
    let url = match pane {
        Settings::KeyboardShortcuts => "x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Shortcuts",
        Settings::FullDiskAccess => "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
        Settings::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
    };
    spawn(Command::new("/usr/bin/open").arg(url));
}

/// Reveal `path` in a Finder window, selected.
pub fn reveal(path: &Path) {
    spawn(Command::new("/usr/bin/open").arg("-R").arg(path));
}

/// Open a Quick Look preview of `path`. The returned child exits when the preview closes.
pub fn quick_look(path: &Path) -> Option<Child> {
    Command::new("/usr/bin/qlmanage")
        .arg("-p")
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| eprintln!("genie: quick look: {err}"))
        .ok()
}

/// Start `command` and reap it off the UI thread.
pub fn spawn(command: &mut Command) {
    match command.stdout(Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(err) => eprintln!("genie: {command:?} failed: {err}"),
    }
}

/// `SACLockScreenImmediate` from the private login framework: what the  menu's Lock Screen calls.
/// Loaded at run time, so a future macOS without it falls back instead of failing to launch.
#[allow(unsafe_code)]
mod lock {
    use std::ffi::{CStr, c_char, c_int, c_void};

    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    const RTLD_LAZY: c_int = 1;
    const LOGIN: &CStr = c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login";

    /// Lock the screen now; false when the framework or symbol is missing.
    pub fn now() -> bool {
        // SAFETY: `dlopen`/`dlsym` get valid NUL-terminated strings. A non-null symbol is
        // `int SACLockScreenImmediate(void)`, which takes no arguments and is safe to call from
        // any thread.
        unsafe {
            let handle = dlopen(LOGIN.as_ptr(), RTLD_LAZY);
            if handle.is_null() {
                return false;
            }
            let symbol = dlsym(handle, c"SACLockScreenImmediate".as_ptr());
            if symbol.is_null() {
                return false;
            }
            let lock: extern "C" fn() -> c_int = std::mem::transmute(symbol);
            lock();
        }
        true
    }
}
