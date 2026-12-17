//! Commands: macOS session and power controls, and Genie's own.

use crate::{Action, Fuzzy, Icon, Item, Provider, Query, SystemCommand, Tier};

#[derive(Default)]
pub struct System {
    fuzzy: Fuzzy,
}

struct Command {
    title: &'static str,
    subtitle: &'static str,
    symbol: &'static str,
    /// Other words people type for it ("reboot" for Restart).
    aliases: &'static [&'static str],
    section: &'static str,
    action: Action,
}

const COMMANDS: &[Command] = &[
    Command { title: "Lock Screen", subtitle: "", symbol: "lock", aliases: &["lock"], section: "System", action: Action::System(SystemCommand::LockScreen) },
    Command { title: "Start Screen Saver", subtitle: "", symbol: "display", aliases: &["screensaver"], section: "System", action: Action::System(SystemCommand::ScreenSaver) },
    Command { title: "Sleep", subtitle: "", symbol: "moon", aliases: &["suspend"], section: "System", action: Action::System(SystemCommand::Sleep) },
    Command { title: "Empty Trash", subtitle: "", symbol: "trash", aliases: &["empty trash", "trash", "empty bin", "bin", "clear trash"], section: "System", action: Action::System(SystemCommand::EmptyTrash) },
    Command { title: "Restart…", subtitle: "", symbol: "restart", aliases: &["reboot", "restart"], section: "System", action: Action::System(SystemCommand::Restart) },
    Command { title: "Shut Down…", subtitle: "", symbol: "power", aliases: &["shutdown", "power off", "turn off"], section: "System", action: Action::System(SystemCommand::ShutDown) },
    Command { title: "Log Out…", subtitle: "", symbol: "logout", aliases: &["logout", "sign out"], section: "System", action: Action::System(SystemCommand::LogOut) },
    Command { title: "Create Go Link", subtitle: "go/name → a URL", symbol: "plus", aliases: &["new go link", "golink", "add go link"], section: "Genie", action: Action::CreateGoLink(String::new()) },
    Command { title: "Clipboard History", subtitle: "", symbol: "clipboard", aliases: &["clipboard", "paste", "copied"], section: "Genie", action: Action::ShowClipboard },
    Command { title: "Clear Clipboard History", subtitle: "", symbol: "trash", aliases: &["clear clipboard", "forget clipboard"], section: "Genie", action: Action::ClearClipboard },
    Command { title: "Clear Query History", subtitle: "", symbol: "trash", aliases: &["clear history", "forget history", "clear search history"], section: "Genie", action: Action::ClearQueryHistory },
    Command { title: "Welcome to Genie", subtitle: "Shortcut, login, menu bar, permissions", symbol: "welcome", aliases: &["setup", "onboarding", "settings", "preferences"], section: "Genie", action: Action::ShowWelcome },
    Command { title: "Edit Genie Config", subtitle: "init.lua", symbol: "gear", aliases: &["config", "init.lua"], section: "Genie", action: Action::EditConfig },
    Command { title: "Reload Genie Config", subtitle: "", symbol: "reload", aliases: &[], section: "Genie", action: Action::ReloadConfig },
    Command { title: "Quit Genie", subtitle: "", symbol: "quit", aliases: &["exit"], section: "Genie", action: Action::Quit },
];

impl Provider for System {
    fn name(&self) -> &'static str {
        "system"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let pattern = Fuzzy::pattern(query.text);
        for command in COMMANDS {
            let best = std::iter::once(command.title)
                .chain(command.aliases.iter().copied())
                .filter_map(|name| self.fuzzy.score(&pattern, query.text, name))
                .max();
            let Some(score) = best else { continue };
            out.push(Item {
                id: format!("command:{}", command.title),
                title: command.title.into(),
                subtitle: command.subtitle.into(),
                section: command.section.into(),
                icon: Icon::Symbol(command.symbol),
                action: command.action.clone(),
                tier: Tier::Match,
                score,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(text: &str) -> Option<String> {
        let mut out = Vec::new();
        System::default().query(&Query::new(text), &mut out);
        out.into_iter().max_by_key(|i| i.score).map(|i| i.title)
    }

    #[test]
    fn finds_commands_by_name_and_alias() {
        assert_eq!(top("lock").as_deref(), Some("Lock Screen"));
        assert_eq!(top("reboot").as_deref(), Some("Restart…"));
        assert_eq!(top("shutdown").as_deref(), Some("Shut Down…"));
        assert_eq!(top("screen saver").as_deref(), Some("Start Screen Saver"));
        assert_eq!(top("quit genie").as_deref(), Some("Quit Genie"));
    }
}
