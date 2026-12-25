//! The tray menu: what it says and does in each state.

use crate::cli::{Command, Switch};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayState {
    /// The overlay is on screen (not hidden or folded to its bar).
    pub visible: bool,
    /// Left out of screen shares.
    pub undetectable: bool,
    /// A session is running, paused or not.
    pub session: bool,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrayItem {
    Separator,
    Action(&'static str, Command),
}

impl TrayState {
    /// One line on what Omarchly is doing, for the tooltip.
    pub fn summary(&self) -> &'static str {
        match (self.session, self.paused) {
            (true, true) => "Session paused",
            (true, false) => "Listening",
            _ => "Not listening",
        }
    }

    pub fn menu(&self) -> Vec<TrayItem> {
        use TrayItem::{Action, Separator};
        let mut items = vec![if self.visible { Action("Hide Omarchly", Command::Hide) } else { Action("Show Omarchly", Command::Show) }];
        items.push(if self.undetectable {
            Action("Make detectable", Command::Detectable(Switch::On))
        } else {
            Action("Make undetectable", Command::Detectable(Switch::Off))
        });
        items.push(Separator);
        if self.session {
            items.push(if self.paused { Action("Resume listening", Command::Pause(Switch::Off)) } else { Action("Pause session", Command::Pause(Switch::On)) });
            items.push(Action("Stop session", Command::Listen(Switch::Off)));
        } else {
            items.push(Action("Start session", Command::Listen(Switch::On)));
        }
        items.push(Action("View sessions", Command::Dashboard(Some("home".into()))));
        items.push(Separator);
        items.push(Action("Settings", Command::Settings));
        items.push(Action("Quit", Command::Quit));
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(s: TrayState, label: &str) -> Option<Command> {
        s.menu().into_iter().find_map(|i| match i {
            TrayItem::Action(l, c) if l == label => Some(c),
            _ => None,
        })
    }

    #[test]
    fn the_menu_offers_the_opposite_of_the_current_state() {
        let idle = TrayState::default();
        assert_eq!(command(idle, "Show Omarchly"), Some(Command::Show));
        assert_eq!(command(idle, "Make undetectable"), Some(Command::Detectable(Switch::Off)));
        assert_eq!(command(idle, "Start session"), Some(Command::Listen(Switch::On)));
        assert_eq!(command(idle, "Stop session"), None);
        assert_eq!(command(idle, "Pause session"), None);

        let live = TrayState { visible: true, undetectable: true, session: true, paused: false };
        assert_eq!(command(live, "Hide Omarchly"), Some(Command::Hide));
        assert_eq!(command(live, "Make detectable"), Some(Command::Detectable(Switch::On)));
        assert_eq!(command(live, "Pause session"), Some(Command::Pause(Switch::On)));
        assert_eq!(command(live, "Stop session"), Some(Command::Listen(Switch::Off)));
        assert_eq!(command(TrayState { paused: true, ..live }, "Resume listening"), Some(Command::Pause(Switch::Off)));
        assert_eq!(live.summary(), "Listening");
    }
}
