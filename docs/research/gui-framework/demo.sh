#!/usr/bin/env bash
# Prints what an agent's terminal interface uses: colour, attributes, wide text, boxes.
e=$'\e'
printf '24-bit  '
for i in {0..47}; do printf '%s[48;2;%d;%d;%dm ' "$e" $((255 - i * 5)) $((i * 5)) $((80 + i * 3)); done
printf '%s[0m\n256     ' "$e"
for i in {16..51}; do printf '%s[48;5;%dm ' "$e" "$i"; done
printf '%s[0m\n16      ' "$e"
for i in {30..37} {90..97}; do printf '%s[%dm██' "$e" "$i"; done
printf '%s[0m\n' "$e"
printf 'style   %s[1mbold%s[0m %s[3mitalic%s[0m %s[4munderline%s[0m %s[4:3mcurly%s[0m %s[9mstrike%s[0m %s[2mdim%s[0m %s[7minverse%s[0m\n' \
    "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e"
cat <<'T'
wide    |中文对齐测试|日本語テキスト|한국어|
ascii   |123456789012|12345678901234|123456|
emoji   |✅|🚀|👨‍👩‍👧|🇨🇳|❤️|é|ñ|
╭──────────────┬──────────╮   ┏━━━━┳━━━━┓  ▁▂▃▄▅▆▇█
│ 状态 Status  │ 运行中   │   ┃ a  ┃ 中 ┃  ░▒▓█▓▒░
├──────────────┼──────────┤   ┣━━━━╋━━━━┫  ▖▗▘▝▞▚▙▟
│ tokens       │ 12,345   │   ┃ b  ┃ 文 ┃  ⠋⠙⠹⠸⠼⠴
╰──────────────┴──────────╯   ┗━━━━┻━━━━┛  ◐◓◑◒ ●○
T
