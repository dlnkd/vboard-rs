//! Single instance + `--toggle/--show/--hide` over a Unix socket.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

use smithay_client_toolkit::reexports::calloop::channel::Sender;

use crate::Msg;

fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("vboard-rs.sock")
}

/// Send a command to the running instance. Ok(false) if none is running.
pub fn send(command: &str) -> std::io::Result<bool> {
    match UnixStream::connect(socket_path()) {
        Ok(mut stream) => {
            stream.write_all(command.as_bytes())?;
            stream.write_all(b"\n")?;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Listen for commands on a background thread.
pub fn listen(tx: Sender<Msg>) {
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("vboard: could not listen on {}: {err}", path.display());
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_err() {
                continue;
            }
            let msg = match line.trim() {
                "toggle" => Msg::Toggle,
                "show" => Msg::Show,
                "hide" => Msg::Hide,
                "quit" => Msg::Quit,
                _ => continue,
            };
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
}
