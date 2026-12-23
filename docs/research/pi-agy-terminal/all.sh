#!/bin/sh
# Every scenario, each in its own container, six at a time. The hook timings run alone at the end.
cd "$(dirname "$0")" || exit 1
rm -rf out/*
{ for s in firstrun trust launch states bare mail wake mailapproval stops clear broken switch switchbusy both; do echo "pi $s"; done
  for s in firstrun signin trust launch tools override states errors mail wake mailapproval mailblocked mailnow decide typedprompt ownapi stops coexist ids bigpaste hookhang acpstop switch switchbusy both bothagain; do echo "agy $s"; done
} | xargs -P 6 -L 1 sh -c 'sh run.sh term "$0-$1" python3 "/drive/$0_term.py" "$1" >"log/$0-$1.txt" 2>&1; echo "$0 $1 exit $?"'
sh run.sh term agy-hookcost python3 /drive/agy_term.py hookcost
