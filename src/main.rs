//! vboard-rs: a small, mouse-driven on-screen keyboard for KDE Plasma (Wayland).

mod app;
mod config;
mod ipc;
mod kde;
mod keymap;
mod layout;
mod modifiers;
mod predict;
mod render;
mod tray;
mod uinput;

pub enum Msg {
    Toggle,
    Show,
    Hide,
    Quit,
    Suggestions(bool),
    FunctionRow(bool),
    Group(u32),
}

const USAGE: &str = "Usage: vboard-rs [--toggle | --show | --hide | --quit]\n\
With no option, starts the keyboard (or shows it if already running).";

fn main() {
    let arg = std::env::args().nth(1);
    let command = match arg.as_deref() {
        None => None,
        Some("--toggle") => Some("toggle"),
        Some("--show") => Some("show"),
        Some("--hide") => Some("hide"),
        Some("--quit") => Some("quit"),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return;
        }
        Some(other) => {
            eprintln!("vboard-rs: unknown option {other}\n{USAGE}");
            std::process::exit(2);
        }
    };

    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        // Launched by KWin as the input method: take over from any manual
        // instance, and follow the saved visibility rather than --show.
        let _ = ipc::send("quit");
        std::thread::sleep(std::time::Duration::from_millis(200));
        app::run(false);
        return;
    }

    if let Some(command) = command {
        match ipc::send(command) {
            Ok(true) => return,
            _ if command == "toggle" || command == "show" => {} // not running: start it
            _ => {
                eprintln!("vboard-rs is not running");
                std::process::exit(1);
            }
        }
    } else if matches!(ipc::send("show"), Ok(true)) {
        return;
    }

    app::run(command == Some("show"));
}
