#!/bin/bash
# Install vboard-rs for the current user and make it KWin's input method.
# Run with --system (as root, via sudo) to install the uinput permission rule.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"

if [[ "${1:-}" == "--system" ]]; then
    install -m 0644 "$here/install/70-vboard-rs-uinput.rules" /etc/udev/rules.d/70-vboard-rs-uinput.rules
    echo uinput > /etc/modules-load.d/vboard-rs-uinput.conf
    modprobe uinput
    udevadm control --reload-rules
    udevadm trigger --subsystem-match=misc --sysname-match=uinput
    echo "uinput rule installed."
    exit 0
fi

# A release tarball ships a prebuilt binary next to install/; a checkout builds one.
if [[ -x "$here/vboard-rs" ]]; then
    bin="$here/vboard-rs"
else
    (cd "$here" && cargo build --release)
    bin="$here/target/release/vboard-rs"
fi
install -Dm 0755 "$bin" "$HOME/.local/bin/vboard-rs"
install -Dm 0644 "$here/data/words.txt" "$HOME/.local/share/vboard-rs/words.txt"
desktop="$HOME/.local/share/applications/vboard-rs.desktop"
install -Dm 0644 /dev/stdin "$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=vboard-rs
Comment=Mouse-driven on-screen keyboard
Exec=$HOME/.local/bin/vboard-rs --show
Icon=input-keyboard-virtual
Categories=Utility;Accessibility;
X-KDE-Wayland-VirtualKeyboard=true
DESKTOP

# Point KWin's input method at vboard-rs (toggling so KConfig notifies KWin).
kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod "$desktop"
kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled false
kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled true
echo "Installed. KWin now runs vboard-rs as its input method."
