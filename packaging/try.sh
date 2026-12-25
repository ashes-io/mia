#!/usr/bin/env bash
# Installs the archive in out/ as a user does, uses mia, and removes it again. The tests of the
# whole program, compiled elsewhere, are the argument.
# Meant for use inside the image of a user's computer: scripts/check-package
set -euo pipefail
cd "$(dirname "$0")/.."

say() { printf '\n== %s\n' "$*"; }

say 'There is nothing here to build with'
if command -v cc cargo; then exit 1; fi

say 'A desktop'
export DISPLAY=:7 XDG_RUNTIME_DIR=/tmp/run LANG=C.UTF-8
mkdir -m 700 "$XDG_RUNTIME_DIR"
Xvfb "$DISPLAY" -screen 0 1440x900x24 -nolisten tcp 2> /dev/null &
until xdpyinfo > /dev/null 2>&1; do sleep 0.1; done
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
dbus-daemon --session --fork --address "$DBUS_SESSION_BUS_ADDRESS"
openbox --sm-disable --startup 'touch /tmp/ready' 2> /dev/null &
until [[ -e /tmp/ready ]]; do sleep 0.1; done

say 'Install'
mkdir /tmp/unpacked
tar --extract --file out/mia-*-linux-x86_64.tar.gz --directory /tmp/unpacked --strip-components 1
snapshot() { find ~ -mindepth 1 | sort; }
before=$(snapshot)
/tmp/unpacked/install.sh
mia=~/.local/bin/mia
"$mia" --version

say 'Start from the menu, start again, and quit'
windows() { xdotool search --onlyvisible --class '^mia$' || true; }
gio launch ~/.local/share/applications/mia.desktop
until [[ -n $(windows) ]]; do sleep 0.1; done
gio launch ~/.local/share/applications/mia.desktop ~
sleep 3
[[ $(windows | wc -l) == 1 && $(pgrep -fc "^$mia window") == 1 && $(pgrep -fc "^$mia serve") == 1 ]]
"$mia" quit
while pgrep -f "^$mia"; do sleep 0.1; done

say 'All that the program does'
# This computer has no Wayland or keyring, and Claude Code is its only agent.
failed=0
MIA_PROGRAM=$mia "$1" --test-threads 4 \
    --skip wayland --skip codex --skip panes --skip missions --skip remote || failed=1

say 'Remove'
sh ~/.local/share/mia/uninstall.sh
left=$(comm -13 <(echo "$before") <(snapshot))
echo "$left"
[[ -s ~/.local/share/mia/mia.db ]]
data="\.local\(/share\(/mia\(/.*\)\?\)\?\)\?$"
if grep -v "^$HOME/$data\|^$HOME/\.cache\|^$HOME/\.config" <<< "$left"; then failed=1; fi
exit "$failed"
