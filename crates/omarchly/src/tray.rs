//! The icon in the bar's tray and its menu (StatusNotifierItem over D-Bus).
//! Without a tray on the desktop it waits quietly for one.

use ksni::menu::StandardItem;
use ksni::{MenuItem, TrayMethods};
use omarchly_core::cli::Command;
use omarchly_core::tray::{TrayItem, TrayState};
use tokio::sync::watch;

struct Icon {
    state: TrayState,
    commands: async_channel::Sender<Command>,
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "omarchly".into()
    }

    fn title(&self) -> String {
        "Omarchly".into()
    }

    fn icon_name(&self) -> String {
        format!("{}-symbolic", omarchly_core::APP_ID)
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "Omarchly".into(), description: self.state.summary().into(), ..Default::default() }
    }

    /// A left click opens the dashboard.
    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.commands.try_send(Command::Dashboard(None));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |i| match i {
            TrayItem::Separator => MenuItem::Separator,
            TrayItem::Action(label, command) => StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.commands.try_send(command.clone());
                }),
                ..Default::default()
            }
            .into(),
        };
        self.state.menu().into_iter().map(item).collect()
    }
}

/// Keeps the icon in step with `want`; None takes it out of the tray.
pub async fn run(mut want: watch::Receiver<Option<TrayState>>, commands: async_channel::Sender<Command>) {
    let mut shown: Option<ksni::Handle<Icon>> = None;
    loop {
        let state = *want.borrow_and_update();
        if shown.as_ref().is_some_and(|h| h.is_closed()) {
            shown = None;
        }
        match (state, &shown) {
            (Some(state), Some(h)) => {
                h.update(|t| t.state = state).await;
            }
            (Some(state), None) => {
                let icon = Icon { state, commands: commands.clone() };
                // The bar may start after Omarchly, so no tray yet is fine.
                match icon.assume_sni_available(true).spawn().await {
                    Ok(h) => shown = Some(h),
                    Err(e) => eprintln!("omarchly: no tray icon: {e}"),
                }
            }
            (None, Some(h)) => {
                h.shutdown().await;
                shown = None;
            }
            (None, None) => {}
        }
        if want.changed().await.is_err() {
            return;
        }
    }
}
