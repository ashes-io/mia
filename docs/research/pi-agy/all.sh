#!/bin/sh
# Every scenario, in parallel containers.
cd "$(dirname "$0")" || exit 1
j() { n=$1; f=$2; shift 2; sh run.sh agent "$n" python3 "/drive/$f" "$@" > "run-$n.log" 2>&1 & }
sh run.sh agent probe sh -c 'cat /proc/net/route; for u in https://example.com https://1.1.1.1 https://generativelanguage.googleapis.com https://pi.dev; do
  echo "$u: $(curl -sS -m 6 -o /dev/null -w "%{http_code}" $u 2>&1)"; done; echo "mock: $(curl -s -m 5 http://mock:8080/v1/models)"' > run-probe.log 2>&1 &
j p1 pi.py plain protocols write approvals interrupt resume mcp crash inbox
j p2 pi.py steer errors
j p3 pi.py ask options midturn
j p4 pi.py toolwait
j a1 agy.py plain write approvals interrupt resume mcp config crash headless oneshot inbox hook toolwait auth
j a2 agy.py steer custom meta options midturn
j a3 agy.py errors
j a4 agy.py patient
j a5 agy.py filetimeout retries
j a6 agy.py defaulttimeout
sh run.sh sink e1 sh /drive/egress.sh > run-e1.log 2>&1 &
wait; echo ALL_DONE
