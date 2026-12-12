#!/bin/bash
# Install vboard-rs for the current user.
# If KWin's virtual keyboard slot (System Settings > Virtual Keyboard) is empty,
# a distro default, or already vboard-rs, it takes the slot. If another keyboard or input method
# (Fcitx5, Maliit, ...) is there, it leaves it alone and starts at login instead.
#   ./install/install.sh                        install for this user
#   ./install/install.sh --no-input-method      never take the slot; start at login instead
#   sudo ./install/install.sh --system          install the uinput permission rule
#                                               (only needed if KWin doesn't offer fake input)
#   ./install/install.sh --uninstall            remove the per-user install
#   sudo ./install/install.sh --system --uninstall   remove the uinput rule
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"

system=false
uninstall=false
use_slot=auto
for arg in "$@"; do
    case "$arg" in
        --system) system=true ;;
        --uninstall) uninstall=true ;;
        --no-input-method) use_slot=false ;;
        *) echo "usage: $0 [--system] [--uninstall] [--no-input-method]" >&2; exit 2 ;;
    esac
done

rules=/etc/udev/rules.d/70-vboard-rs-uinput.rules
modules=/etc/modules-load.d/vboard-rs-uinput.conf

if $system; then
    if $uninstall; then
        rm -f "$rules" "$modules"
        udevadm control --reload-rules
        udevadm trigger --subsystem-match=misc --sysname-match=uinput --settle
        echo "uinput rule removed."
    else
        install -m 0644 "$here/install/70-vboard-rs-uinput.rules" "$rules"
        echo uinput > "$modules"
        modprobe uinput
        udevadm control --reload-rules
        udevadm trigger --subsystem-match=misc --sysname-match=uinput --settle
        echo "uinput rule installed."
    fi
    exit 0
fi

bin_dest="$HOME/.local/bin/vboard-rs"
data_dir="$HOME/.local/share/vboard-rs"
desktop="$HOME/.local/share/applications/vboard-rs.desktop"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/vboard-rs.desktop"
current_im="$(kreadconfig6 --file kwinrc --group Wayland --key InputMethod)"
# What the user chose themselves: a distro default (Fedora sets Plasma's own
# keyboard in /usr/share/kde-settings) is not a choice, so it may be replaced.
user_im="$(XDG_CONFIG_DIRS=/nonexistent kreadconfig6 --file kwinrc --group Wayland --key InputMethod)"

if $uninstall; then
    # Hand the input method back first, so KWin doesn't restart vboard-rs.
    # Only if the slot is ours: another input method stays as it is.
    if [[ "$current_im" == "$desktop" ]]; then
        kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
        kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled false
    fi
    if [[ -x "$bin_dest" ]]; then
        "$bin_dest" --quit 2>/dev/null || true
    fi
    rm -f "$bin_dest" "$desktop" "$autostart" "$data_dir/words.txt" "$data_dir/next.txt"
    rmdir --ignore-fail-on-non-empty "$data_dir" 2>/dev/null || true
    echo "Uninstalled."
    echo "Kept your settings and learned words; to delete them too:"
    echo "  rm -r ~/.config/vboard-rs ~/.local/share/vboard-rs"
    if [[ -e "$rules" ]]; then
        echo "To remove the uinput rule: sudo $0 --system --uninstall"
    fi
    exit 0
fi

# A release tarball ships a prebuilt binary next to install/; a checkout builds one.
if [[ -x "$here/vboard-rs" ]]; then
    bin="$here/vboard-rs"
else
    (cd "$here" && cargo build --release)
    bin="$here/target/release/vboard-rs"
fi
install -Dm 0755 "$bin" "$bin_dest"
install -Dm 0644 "$here/data/words.txt" "$data_dir/words.txt"
install -Dm 0644 "$here/data/next.txt" "$data_dir/next.txt"
install -Dm 0644 /dev/stdin "$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=vboard-rs
Comment=On-screen keyboard for mouse and touch
Exec=$bin_dest --show
Icon=input-keyboard-virtual
Categories=Utility;Accessibility;
X-KDE-Wayland-VirtualKeyboard=true
X-KDE-Wayland-Interfaces=org_kde_kwin_fake_input
DESKTOP

if [[ "$use_slot" == auto ]]; then
    if [[ -z "$user_im" || "$user_im" == "$desktop" ]]; then
        use_slot=true
    else
        use_slot=false
    fi
fi

if $use_slot; then
    rm -f "$autostart"
    # Point KWin's input method at vboard-rs (toggling so KConfig notifies KWin).
    kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
    kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod "$desktop"
    kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled false
    kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled true
    echo "Installed. KWin now runs vboard-rs as its virtual keyboard."
    echo "To switch back, use System Settings > Keyboard > Virtual Keyboard."
else
    if [[ "$current_im" == "$desktop" ]]; then
        # --no-input-method on a system where the slot was ours: free it.
        kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
    fi
    install -Dm 0644 "$desktop" "$autostart"
    # Restart a running copy so the new binary is used.
    "$bin_dest" --quit 2>/dev/null || true
    for _ in {1..20}; do pgrep -x vboard-rs >/dev/null || break; sleep 0.1; done
    setsid -f "$bin_dest" --show >/dev/null 2>&1 < /dev/null
    echo "Installed. vboard-rs now starts when you log in."
    if [[ -n "$user_im" && "$user_im" != "$desktop" ]]; then
        echo "KWin's virtual keyboard is set to $(basename "$user_im" .desktop), so vboard-rs left it alone."
    fi
    echo "Without the virtual keyboard slot, vboard-rs types everything as key presses,"
    echo "and it can't see password fields, so it doesn't pause learning there."
    echo "To use the slot, choose vboard-rs in System Settings > Keyboard > Virtual Keyboard."
fi
