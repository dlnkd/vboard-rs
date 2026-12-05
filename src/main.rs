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
mod typing;
mod uinput;

pub enum Msg {
    Toggle,
    Show,
    Hide,
    Quit,
    Suggestions(bool),
    FunctionRow(bool),
    Theme(config::ThemeChoice),
    /// The desktop switched between dark (true) and light (false).
    SystemDark(bool),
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
        Some("--render-png") => {
            // Hidden: draw the keyboard (default settings) to a PNG, e.g. for the README.
            let mut args = std::env::args().skip(2);
            let Some(path) = args.next() else {
                eprintln!("usage: vboard-rs --render-png FILE [dark|light] [typed-word]");
                std::process::exit(2);
            };
            let theme = args.next().and_then(|t| config::ThemeChoice::parse(&t)).unwrap_or(config::ThemeChoice::Dark);
            let word = args.next().unwrap_or_default();
            std::process::exit(if app::render_png(&path, theme, &word) { 0 } else { 1 });
        }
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
        let ok = app::run(app::Mode::Keyboard { force_visible: false });
        std::process::exit(if ok { 0 } else { 1 });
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

    if !app::run(app::Mode::Keyboard { force_visible: command == Some("show") }) {
        std::process::exit(1);
    }
}
