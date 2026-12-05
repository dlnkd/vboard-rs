//! Desktop state over D-Bus: the active keyboard layout (KDE's org.kde.keyboard;
//! an unfocused client never receives the layout group on wl_keyboard) and the
//! light/dark preference (xdg-desktop-portal).

use smithay_client_toolkit::reexports::calloop::channel::Sender;

use crate::Msg;

pub fn watch_layout(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        if let Err(err) = run(&tx) {
            eprintln!("vboard: not tracking KDE layout switches ({err})");
        }
    });
}

fn run(tx: &Sender<Msg>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(&conn, "org.kde.keyboard", "/Layouts", "org.kde.KeyboardLayouts")?;
    let group: u32 = proxy.call("getLayout", &())?;
    let _ = tx.send(Msg::Group(group));
    for signal in proxy.receive_signal("layoutChanged")? {
        if let Ok(group) = signal.body().deserialize::<u32>() {
            if tx.send(Msg::Group(group)).is_err() {
                break;
            }
        }
    }
    Ok(())
}

/// Watch the desktop's light/dark preference (org.freedesktop.appearance color-scheme).
pub fn watch_color_scheme(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        if let Err(err) = run_color_scheme(&tx) {
            eprintln!("vboard: not following the system color scheme ({err})");
        }
    });
}

/// color-scheme: 1 = prefer dark, 2 = prefer light, 0 = no preference.
fn is_dark(value: zbus::zvariant::OwnedValue) -> Option<bool> {
    u32::try_from(value).ok().map(|scheme| scheme == 1)
}

fn run_color_scheme(tx: &Sender<Msg>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    let value: zbus::zvariant::OwnedValue = proxy.call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))?;
    if let Some(dark) = is_dark(value) {
        let _ = tx.send(Msg::SystemDark(dark));
    }
    for signal in proxy.receive_signal("SettingChanged")? {
        let Ok((namespace, key, value)) = signal.body().deserialize::<(String, String, zbus::zvariant::OwnedValue)>() else {
            continue;
        };
        if namespace == "org.freedesktop.appearance" && key == "color-scheme" {
            if let Some(dark) = is_dark(value) {
                if tx.send(Msg::SystemDark(dark)).is_err() {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Show a desktop notification (org.freedesktop.Notifications), off the main thread.
pub fn notify(summary: &'static str, body: &'static str) {
    std::thread::spawn(move || {
        let result = (|| -> zbus::Result<u32> {
            let conn = zbus::blocking::Connection::session()?;
            let proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
            )?;
            let hints: std::collections::HashMap<&str, zbus::zvariant::Value> = std::collections::HashMap::new();
            proxy.call("Notify", &("vboard-rs", 0u32, "input-keyboard-virtual", summary, body, Vec::<&str>::new(), hints, -1i32))
        })();
        if let Err(err) = result {
            eprintln!("vboard: could not show a notification ({err})");
        }
    });
}
