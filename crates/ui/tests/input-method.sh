#!/usr/bin/env bash
# Types Chinese through fcitx5 into a terminal in a real window, and compares what the program
# in it received. Also checks that closing the window ends that program.
# Usage: scripts/desktop crates/ui/tests/input-method.sh
set -euo pipefail

cargo build --offline --locked --package mia-ui --example terminals
received=$(mktemp)

wait_until() {
    for _ in {1..300}; do "$@" && return; sleep 0.1; done
    echo "gave up waiting for: $*; the program received: $(cat -v "$received")" >&2
    exit 1
}
find_window() { window=$(xdotool search --onlyvisible --class mia-terminals 2> /dev/null) && [[ -n $window ]]; }
has_received() { [[ $(< "$received") =~ ^$1$ ]]; }
# 0 while it knows of no program, 1 while it lets keys pass, 2 while it composes.
input_method_is() { [[ $(fcitx5-remote) == "$1" ]]; }
# fcitx5 learns of a program by its first key, but only once the two are connected.
type_until_noticed() { xdotool type x; input_method_is 1; }
has_ended() { ! kill -0 "$1" 2> /dev/null; }

# Bytes are written down as they arrive, and not only at the end of a line.
"$CARGO_TARGET_DIR/debug/examples/terminals" "stty -icanon; exec cat > $received" &
app=$!
wait_until find_window
xdotool windowactivate --sync "$window"

wait_until type_until_noticed
xdotool key ctrl+space
wait_until input_method_is 2
xdotool type --delay 100 'nihao'
xdotool key space
wait_until has_received 'x+你好'

program=$(pgrep --exact cat)
# The window manager asks the window to close.
xdotool key alt+F4
wait_until has_ended "$app"
wait_until has_ended "$program"
