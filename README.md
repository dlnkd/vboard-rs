# vboard-rs

A small, fast, mouse-driven on-screen keyboard for **KDE Plasma on Wayland**, written in Rust.
It was inspired by [vboard](https://github.com/archisman-panigrahi/vboard) but is a from-scratch rewrite.

> **AI disclosure:** all of the code in vboard-rs was written by an AI coding assistant (Claude). I designed it, tested it, and use it every day.

![vboard-rs, default dark theme](docs/screenshot.png)

- **About 25 MB of memory, a 3.5 MB binary, and no CPU use while idle.** No GUI toolkit: it talks to Wayland directly and draws with tiny-skia and fontdue.
- **A floating panel you can place anywhere** (wlr layer-shell). It stays on top and never steals focus, and needs no window rules.
- **Hybrid output:**
  - When a text field is focused, text goes through KWin's **input method** (`zwp_input_method_v1`), so any character can be typed regardless of keyboard layout.
  - Shortcuts (Ctrl/Alt/Super + key), Enter, Backspace, Tab, Esc and the arrow keys go through **uinput**. So does everything in apps without text-input support, such as games and XWayland apps.
- **Follows your system layout.** Key labels come from the live XKB keymap, and switching layouts in KDE updates them. Dead keys and AltGr work. Layouts that need the ISO key left of Z (`< >` on German and French) get it, and layouts that use right Alt as AltGr get an AltGr key.
- **Laid out for one pointer.** No right Ctrl or Super (one pointer never needs a second copy), so the space bar is wide. ↑ sits right above ↓, with right Shift beside it. The resize grip takes the bottom-right corner and × the top-right.
- **Word suggestions** ranked by frequency, which learn from what you type. A word stays in the same slot while you keep typing. Only dictionary words are remembered, and nothing is learned in password fields.
- A tray icon (show/hide, settings, About), plus `--toggle`, `--show`, `--hide` and `--quit` for keyboard shortcuts.

## Using it

| Action | How |
|---|---|
| Type a key | Left-click |
| Shifted character | Right-click a key, or arm Shift first |
| Modifiers (Shift, Ctrl, Alt, AltGr, Super) | All work the same way. **Long-press** (half a second) or **right-click** to arm one for the next key only, e.g. right-click Super, then click E for Super+E. Do it **again** to lock it: it stays on, shown with a bright ring. A third time, or a click, turns it off. The key lights up as soon as it's armed or locked, even while you're still holding it |
| Click a modifier | Sends that key on its own, like tapping the physical key: clicking Super opens the launcher. If the modifier is armed or locked, a click turns it off instead |
| Accept a suggestion | Click it; the word is completed and a space added |
| Move | Drag the dotted grip (top right) or any empty space (the border and the gaps between keys), or middle-drag anywhere |
| Resize | Drag the arrow grip in the bottom-right corner; the top-left corner stays put. Keeps keyboard proportions (square keys); for free resizing, right-drag the grip |
| Hide | `×` (top-right corner), the tray icon, or `vboard-rs --toggle` |
| Use another monitor | It opens on the monitor the pointer is on and can't be dragged across. Hide it, move the pointer to the other monitor, and show it again |
| Theme | **Theme** in the tray menu: Dark (default), Light, or Follow system (switches live with KDE's light/dark setting) |
| Function row (F1–F12, Home, End, Del) | Off by default. Toggle **Function row** in the tray menu; the other rows make room for it |

Settings are saved in `~/.config/vboard-rs/config` (position, size, opacity, suggestions, function row, theme, and whether it was showing, which it restores at login; it shows on first run).
Words you've used are saved in `~/.local/share/vboard-rs/learned.txt`.
If a monitor change leaves the saved position or size off-screen, the keyboard moves (and if needed shrinks) to fit.

## Building and installing

Requires a compositor with layer-shell (KWin 6). Building needs Rust 1.89 or newer, a C toolchain, `pkg-config` and the xkbcommon headers:

```sh
sudo dnf install cargo pkgconf-pkg-config libxkbcommon-devel     # Fedora
sudo apt install cargo pkg-config libxkbcommon-dev               # Ubuntu / Debian
sudo pacman -S --needed rust base-devel libxkbcommon            # Arch
```

```sh
./install/install.sh                # build, install to ~/.local, register as KWin's input method
sudo ./install/install.sh --system  # once: udev rule so your user can use /dev/uinput
```

A [release](../../releases) tarball (x86_64) includes a prebuilt binary: unpack it and run the same two commands from inside it. The script uses that binary instead of building, so you don't need Rust. The prebuilt binary needs glibc 2.43 or newer (Fedora 44, Ubuntu/Kubuntu 26.04).

Without the uinput rule, text still types but Enter, Backspace, Tab, Esc, the arrows and shortcuts don't; vboard-rs shows a notification saying so. If KDE Connect or Steam is installed, your user may already have uinput access and the rule changes nothing.

`install.sh` points KWin's `[Wayland] InputMethod` (in `~/.config/kwinrc`) at `vboard-rs.desktop` and enables the virtual keyboard.
From then on, KWin starts vboard-rs at login and restarts it if it exits unexpectedly.
After `vboard-rs --quit` it stays stopped until you log out and back in.
System Settings → Keyboard → Virtual Keyboard switches between vboard-rs and other on-screen keyboards (choosing vboard-rs there also starts it again).

Run `vboard-rs` by hand (without KWin) and it still works, but through uinput only.

### Uninstalling

```sh
./install/install.sh --uninstall                # stop it, remove it, give KWin's input method back
sudo ./install/install.sh --system --uninstall  # remove the uinput rule
```

Your settings (`~/.config/vboard-rs`) and learned words (`~/.local/share/vboard-rs/learned.txt`) are kept; delete those two paths to remove everything.

## Layout of the code

| File | What it does |
|---|---|
| `src/main.rs` | Command-line options, single-instance hand-off, starts the app |
| `src/app.rs` | Wayland setup, pointer input, moving and resizing, key repeat, drawing; hands what `typing.rs` returns to `sink.rs` |
| `src/sink.rs` | Where output goes: the input method when a text field is focused, uinput otherwise, including the fallback for clients that silently drop input-method text |
| `src/typing.rs` | What a click types: modifiers, Caps, the word being typed, accepted suggestions, what gets learned. No Wayland, so it's tested directly |
| `src/keymap.rs` | Live XKB keymap: labels, character → keystrokes, dead-key composition, whether the layout needs the ISO key |
| `src/layout.rs` | Key grid: optional function row plus rows laid out for one pointer, with the ISO and AltGr keys when needed; 15 units wide. Also where every key, suggestion and grip sits on the panel, and resize sizes |
| `src/modifiers.rs` | One-shot and locked modifiers (cycled by long press or right-click) |
| `src/predict.rs` | Frequency-ranked suggestions and learning |
| `src/render.rs` | Rounded rectangles, icons, glyph cache |
| `src/uinput.rs` | Virtual keyboard device |
| `src/tray.rs` | Tray icon and menu; About dialog via kdialog |
| `src/kde.rs` | KDE layout and light/dark tracking, notifications |
| `src/ipc.rs` | Single-instance socket for `--toggle`, `--show`, `--hide`, `--quit` |
| `src/config.rs` | Settings file |
| `data/words.txt` | Word list with frequencies, for suggestions |
| `install/` | `install.sh` (install and register with KWin), the uinput udev rule, `package.sh` (release tarball) |

`vboard-rs --render-png FILE [dark|light] [typed-word]` draws the keyboard with default settings to a PNG; `docs/screenshot.png` is `--render-png docs/screenshot.png dark hel`.

`cargo test` round-trips every character through real XKB layouts: US, US-International, German (with and without dead keys), French, Swedish, Russian, and multi-layout setups, each with Caps Lock on and off. It also checks which layouts get the ISO key, and clicks through `src/typing.rs` on real layouts: Shift and its lock, Caps, Ctrl shortcuts, AltGr, Backspace, dead keys, suggestions, and what gets learned.

## Credits

- `data/words.txt` comes from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave (English 50k list, built from OpenSubtitles), licensed **CC BY-SA 4.0**. It has been filtered against the Hunspell en_US dictionary, and common contractions were added.
- Inspired by [vboard](https://github.com/archisman-panigrahi/vboard) by mdev588 and Archisman Panigrahi. No code from it is used.

## License

The code is licensed under the [MIT License](LICENSE). `data/words.txt` stays under its own license, CC BY-SA 4.0 (see Credits).
