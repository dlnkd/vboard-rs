#!/bin/bash
# Install vboard-rs for the current user and make it KWin's input method.
#   ./install/install.sh                        install for this user
#   sudo ./install/install.sh --system          install the uinput permission rule
#                                               (only needed if KWin doesn't offer fake input)
#   ./install/install.sh --uninstall            remove the per-user install
#   sudo ./install/install.sh --system --uninstall   remove the uinput rule
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"

system=false
uninstall=false
for arg in "$@"; do
    case "$arg" in
        --system) system=true ;;
        --uninstall) uninstall=true ;;
        *) echo "usage: $0 [--system] [--uninstall]" >&2; exit 2 ;;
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

if $uninstall; then
    # Hand the input method back first, so KWin doesn't restart vboard-rs.
    if [[ "$(kreadconfig6 --file kwinrc --group Wayland --key InputMethod)" == "$desktop" ]]; then
        kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
        kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled false
    fi
    if [[ -x "$bin_dest" ]]; then
        "$bin_dest" --quit 2>/dev/null || true
    fi
    rm -f "$bin_dest" "$desktop" "$data_dir/words.txt" "$data_dir/next.txt"
    rmdir --ignore-fail-on-non-empty "$data_dir" 2>/dev/null || true
    echo "Uninstalled. KWin no longer uses vboard-rs as its input method."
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

# Point KWin's input method at vboard-rs (toggling so KConfig notifies KWin).
kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod ""
kwriteconfig6 --notify --file kwinrc --group Wayland --key InputMethod "$desktop"
kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled false
kwriteconfig6 --notify --file kwinrc --group Wayland --key VirtualKeyboardEnabled true
echo "Installed. KWin now runs vboard-rs as its input method."
