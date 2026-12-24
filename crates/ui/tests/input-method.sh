#!/usr/bin/env bash
# Types Chinese through fcitx5 into a real window: into a terminal, comparing what the program in it
# received, and into a page of the browser, which tells what it holds. Also checks that closing the
# window ends the program and the browser.
# Usage: scripts/desktop crates/ui/tests/input-method.sh
set -euo pipefail

cargo build --offline --locked --package mia-ui --example terminals --example pages
received=$(mktemp)

wait_until() {
    for _ in {1..300}; do "$@" && return; sleep 0.1; done
    echo "gave up waiting for: $*; the program received: $(cat -v "$received")" >&2
    exit 1
}
find_window() { window=$(xdotool search --onlyvisible --class "$1" 2> /dev/null) && [[ -n $window ]]; }
has_received() { [[ $(tail --lines 1 "$received") =~ ^$1$ ]]; }
# 0 while it knows of no program, 1 while it lets keys pass, 2 while it composes.
input_method_is() { [[ $(fcitx5-remote) == "$1" ]]; }
# fcitx5 learns of a program by its first key, but only once the two are connected.
type_until_noticed() { "${reach[@]}"; xdotool type x; input_method_is 1 && has_received 'x+'; }
has_ended() { ! kill -0 "$1" 2> /dev/null; }
no_browser_runs() { ! pgrep chrome > /dev/null; }
type_nihao() {
    wait_until type_until_noticed
    xdotool key ctrl+space
    wait_until input_method_is 2
    xdotool type --delay 100 'nihao'
    xdotool key space
    wait_until has_received 'x+你好'
}

# Bytes are written down as they arrive, and not only at the end of a line.
"$CARGO_TARGET_DIR/debug/examples/terminals" "stty -icanon; exec cat > $received" &
app=$!
wait_until find_window mia-terminals
xdotool windowactivate --sync "$window"
reach=(true)
type_nihao

program=$(pgrep --exact cat)
# The window manager asks the window to close.
xdotool key alt+F4
wait_until has_ended "$app"
wait_until has_ended "$program"

"$CARGO_TARGET_DIR/debug/examples/pages" echo '{"frame": {"x": 0, "y": 0, "width": 1400, "height": 860, "maximized": false}}' > "$received" &
app=$!
wait_until find_window "^mia$"
xdotool windowactivate --sync "$window"
# The page is in the side panel.
reach=(xdotool mousemove --window "$window" 1250 700 click 1)
type_nihao
xdotool key alt+F4
wait_until has_ended "$app"
wait_until no_browser_runs
