#!/bin/sh
# Answers as a script that is through, but only if it was given no environment.
[ -n "$(tr -d '\0' < /proc/$$/environ)" ] || echo '{"Ok": {"phases": [], "log": [], "next": {"End": ""}}}'
