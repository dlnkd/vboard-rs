//! Track the active keyboard layout via KDE's org.kde.keyboard D-Bus service.
//! An unfocused client never receives the layout group on wl_keyboard.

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
