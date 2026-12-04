//! System tray icon (StatusNotifierItem).

use ksni::blocking::{Handle, TrayMethods};
use smithay_client_toolkit::reexports::calloop::channel::Sender;

use crate::Msg;

pub struct Tray {
    pub visible: bool,
    pub suggestions: bool,
    tx: Sender<Msg>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "vboard-rs".into()
    }
    fn title(&self) -> String {
        "vboard".into()
    }
    fn icon_name(&self) -> String {
        "input-keyboard-virtual".into()
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Msg::Toggle);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: if self.visible { "Hide" } else { "Show" }.into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(Msg::Toggle);
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Word suggestions".into(),
                checked: self.suggestions,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(Msg::Suggestions(!tray.suggestions));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(Msg::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn spawn(tx: Sender<Msg>, visible: bool, suggestions: bool) -> Option<Handle<Tray>> {
    match (Tray { visible, suggestions, tx }).spawn() {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("vboard: no tray icon ({err})");
            None
        }
    }
}
