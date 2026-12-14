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
        // Ask loginwindow for the same confirmation dialogs as the  menu (Apple's
        // kAEShowRestartDialog / kAEShowShutdownDialog / kAELogOut), so nothing happens unconfirmed.
        SystemCommand::Restart => loginwindow("rrst"),
        SystemCommand::ShutDown => loginwindow("rsdn"),
        SystemCommand::LogOut => loginwindow("logo"),
    }
}

fn loginwindow(event: &str) {
    let script = format!("tell application \"loginwindow\" to «event aevt{event}»");
    spawn(Command::new("/usr/bin/osascript").args(["-e", &script]));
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
