//! The optional menu bar icon (`menubar = false` in init.lua hides it).

use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::{Genie, VERSION, actions};

/// The lamp, 48×36 RGBA (24×18 pt at 2×), black with alpha: a template image macOS tints for light
/// and dark menu bars. Made from `assets/tray.svg`.
const ICON: &[u8] = include_bytes!("../../../assets/tray-48x36.rgba");

pub fn install(app: AppHandle<Genie>) -> Option<Tray> {
    let icon = TrayIcon::rgba(48, 36, ICON.to_vec()).template(true);
    let spec = TraySpec::new("dev.genie.launcher", "Genie", icon).tooltip("Genie").menu(vec![
        TrayItem::Action { id: "version".into(), label: format!("Genie {VERSION}"), enabled: false },
        TrayItem::Separator,
        TrayItem::action("open", "Open Genie"),
        TrayItem::action("welcome", "Welcome to Genie…"),
        TrayItem::Separator,
        TrayItem::action("edit", "Edit Config…"),
        TrayItem::action("reload", "Reload Config"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Genie"),
    ]);
    let result = Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => app.update(|s, _| s.show()),
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => app.update(|s, _| s.show()),
            "welcome" => app.update(|s, _| s.open_welcome()),
            "edit" => actions::edit_config(),
            "reload" => app.relaunch(),
            "quit" => app.quit(),
            _ => {}
        },
        _ => {}
    });
    result.map_err(|err| eprintln!("genie: menu bar icon unavailable: {err}")).ok()
}
