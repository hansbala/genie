//! Moving the front window, through the Accessibility API (as Rectangle does).
//!
//! Geometry lives in `genie_core::windows`; this reads the window and the screens, and sets the
//! new frame. Needs the Accessibility permission, the same one clipboard paste uses.

use genie_core::windows::{Rect, WindowCommand};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWorkspace};

/// Rectangle's bundle id: when it runs, it holds the same shortcuts.
const RECTANGLE: &str = "com.knollsoft.Rectangle";

/// Frames windows had before Genie first moved them, for Restore, and the last move made, so
/// repeating a half command can cycle its size.
#[derive(Default)]
pub struct Restore {
    saved: Vec<(ax::Element, Rect)>,
    last: Option<Last>,
}

struct Last {
    window: ax::Element,
    command: WindowCommand,
    /// Where it put the window; a different frame now means the user moved it since.
    frame: Rect,
    step: usize,
}

impl Restore {
    fn remember(&mut self, window: &ax::Element, frame: Rect) {
        if !self.saved.iter().any(|(w, _)| w == window) {
            if self.saved.len() >= 64 {
                self.saved.remove(0);
            }
            self.saved.push((window.clone(), frame));
        }
    }

    fn take(&mut self, window: &ax::Element) -> Option<Rect> {
        let i = self.saved.iter().position(|(w, _)| w == window)?;
        Some(self.saved.remove(i).1)
    }
}

/// Run `command` on the front window. Asks for Accessibility (and does nothing) without it.
pub fn run(command: WindowCommand, gap: f64, cycle: bool, restore: &mut Restore) -> Result<(), String> {
    if !crate::pasteboard::accessibility_trusted() {
        crate::pasteboard::request_accessibility();
        return Err("Genie needs Accessibility to move windows".into());
    }
    let mtm = MainThreadMarker::new().ok_or("window commands run on the main thread")?;
    let app = NSWorkspace::sharedWorkspace().frontmostApplication().ok_or("no app in front")?;
    let window = ax::focused_window(app.processIdentifier()).ok_or("the app in front has no window to move")?;
    let frame = window.frame().ok_or("couldn't read the window's frame")?;
    let screens = visible_frames(mtm);
    let current = screen_of(frame, &screens).ok_or("no screen")?;

    let target = match command {
        WindowCommand::Restore => restore.take(&window).ok_or("nothing to restore")?,
        WindowCommand::NextDisplay | WindowCommand::PreviousDisplay => {
            if screens.len() < 2 {
                return Ok(());
            }
            let i = screens.iter().position(|s| *s == current).unwrap_or(0);
            let n = screens.len();
            let to = if command == WindowCommand::NextDisplay { (i + 1) % n } else { (i + n - 1) % n };
            WindowCommand::move_between(frame, current, screens[to])
        }
        other if cycle && other.cycles() => {
            // The same half again, on the same window, still where we left it: next size.
            let step = match &restore.last {
                Some(last) if last.command == other && last.window == window && near(last.frame, frame) => last.step + 1,
                _ => 0,
            };
            let target = other.target_cycled(frame, current, gap, step).ok_or("no target")?;
            restore.last = Some(Last { window: window.clone(), command: other, frame: target, step });
            target
        }
        other => other.target(frame, current, gap).ok_or("no target")?,
    };
    if command != WindowCommand::Restore {
        restore.remember(&window, frame);
    }
    if !command.cycles() || !cycle {
        restore.last = None;
    }
    window.set_frame(target);
    // Apps round sizes (terminals snap to character cells): remember where it really landed.
    if let (Some(last), Some(landed)) = (&mut restore.last, window.frame()) {
        last.frame = landed;
    }
    Ok(())
}

/// Frames within a couple of points of each other.
fn near(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 2.0 && (a.y - b.y).abs() <= 2.0 && (a.w - b.w).abs() <= 2.0 && (a.h - b.h).abs() <= 2.0
}

/// Each screen's visible frame (no menu bar or Dock), in Accessibility coordinates (origin at
/// the main display's top left, y down), ordered left to right.
fn visible_frames(mtm: MainThreadMarker) -> Vec<Rect> {
    let screens = NSScreen::screens(mtm);
    let main_height = screens.iter().next().map_or(0.0, |s| s.frame().size.height);
    let mut frames: Vec<Rect> = screens
        .iter()
        .map(|s| {
            let v = s.visibleFrame();
            Rect::new(v.origin.x, main_height - (v.origin.y + v.size.height), v.size.width, v.size.height)
        })
        .collect();
    frames.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    frames
}

/// The screen holding the window's centre, else the one it overlaps most.
fn screen_of(window: Rect, screens: &[Rect]) -> Option<Rect> {
    let center = window.center();
    screens.iter().copied().find(|s| s.contains(center)).or_else(|| {
        screens.iter().copied().max_by(|a, b| overlap(window, *a).total_cmp(&overlap(window, *b)))
    })
}

fn overlap(a: Rect, b: Rect) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

/// Whether Rectangle is running (it uses the same default shortcuts).
pub fn rectangle_running() -> bool {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .any(|app| app.bundleIdentifier().is_some_and(|id| id.to_string() == RECTANGLE))
}

/// The Accessibility (AXUIElement) calls.
#[allow(unsafe_code)]
mod ax {
    use std::ffi::c_void;

    use genie_core::windows::Rect;
    use objc2_foundation::NSString;

    type CFTypeRef = *const c_void;
    type AXUIElementRef = *const c_void;
    const SUCCESS: i32 = 0;
    const POINT: u32 = 1; // kAXValueCGPointType
    const SIZE: u32 = 2; // kAXValueCGSizeType

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Size {
        w: f64,
        h: f64,
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
        fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFTypeRef, value: CFTypeRef) -> i32;
        fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
        fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
        fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRetain(object: CFTypeRef) -> CFTypeRef;
        fn CFRelease(object: CFTypeRef);
        fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> bool;
        static kCFBooleanTrue: CFTypeRef;
        static kCFBooleanFalse: CFTypeRef;
    }

    /// A retained AXUIElement.
    pub struct Element(AXUIElementRef);

    impl Clone for Element {
        fn clone(&self) -> Self {
            // SAFETY: `self.0` is a live, retained CF object.
            Self(unsafe { CFRetain(self.0) })
        }
    }

    impl Drop for Element {
        fn drop(&mut self) {
            // SAFETY: balances the retain this value owns.
            unsafe { CFRelease(self.0) }
        }
    }

    impl PartialEq for Element {
        fn eq(&self, other: &Self) -> bool {
            // SAFETY: both are live CF objects.
            unsafe { CFEqual(self.0, other.0) }
        }
    }

    /// A CFString for an attribute name (NSString is toll-free bridged to CFString).
    fn attribute(name: &str) -> objc2::rc::Retained<NSString> {
        NSString::from_str(name)
    }

    fn cf(name: &NSString) -> CFTypeRef {
        std::ptr::from_ref(name).cast()
    }

    pub fn focused_window(pid: i32) -> Option<Element> {
        // SAFETY: `AXUIElementCreateApplication` returns a +1 reference we own (released by
        // `Element`); `CopyAttributeValue` writes a +1 reference on success.
        unsafe {
            let app = Element(AXUIElementCreateApplication(pid));
            if app.0.is_null() {
                return None;
            }
            // Don't hang on an app that doesn't answer.
            AXUIElementSetMessagingTimeout(app.0, 0.5);
            let mut window: CFTypeRef = std::ptr::null();
            let name = attribute("AXFocusedWindow");
            (AXUIElementCopyAttributeValue(app.0, cf(&name), &mut window) == SUCCESS && !window.is_null())
                .then(|| Element(window))
        }
    }

    impl Element {
        fn copy(&self, name: &str) -> Option<CFTypeRef> {
            let name = attribute(name);
            let mut value: CFTypeRef = std::ptr::null();
            // SAFETY: on success `value` is a +1 reference the caller releases.
            let ok = unsafe { AXUIElementCopyAttributeValue(self.0, cf(&name), &mut value) } == SUCCESS;
            (ok && !value.is_null()).then_some(value)
        }

        fn set(&self, name: &str, value: CFTypeRef) -> bool {
            let name = attribute(name);
            // SAFETY: `value` is a live CF object of the attribute's type.
            unsafe { AXUIElementSetAttributeValue(self.0, cf(&name), value) == SUCCESS }
        }

        pub fn frame(&self) -> Option<Rect> {
            let (position, size) = (self.copy("AXPosition")?, self.copy("AXSize"));
            let mut p = Point::default();
            let mut s = Size::default();
            // SAFETY: both are AXValues of the named kinds; we release the copies.
            unsafe {
                let ok = AXValueGetValue(position, POINT, std::ptr::from_mut(&mut p).cast());
                CFRelease(position);
                let size = size?;
                let ok = ok && AXValueGetValue(size, SIZE, std::ptr::from_mut(&mut s).cast());
                CFRelease(size);
                ok.then(|| Rect::new(p.x, p.y, s.w, s.h))
            }
        }

        /// Size, position, then size again: an app may refuse a size that doesn't fit where the
        /// window is, and accept it once it has moved (Rectangle does the same).
        pub fn set_frame(&self, r: Rect) {
            // Some apps (with AXEnhancedUserInterface on, set by assistive tools) animate every
            // change; turn it off for the move and back on after.
            let enhanced = self.app_enhanced_ui();
            if let Some((app, true)) = &enhanced {
                // SAFETY: a CF boolean constant.
                app.set("AXEnhancedUserInterface", unsafe { kCFBooleanFalse });
            }
            let p = Point { x: r.x, y: r.y };
            let s = Size { w: r.w, h: r.h };
            // SAFETY: AXValueCreate copies the struct; each value is released after use.
            unsafe {
                let size = AXValueCreate(SIZE, std::ptr::from_ref(&s).cast());
                let position = AXValueCreate(POINT, std::ptr::from_ref(&p).cast());
                self.set("AXSize", size);
                self.set("AXPosition", position);
                self.set("AXSize", size);
                CFRelease(size);
                CFRelease(position);
            }
            if let Some((app, true)) = &enhanced {
                // SAFETY: as above.
                app.set("AXEnhancedUserInterface", unsafe { kCFBooleanTrue });
            }
        }

        /// The window's app, and whether its AXEnhancedUserInterface is on.
        fn app_enhanced_ui(&self) -> Option<(Element, bool)> {
            let app = Element(self.copy("AXParent")?);
            let value = app.copy("AXEnhancedUserInterface");
            // SAFETY: comparing against the CF boolean constant; the copy is released.
            let on = value.is_some_and(|v| unsafe {
                let on = CFEqual(v, kCFBooleanTrue);
                CFRelease(v);
                on
            });
            Some((app, on))
        }
    }
}
