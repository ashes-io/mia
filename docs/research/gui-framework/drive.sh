#!/usr/bin/env bash
# Runs the spike under Xvfb with software Vulkan, drives it with synthetic X11
# input (including Chinese through fcitx5 and XIM), and saves screenshots.
# Usage: drive.sh <path to the gui-spike binary> <output directory>
set -euo pipefail

source "$(dirname "$0")/desktop.sh"
start_app "$2" "$1"
shot 1-start

# English, a line break, then Chinese through the input method. fcitx5 focuses an XIM
# client at its first key, so Ctrl+Space only works after some typing.
click 500 800
xdotool type --delay 60 'Please fix it'
xdotool key shift+Return
xdotool key ctrl+space
sleep 0.5
echo "input method: $(fcitx5-remote -n)"
xdotool type --delay 120 'zhongwenshuru'
sleep 1
shot 2-preedit
xdotool key space
xdotool key ctrl+space
xdotool type --delay 60 ' ok'
sleep 0.5
shot 3-composed

# Send, and capture the reply while it streams.
echo "--- stream" >> "$out/app.log"
xdotool key Return
sleep 2
shot 4-streaming
sleep 5
echo "--- stream done" >> "$out/app.log"

# Scroll the 10,000-row list, select a row, switch bots, then switch to the dark theme.
point 1200 600
echo "--- scroll" >> "$out/app.log"
for _ in {1..150}; do xdotool click 5; sleep 0.02; done
sleep 1
echo "--- scroll done" >> "$out/app.log"
click 1200 600
click 100 182
shot 5-scrolled
click 1387 17
sleep 1
shot 6-dark
kill -0 "$app_pid" && echo "app still running"
