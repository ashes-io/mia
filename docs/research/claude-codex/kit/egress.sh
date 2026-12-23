#!/bin/sh
# Runs inside an agent container with Docker's own DNS: nothing outside answers.
echo "\$ default routes in /proc/net/route"; awk '$2 == "00000000"' /proc/net/route | grep . || echo none
for t in https://1.1.1.1 https://api.anthropic.com https://api.openai.com https://github.com; do
  echo "\$ curl -m 5 $t"; curl -sS -m 5 -o /dev/null -w '%{http_code}\n' $t 2>&1
done
echo "\$ curl http://mock:8080/v1/models"; curl -sS -m 5 -w ' %{http_code}\n' http://mock:8080/v1/models 2>&1
