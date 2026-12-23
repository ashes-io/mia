#!/bin/bash
# Shows a live page in a GPUI window on a virtual desktop, uses it like a person, and saves what the screen shows.
# Runs inside the container: pane.sh <folder for the pictures>
set -eu
out=$1; mkdir -p "$out"
export DISPLAY=:99 LANG=C.UTF-8 XMODIFIERS=@im=fcitx XDG_RUNTIME_DIR; XDG_RUNTIME_DIR=$(mktemp -d)
scale=${GPUI_X11_SCALE_FACTOR:-1}
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT
Xvfb $DISPLAY -screen 0 "$((1240 * ${scale%.*}))x$((840 * ${scale%.*}))x24" -nolisten tcp 2>/dev/null &
until xdpyinfo >/dev/null 2>&1; do sleep 0.1; done
openbox --sm-disable 2>/dev/null &
mkdir -p ~/.config/fcitx5
printf '%s\n' '[Groups/0]' Name=Default 'Default Layout=us' DefaultIM=pinyin '[Groups/0/Items/0]' Name=keyboard-us \
  '[Groups/0/Items/1]' Name=pinyin '[GroupOrder]' 0=Default > ~/.config/fcitx5/profile
eval "$(dbus-launch --sh-syntax)"
fcitx5 --disable=wayland,waylandim >/dev/null 2>&1 &
until fcitx5-remote >/dev/null 2>&1; do sleep 0.1; done

show() { # page
  /cargo-target/pane/release/pane "$1" > "$out/$1.log" 2>&1 & app=$!
  # A window found too early can be gone again when it is activated.
  until window=$(xdotool search --onlyvisible --class pane 2>/dev/null | head -1) && [ -n "$window" ] \
    && xdotool windowactivate --sync "$window" 2>/dev/null; do sleep 0.1; done
  sleep 3
}
# The page begins right of the 160-pixel native column and below the 34-pixel title bar.
at() { xdotool mousemove --window "$window" "$(((160 + $1) * ${scale%.*}))" "$(((34 + $2) * ${scale%.*}))"; }
finish() { kill $app; wait $app || true; }
shot() { import -window root "$out/$1.png"; }

show motion; sleep 6; shot motion; finish; tail -n +3 "$out/motion.log"

# This page changes only when it is pressed, so the next picture is the answer to the press.
show react
for _ in $(seq 1 25); do at 500 400; xdotool click 1; sleep 0.2; done
shot react; finish; tail -n +3 "$out/react.log"

show long
at 300 300; xdotool click 5; sleep 0.2; xdotool click 5; sleep 0.8; shot wheel
xdotool click 3; sleep 0.8; shot menu; finish

show chinese
at 300 146; xdotool click 1; sleep 0.5
xdotool key ctrl+space; sleep 0.3; xdotool type --delay 80 nihao; sleep 0.8; shot composing
xdotool key space; sleep 0.8; shot chinese; finish

show form
at 110 222; xdotool click 1; sleep 1; shot list; finish
