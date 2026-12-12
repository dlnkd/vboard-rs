# vboard-rs

A small, fast on-screen keyboard for **KDE Plasma on Wayland**, written in Rust.

It works with a **mouse** or a **touch screen**. It was designed for a mouse, and touch support is new, so feedback from touch screen users is welcome: please [open an issue](../../issues).

It was inspired by [vboard](https://github.com/archisman-panigrahi/vboard), but it is a separate program.

> **AI disclosure:** all of the code in vboard-rs was written by an AI coding assistant (Claude). I designed and tested it.

![vboard-rs, default dark theme](docs/screenshot.png)

## Features

- **Light on resources:** about 25 MB of memory, a 3.4 MB binary, and no CPU use when idle. It uses no GUI toolkit: it talks to Wayland directly and draws with tiny-skia and fontdue.
- **A floating panel** you can place anywhere. It stays on top, never takes focus from your app, and needs no window rules.
- **Two ways to send keys:**
  - When a text field has focus, text goes through KWin's **input method** (`zwp_input_method_v1`), if vboard-rs is KWin's virtual keyboard (see [What the install does](#what-the-install-does)). This way it can type any character, whatever your layout.
  - Shortcuts (Ctrl, Alt or Super + a key), Enter, Backspace, Tab, Esc and the arrow keys are sent as **key presses**, like a real keyboard's. So is all typing in apps that don't support text input, such as games and XWayland apps. Key presses go through KWin's fake-input protocol, so no special permissions are needed. On other compositors they go through `/dev/uinput` instead.
- **Follows your system layout.** Key labels come from your current XKB keymap, and they change when you switch layouts in KDE. Dead keys and AltGr work. Layouts that need the extra key left of Z (`< >` on German and French keyboards) get it. Layouts that use right Alt as AltGr get an AltGr key.
- **Made for one pointer.** One pointer never needs two copies of a key, so there is no right Ctrl or right Super, and the space bar is wide. ↑ is directly above ↓, with right Shift next to it. The resize grip is in the bottom-right corner and × is in the top-right corner.
- **Word suggestions,** ranked by how common the word is and by what you type. A suggestion keeps its place while you keep typing, so it doesn't move away from the pointer.
- **Next-word suggestions.** After a word and a space, it shows words that often come next, such as "to", "many" and "much" after "how". It also learns which words you type after which.
- Only dictionary words are learned, and nothing is learned in password fields.
- **A tray icon** (show or hide, settings, About). You can also bind `--toggle`, `--show`, `--hide` and `--quit` to keyboard shortcuts.

## How to use it

| To do this | Do this |
|---|---|
| Type a key | Left-click it. |
| Type a shifted character | Right-click the key, or arm Shift first (see the next row). |
| Use a modifier (Shift, Ctrl, Alt, AltGr, Super) | All modifiers work the same way. **Long-press** (half a second) or **right-click** it to arm it for the next key only: right-click Super, then click E, to send Super+E. Do it **again** to lock it (it shows a bright ring). Do it a third time, or click it, to turn it off. |
| Send a modifier on its own | Click it, as you would press the real key: clicking Super opens the launcher. If the modifier is armed or locked, a click turns it off instead. |
| Accept a suggestion | Click it. It types the rest of the word and a space. If you then type `.` `,` `!` `?` `;` or `:`, the space is removed: you get "hello." and not "hello .". |
| Accept a next word | After a word and a space, click one of the words in the strip. It types the word and a space, like a suggestion. Punctuation, Enter or Backspace clears the strip. |
| Move the keyboard | Drag the dotted grip (top right) or any empty space (the border and the gaps between keys), or drag anywhere with the middle mouse button. |
| Resize the keyboard | Drag the arrow grip in the bottom-right corner. The top-left corner stays in place, and the keys stay square. To resize freely, drag the grip with the right mouse button. |
| Hide the keyboard | Click `×` (top-right corner), use the tray icon, or run `vboard-rs --toggle`. |
| Use another monitor | The keyboard opens on the monitor with the pointer, and can't be dragged to another one. Hide it, move the pointer to the other monitor, and show it again. |
| Change the theme | Open **Theme** in the tray menu: Dark (default), Light, or Follow system (follows KDE's light or dark setting). |
| Show the function row (F1–F12, Home, End, Del) | Turn on **Function row** in the tray menu (off by default). The other rows get smaller to make room. |

**On a touch screen,** a tap works like a left-click, a long press like a long press, and dragging with a finger like dragging with the left button. There is no right-click, so arm Shift (long-press it) to type a shifted character. One finger is followed at a time.

Settings are saved in `~/.config/vboard-rs/config`: position, size, opacity, suggestions, function row, theme, and whether the keyboard was showing. If it was showing when you logged out, it shows again at login. It always shows the first time it runs.

What it learns is saved in `~/.local/share/vboard-rs`: words you type in `learned.txt`, and pairs of words in `learned_next.txt`.

If a monitor change leaves the keyboard off the screen, it moves back onto the screen, and gets smaller if needed.

## Installing

You need **KDE Plasma 6 in a Wayland session** (the default since Plasma 6.0). To check, open System Settings → About this System, or run `kinfo` in a terminal: **KDE Plasma Version** should start with 6, and **Graphics Platform** should say Wayland.

Tested on Fedora 45 (KDE Plasma Desktop), openSUSE Tumbleweed, Arch Linux and Kubuntu 26.04, and on the Steam Deck in desktop mode (SteamOS 3.9, with the touch screen), with Plasma 6.6 to 6.8. Other distributions with Plasma 6 on Wayland should work too. Plasma 5 (for example Kubuntu 24.04) is not supported.

### On Arch Linux

`packaging/arch/` has a PKGBUILD that builds the latest release and installs it with pacman:

```sh
sudo pacman -S --needed git base-devel
git clone https://github.com/dlnkd/vboard-rs
cd vboard-rs/packaging/arch
makepkg -si
```

Then choose vboard-rs in System Settings → Keyboard → Virtual Keyboard. To remove it, run `sudo pacman -R vboard-rs`.

### From a release (no Rust needed)

Each [release](../../releases) has an x86_64 tarball with a ready-made binary. Unpack it, and run this command in the unpacked folder:

```sh
./install/install.sh   # installs to ~/.local; see "What the install does" below
```

The binary needs glibc 2.43 or newer: for example Fedora 44 or newer, Ubuntu or Kubuntu 26.04, openSUSE Tumbleweed, or Arch. On older systems, build from source.

### From source

Building needs Rust 1.89 or newer, a C compiler (Rust uses it to link the program), `pkg-config` and the xkbcommon development package:

```sh
sudo dnf install cargo pkgconf-pkg-config libxkbcommon-devel     # Fedora
sudo apt install cargo pkg-config libxkbcommon-dev               # Ubuntu / Debian
sudo zypper install cargo gcc pkgconf-pkg-config libxkbcommon-devel   # openSUSE
sudo pacman -S --needed rust base-devel libxkbcommon            # Arch
```

Debian 13's packaged Rust (1.85) is too old. A newer one is in `trixie-backports`, or you can install Rust with [rustup](https://rustup.rs).

Then run the same command in the source folder. `install.sh` builds the program first.

### What the install does

`install.sh` copies the program and its word lists to `~/.local`, and installs `vboard-rs.desktop`, which asks KWin for its fake-input protocol. It doesn't change your keyboard layout or how your real keyboard types.

KWin has one **virtual keyboard** slot (System Settings → Keyboard → Virtual Keyboard). On-screen keyboards use it, and so do input methods such as Fcitx5 and IBus. vboard-rs works best in that slot, but it doesn't need it:

- **If the slot is empty** (None), still has your distribution's default, or already has vboard-rs, `install.sh` puts vboard-rs there. KWin then starts vboard-rs when you log in and restarts it if it crashes. After `vboard-rs --quit`, it stays closed until you log out and back in.
- **If you chose something else for the slot**, such as Fcitx5 or Maliit, `install.sh` leaves it alone. vboard-rs then starts at login from `~/.config/autostart` and types everything as key presses.
- To keep the slot free even when it's empty, run `./install/install.sh --no-input-method`.

What you lose without the slot: vboard-rs can't tell when you are in a password field, so it doesn't pause learning there (it learns only dictionary words, but a password made of words could be learned). It also can't tell when you move to another text field, so a suggestion can carry over from the last one. Everything else works the same.

You can change this later in System Settings → Keyboard → Virtual Keyboard: choose vboard-rs to put it in the slot, or choose something else to give the slot back. If you give it back, run `install.sh` again so that vboard-rs still starts at login.

#### Only if key presses don't work

If KWin doesn't give vboard-rs its fake-input protocol (on another compositor, for example), vboard-rs uses `/dev/uinput`, which needs a udev rule. vboard-rs shows a notification when this is the case: letters still type, but Enter, Backspace, Tab, Esc, the arrow keys and shortcuts don't. Install the rule with:

```sh
sudo ./install/install.sh --system   # lets your user use /dev/uinput
```

The keys work right away, without logging out.

### Uninstalling

```sh
./install/install.sh --uninstall                # stops and removes vboard-rs; empties the virtual keyboard slot if vboard-rs was in it
sudo ./install/install.sh --system --uninstall  # removes the uinput rule, if you installed it
```

Your settings and learned words are kept. To remove them too, delete `~/.config/vboard-rs` and `~/.local/share/vboard-rs`.

## Layout of the code

| File | What it does |
|---|---|
| `src/main.rs` | Command-line options; passes commands to a running instance; starts the app |
| `src/app.rs` | Wayland setup, pointer input, moving and resizing, key repeat, drawing. Passes the output of `typing.rs` to `sink.rs` |
| `src/sink.rs` | Decides where output goes: the input method when a text field has focus, key presses otherwise. Includes the fallbacks for apps that silently drop or ignore input-method requests |
| `src/typing.rs` | Decides what a click types: modifiers, Caps Lock, the current and previous word, accepted suggestions, and what gets learned. It has no Wayland code, so it can be tested directly |
| `src/keymap.rs` | The current XKB keymap: key labels, which keystrokes type a character, dead keys, and whether the layout needs the extra key left of Z |
| `src/layout.rs` | The key grid: the optional function row and the other rows, with the extra key and AltGr when needed; 15 units wide. Also where each key, suggestion and grip is on the panel, and the sizes for resizing |
| `src/modifiers.rs` | Armed and locked modifiers (changed by long-press or right-click) |
| `src/predict.rs` | Word suggestions ranked by frequency, next-word suggestions, and learning |
| `src/render.rs` | Rounded rectangles, icons, glyph cache |
| `src/keys.rs` | Sends key presses through KWin's fake-input protocol, or through `uinput.rs` if KWin doesn't offer it |
| `src/uinput.rs` | Virtual keyboard device through `/dev/uinput`. If it can't be opened, it tries again when a key needs it |
| `src/tray.rs` | Tray icon and menu; About dialog (with kdialog) |
| `src/kde.rs` | Follows KDE's keyboard layout and light or dark setting; sends notifications |
| `src/ipc.rs` | Socket that makes sure only one copy runs, and handles `--toggle`, `--show`, `--hide`, `--quit` |
| `src/config.rs` | Settings file |
| `data/words.txt` | Word list with frequencies, for suggestions |
| `data/next.txt` | Up to five common next words for each word |
| `tools/build_next.py` | Builds `data/next.txt` from Tatoeba's English sentences |
| `packaging/arch/` | PKGBUILD for Arch Linux (system-wide install with pacman) |
| `install/` | `install.sh` (installs and registers with KWin), the optional uinput udev rule, and `package.sh` (builds the release tarball) |

`vboard-rs --render-png FILE [dark|light] [typed-word]` draws the keyboard with default settings to a PNG file. `docs/screenshot.png` was made with `--render-png docs/screenshot.png dark hel`.

`cargo test` types every character through real XKB layouts and checks the result: US, US-International, German (with and without dead keys), French, Swedish, Russian, and setups with more than one layout, each with Caps Lock on and off. It also checks which layouts get the extra key left of Z. Finally, it simulates clicks through `src/typing.rs` on real layouts: Shift and Shift lock, Caps Lock, Ctrl shortcuts, AltGr, Backspace, dead keys, suggestions, next words, and what gets learned.

## Credits

- `data/words.txt` comes from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave (the English 50k list, made from OpenSubtitles). It is licensed **[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)**. It was filtered against the Hunspell en_US dictionary, and common contractions were added.
- `data/next.txt` was made from the English sentences of [Tatoeba](https://tatoeba.org), licensed **[CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/deed.en)**. It lists the words that most often come after each word. Proper nouns were left out (Tatoeba uses "Tom" and "Mary" in many sentences), except days, months and languages. `tools/build_next.py` rebuilds it from the [download](https://tatoeba.org/en/downloads).
- Inspired by [vboard](https://github.com/archisman-panigrahi/vboard) by mdev588 and Archisman Panigrahi. No code from it is used.

## License

The code is licensed under the [MIT License](LICENSE). The data files keep their own licenses: `data/words.txt` is [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) and `data/next.txt` is [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/deed.en) (see Credits).
