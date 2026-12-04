//! System tray icon (StatusNotifierItem).

use ksni::blocking::{Handle, TrayMethods};
use smithay_client_toolkit::reexports::calloop::channel::Sender;

use crate::config::ThemeChoice;
use crate::Msg;

pub struct Tray {
    pub visible: bool,
    pub suggestions: bool,
    pub function_row: bool,
    pub theme: ThemeChoice,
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
            CheckmarkItem {
                label: "Function row".into(),
                checked: self.function_row,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(Msg::FunctionRow(!tray.function_row));
                }),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Theme".into(),
                submenu: vec![RadioGroup {
                    selected: ThemeChoice::ALL.iter().position(|t| *t == self.theme).unwrap_or(0),
                    select: Box::new(|tray: &mut Self, index| {
                        let _ = tray.tx.send(Msg::Theme(ThemeChoice::ALL[index]));
                    }),
                    options: ["Dark", "Light", "Follow system"]
                        .into_iter()
                        .map(|label| RadioItem { label: label.into(), ..Default::default() })
                        .collect(),
                    ..Default::default()
                }
                .into()],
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

pub fn spawn(tx: Sender<Msg>, visible: bool, suggestions: bool, function_row: bool, theme: ThemeChoice) -> Option<Handle<Tray>> {
    match (Tray { visible, suggestions, function_row, theme, tx }).spawn() {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("vboard: no tray icon ({err})");
            None
        }
    }
}
