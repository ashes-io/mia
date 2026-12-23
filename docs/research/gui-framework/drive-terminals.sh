#!/usr/bin/env bash
# Drives the embedded terminals with synthetic X11 input. The programs inside the
# terminals record what they received, so each check compares files, not pixels.
# Usage: drive-terminals.sh <path to the terminals binary> <output directory>
set -euo pipefail
source "$(dirname "$0")/desktop.sh"

proof=$(mktemp -d)
export proof PS1='$ '
expect() { # expect <name> <wanted> <actual>
    if [[ "$3" == "$2" ]]; then echo "ok   $1"; else echo "FAIL $1: wanted $(printf %q "$2"), got $(printf %q "$3")"; fi
}
run() { xdotool type --delay 12 "$1"; xdotool key Return; sleep "${2:-0.5}"; }
left() { click 300 650; }
bottom() { click 1100 700; }

start_app "$2" "$1" "./demo.sh; exec bash --norc" 'vim -n -u NONE -N -c "syntax on | set mouse=a" src/terminal.rs' 'exec bash --norc'
shot terminal-1-start

left
run 'echo $TERM $COLORTERM > $proof/term'
expect 'environment' 'xterm-256color truecolor' "$(cat "$proof/term")"

xdotool type --delay 40 'echo '
xdotool key ctrl+space
sleep 0.4
xdotool type --delay 120 'nihao'
sleep 0.8
shot terminal-2-ime
xdotool key space ctrl+space
run ' | tee $proof/ime'
expect 'Chinese through the input method' '你好' "$(cat "$proof/ime")"

printf 'echo one\necho two > %s/pasted\n' "$proof" | xclip -selection clipboard
xdotool key ctrl+shift+v
sleep 0.5
expect 'bracketed paste does not run' 'absent' "$([[ -e $proof/pasted ]] && echo present || echo absent)"
xdotool key Return
sleep 0.5
expect 'pasted lines run on Enter' 'two' "$(cat "$proof/pasted" 2> /dev/null || true)"

# Escapes, because xdotool can drop characters that are not on the keyboard.
run 'clear; printf "select \u4e2d\u6587 me\n\e[4 q"'
point 210 85
xdotool mousedown 1
point 330 85
xdotool mouseup 1
sleep 0.4
shot terminal-3-selection
xdotool key ctrl+shift+c
sleep 0.3
expect 'drag selection to primary' 'select 中文 me' "$(timeout 2 xclip -o -selection primary)"
expect 'Ctrl+Shift+C to clipboard' 'select 中文 me' "$(timeout 2 xclip -o -selection clipboard)"

run 'printf "\e[?1000h\e[?1006h"; cat -v > $proof/mouse; printf "\e[?1000l\e[?1006l\e[0 q"'
point 300 300
xdotool click 1 click 4
sleep 0.3
xdotool key Return ctrl+d
sleep 0.4
expect 'mouse press, release and wheel' '0M 0m 64M' \
    "$(grep -oE '<[0-9]+;[0-9]+;[0-9]+[Mm]' "$proof/mouse" | sed -E 's/<([0-9]+);.*(.)/\1\2/' | uniq | xargs)"

run 'stty size > $proof/before'
xdotool windowsize "$window" 1200 700
sleep 1
run 'stty size > $proof/after'
expect 'resize reaches the program' changed "$(cmp -s "$proof/before" "$proof/after" && echo same || echo changed)"
echo "     $(cat "$proof/before") -> $(cat "$proof/after")"
xdotool windowsize "$window" 1400 860
sleep 1

run 'clear; seq 1 5000' 1
point 300 300
for _ in {1..40}; do xdotool click 4; done
sleep 0.5
shot terminal-4-scrollback
run 'vim -u NONE /etc/passwd' 1
shot terminal-5-alternate
run ':q' 0.5
shot terminal-6-restored

# Flood the left terminal, and time a command typed into another one meanwhile.
run 'yes "输出 output 0123456789 abcdefghijklmnopqrstuvwxyz"' 1
echo '--- flood' >> "$out/app.log"
sleep 4
bottom
started=$(date +%s%3N)
xdotool type --delay 0 'date +%s%3N > $proof/pong'
xdotool key Return
for _ in {1..200}; do [[ -s $proof/pong ]] && break; sleep 0.02; done
echo "     command in another terminal during the flood: $(($(cat "$proof/pong") - started)) ms"
shot terminal-7-flood
left
started=$(date +%s%3N)
xdotool key ctrl+c
run 'date +%s%3N > $proof/stopped' 0
for _ in {1..200}; do [[ -s $proof/stopped ]] && break; sleep 0.02; done
expect 'Ctrl+C stops the flood' yes "$([[ -s $proof/stopped ]] && echo yes || echo no)"
echo "     next command ran $(($(cat "$proof/stopped") - started)) ms after Ctrl+C"
echo '--- flood done' >> "$out/app.log"

seq 1 13000000 > "$proof/big" # 106 MB
run 'clear; time cat $proof/big 2>&1; echo x > $proof/done' 0
for _ in {1..1500}; do [[ -s $proof/done ]] && break; sleep 0.05; done
echo '--- cat done' >> "$out/app.log"
sleep 0.5
shot terminal-8-cat
bottom
run 'htop' 2
shot terminal-9-final
kill -0 "$app_pid" && echo 'app still running'
