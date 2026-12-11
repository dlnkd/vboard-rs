# vboard-rs

A small, fast on-screen keyboard for **KDE Plasma on Wayland**, written in Rust.

It is designed to be used with a **mouse**. If you use a touch screen, your feedback is welcome: please [open an issue](../../issues).

It was inspired by [vboard](https://github.com/archisman-panigrahi/vboard), but it is a new program and shares no code with it.

> **AI disclosure:** all of the code in vboard-rs was written by an AI coding assistant (Claude). I designed and tested it.

![vboard-rs, default dark theme](docs/screenshot.png)

## Features

- **Light on resources:** about 25 MB of memory, a 3.5 MB binary, and no CPU use when idle. It uses no GUI toolkit. It talks to Wayland directly and draws with tiny-skia and fontdue.
- **A floating panel.** You can place it anywhere. It stays on top, never takes focus away from your app, and needs no window rules.
- **Two ways to send keys:**
  - When a text field has focus, text goes through KWin's **input method** (`zwp_input_method_v1`). This way it can type any character, whatever your keyboard layout is.
  - Shortcuts (Ctrl, Alt or Super + a key), Enter, Backspace, Tab, Esc and the arrow keys go through **uinput**. So does all typing in apps that don't support text input, such as games and XWayland apps.
- **Follows your system layout.** Key labels come from your current XKB keymap, and they change when you switch layouts in KDE. Dead keys and AltGr work. Layouts that need the extra key left of Z (`< >` on German and French keyboards) get it. Layouts that use right Alt as AltGr get an AltGr key.
- **Made for one pointer.** With one mouse pointer you never need two copies of a key, so there is no right Ctrl or right Super. This leaves room for a wide space bar. ↑ is directly above ↓, with right Shift next to it. The resize grip is in the bottom-right corner and × is in the top-right corner.
- **Word suggestions,** ranked by how common the word is. They learn from what you type. A word stays in the same place while you keep typing. Only dictionary words are learned, and nothing is learned in password fields.
- **Next-word suggestions.** After a word and a space, it suggests words that often come next: after "how", it suggests "to", "many" and "much". It also learns which words you type after which.
- **A tray icon** (show or hide, settings, About). You can also bind `--toggle`, `--show`, `--hide` and `--quit` to keyboard shortcuts.

## How to use it

| To do this | Do this |
|---|---|
| Type a key | Left-click it. |
| Type a shifted character | Right-click the key, or arm Shift first. |
| Use a modifier (Shift, Ctrl, Alt, AltGr, Super) | All modifiers work the same way. **Long-press** (half a second) or **right-click** it to arm it for the next key only. For example, right-click Super, then click E to send Super+E. Do it **again** to lock it: it stays on and shows a bright ring. Do it a third time, or click it, to turn it off. The key lights up as soon as it is armed or locked, even while you are still holding the button. |
| Send a modifier on its own | Click it. This works like pressing the real key, so clicking Super opens the launcher. If the modifier is armed or locked, a click turns it off instead. |
| Accept a suggestion | Click it. The word is completed and a space is added. If you then type `.` `,` `!` `?` `;` or `:`, the space is removed, so you get "hello." and not "hello .". |
| Accept a next word | After a word and a space, the strip shows words that often come next. Click one to type it and a space. Punctuation, Enter or Backspace clears them. |
| Move the keyboard | Drag the dotted grip (top right) or any empty space (the border and the gaps between keys). You can also drag anywhere with the middle mouse button. |
| Resize the keyboard | Drag the arrow grip in the bottom-right corner. The top-left corner stays in place, and the keys stay square. To resize freely, drag the grip with the right mouse button. |
| Hide the keyboard | Click `×` (top-right corner), use the tray icon, or run `vboard-rs --toggle`. |
| Use another monitor | The keyboard opens on the monitor where the pointer is, and you can't drag it to another monitor. Hide it, move the pointer to the other monitor, then show it again. |
| Change the theme | Open **Theme** in the tray menu: Dark (default), Light, or Follow system. Follow system changes along with KDE's light or dark setting. |
| Show the function row (F1–F12, Home, End, Del) | It is off by default. Turn on **Function row** in the tray menu. The other rows get smaller to make room. |

Settings are saved in `~/.config/vboard-rs/config`: position, size, opacity, suggestions, function row, theme, and whether the keyboard was showing. If it was showing when you logged out, it shows again at login. It always shows the first time it runs.

Words you have typed are saved in `~/.local/share/vboard-rs/learned.txt`, and pairs of words you typed one after the other in `learned_next.txt` in the same folder.

If a monitor change puts the saved position or size off the screen, the keyboard moves back onto the screen, and gets smaller if needed.

## Installing

You need KDE Plasma 6 (KWin 6).

### From a release (no Rust needed)

Each [release](../../releases) has an x86_64 tarball with a ready-made binary. Unpack it and run these two commands inside the unpacked folder:

```sh
sudo ./install/install.sh --system  # once: lets your user use /dev/uinput (udev rule)
./install/install.sh                # installs to ~/.local and sets vboard-rs as KWin's input method
```

The binary needs glibc 2.43 or newer, for example Fedora 44, Ubuntu or Kubuntu 26.04, or Arch. On older systems, build from source.

### From source

Building needs Rust 1.89 or newer, a C compiler, `pkg-config` and the xkbcommon headers:

```sh
sudo dnf install cargo pkgconf-pkg-config libxkbcommon-devel     # Fedora
sudo apt install cargo pkg-config libxkbcommon-dev               # Ubuntu / Debian
sudo pacman -S --needed rust base-devel libxkbcommon            # Arch
```

Then run the same two commands from the source folder. `install.sh` builds the program first.

### What the install does

`install.sh --system` adds a udev rule that lets your user use `/dev/uinput`. Without it, letters still type, but Enter, Backspace, Tab, Esc, the arrow keys and shortcuts don't, and vboard-rs shows a notification about it. These keys start working as soon as the rule is installed. You don't need to log out. If KDE Connect or Steam is installed, your user may already have access to uinput, and the rule changes nothing.

`install.sh` sets KWin's `[Wayland] InputMethod` (in `~/.config/kwinrc`) to `vboard-rs.desktop` and turns on the virtual keyboard. After that:

- KWin starts vboard-rs when you log in, and restarts it if it crashes.
- After `vboard-rs --quit`, it stays closed until you log out and back in.
- In System Settings → Keyboard → Virtual Keyboard, you can switch between vboard-rs and other on-screen keyboards. Choosing vboard-rs there also starts it again.

You can also start `vboard-rs` by hand, without KWin. It still works, but it sends everything through uinput.

### Uninstalling

```sh
./install/install.sh --uninstall                # stops and removes vboard-rs, gives KWin's input method back
sudo ./install/install.sh --system --uninstall  # removes the uinput rule
```

This keeps your settings (`~/.config/vboard-rs`) and learned words (`learned.txt` and `learned_next.txt` in `~/.local/share/vboard-rs`). Delete `~/.config/vboard-rs` and `~/.local/share/vboard-rs` to remove everything.

## Layout of the code

| File | What it does |
|---|---|
| `src/main.rs` | Command-line options; passes commands to an instance that is already running; starts the app |
| `src/app.rs` | Wayland setup, pointer input, moving and resizing, key repeat, drawing. Passes the output of `typing.rs` to `sink.rs` |
| `src/sink.rs` | Decides where output goes: the input method when a text field has focus, uinput otherwise. Includes the fallback for apps that drop input-method text without an error |
| `src/typing.rs` | Decides what a click types: modifiers, Caps Lock, the current word, accepted suggestions, and what gets learned. It has no Wayland code, so it can be tested directly |
| `src/keymap.rs` | The current XKB keymap: key labels, which keystrokes type a character, dead keys, and whether the layout needs the extra key left of Z |
| `src/layout.rs` | The key grid: the optional function row and the other rows, with the extra key and AltGr when needed; 15 units wide. Also where each key, suggestion and grip is on the panel, and the sizes for resizing |
| `src/modifiers.rs` | Armed and locked modifiers (changed by long-press or right-click) |
| `src/predict.rs` | Word suggestions ranked by frequency, next-word suggestions, and learning |
| `src/render.rs` | Rounded rectangles, icons, glyph cache |
| `src/uinput.rs` | The virtual keyboard device. If it can't be opened, it tries again when a key needs it |
| `src/tray.rs` | Tray icon and menu; About dialog (with kdialog) |
| `src/kde.rs` | Follows KDE's keyboard layout and light or dark setting; sends notifications |
| `src/ipc.rs` | Socket that makes sure only one copy runs, and handles `--toggle`, `--show`, `--hide`, `--quit` |
| `src/config.rs` | Settings file |
| `data/words.txt` | Word list with frequencies, for suggestions |
| `data/next.txt` | Up to five common next words for each word, for next-word suggestions |
| `tools/build_next.py` | Builds `data/next.txt` from Tatoeba's English sentences |
| `install/` | `install.sh` (installs and registers with KWin), the uinput udev rule, and `package.sh` (builds the release tarball) |

`vboard-rs --render-png FILE [dark|light] [typed-word]` draws the keyboard with default settings to a PNG file. `docs/screenshot.png` was made with `--render-png docs/screenshot.png dark hel`.

`cargo test` types every character through real XKB layouts and checks the result: US, US-International, German (with and without dead keys), French, Swedish, Russian, and setups with more than one layout, each with Caps Lock on and off. It also checks which layouts get the extra key left of Z. Finally, it simulates clicks through `src/typing.rs` on real layouts: Shift and Shift lock, Caps Lock, Ctrl shortcuts, AltGr, Backspace, dead keys, suggestions, and what gets learned.

## Credits

- `data/words.txt` comes from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave (the English 50k list, made from OpenSubtitles). It is licensed **CC BY-SA 4.0**. It was filtered against the Hunspell en_US dictionary, and common contractions were added.
- `data/next.txt` was made from the English sentences of [Tatoeba](https://tatoeba.org), licensed **CC BY 2.0 FR**. It counts which words come after which. Proper nouns were left out (Tatoeba uses "Tom" and "Mary" in many sentences), except days, months and languages. `tools/build_next.py` rebuilds it from the [download](https://tatoeba.org/en/downloads).
- Inspired by [vboard](https://github.com/archisman-panigrahi/vboard) by mdev588 and Archisman Panigrahi. No code from it is used.

## License

The code is licensed under the [MIT License](LICENSE). The data files keep their own licenses (see Credits): `data/words.txt` is CC BY-SA 4.0 and `data/next.txt` is CC BY 2.0 FR.
