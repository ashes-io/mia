#!/usr/bin/env bash
# A 2,000-turn transcript with a long reply streaming in at its end, read while it streams.
# Usage: drive-transcript.sh <path to the gui-spike binary> <output directory>
set -euo pipefail
source "$(dirname "$0")/desktop.sh"

mark() { echo "--- $1" >> "$out/app.log"; }
memory() { echo "memory $1: $(awk '/VmRSS/ {print int($2 / 1024)}' "/proc/$app_pid/status") MB"; }

export SPIKE_TURNS=2000 SPIKE_REPLY_REPEAT=20 SPIKE_CHUNK=30
start_app "$2" "$1"
memory start
shot transcript-1-start
click 500 800
xdotool type --delay 30 'go'
mark 'stream, following the end'
xdotool key Return
sleep 6
shot transcript-2-following
mark 'stream, reading earlier turns'
point 600 400
for _ in {1..60}; do xdotool click 4; sleep 0.03; done
shot transcript-3-reading
sleep 2
shot transcript-4-still-there
echo "pixels moved while reading: $(compare -metric AE -extract 700x600+270+100 \
    "$out/transcript-3-reading.png" "$out/transcript-4-still-there.png" null: 2>&1 || true)"
mark 'stream done'
sleep 8
memory 'after streaming'
mark 'fast scroll'
for _ in {1..400}; do xdotool click 4; done
sleep 1
shot transcript-5-scrolled
memory 'after scrolling'
kill -0 "$app_pid" && echo 'app still running'
