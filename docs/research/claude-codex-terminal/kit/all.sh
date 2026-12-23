#!/bin/bash
# Runs every scene, six at a time (about 12 minutes), then prints the outcome of each.
cd "$(dirname "$0")" || exit 1
both="launch states states_plain transcript notify reminders new_session switch both overhead
  paste_idle paste_streaming paste_tool paste_approval paste_question paste_draft paste_lock hook_stop hook_context
  stop_idle stop_streaming stop_tool stop_background stop_resume hook_hangs hook_fails hook_missing hook_server_gone"
n=0
{ for s in $both; do for c in claude codex; do echo "$c $s"; done; done
  for s in wake inbox_capture inbox inbox_bypass inbox_accept; do echo "claude $s"; done
  for s in firstrun shared shared_new shared_trust shared_background queue; do echo "codex $s"; done
} | while read -r scene; do n=$((n + 1)); echo "$n $scene"; done | xargs -P 6 -L 1 ./run.sh
MOCK_TLS=1 ./run.sh 1 claude firstrun # needs HTTPS answers for the vendor's hosts
