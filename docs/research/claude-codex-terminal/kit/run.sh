#!/bin/bash
# Runs one scene: its own mock API container, then a fresh agent container.
# Usage: run.sh <n> <claude|codex> <scene> [label] [docker run options...]
# <n> picks the mock's address, so different numbers can run side by side.
set -u
n=$1 cli=$2 scene=$3 label=${4:-$3}; shift 3; [ $# -gt 0 ] && shift
here=$(cd "$(dirname "$0")" && pwd) root=$(dirname "$here")
mock=$(dirname "$root")/claude-codex/kit/mock.mjs
image=${IMAGE:-mia-spike-cc-terminal:cc2.1.357-codex0.180.0} net=mia-spike-cc-net
subnet=$(docker network inspect -f '{{(index .IPAM.Config 0).Subnet}}' $net) || exit 1
ip=${subnet%.*}.$((10 + n)) tag=$cli-$label
mkdir -p "$root/out" "$root/resolv"
echo "nameserver $ip" > "$root/resolv/$n"   # every name resolves to the mock
common=(--network $net -v "$here:/kit:ro" -v "$mock:/mock.mjs:ro" -v "$root/out:/out" -v "$root/resolv/$n:/etc/resolv.conf:ro")
rm -f "$root/out/$tag".*
# Codex asks for approval when the model requests to leave the sandbox.
docker run -d --rm --name mia-spike-cc-mock-$tag --ip $ip "${common[@]}" \
  -e MOCK_LOG=/out/$tag.mock.jsonl -e MOCK_EXEC_ARGS='{"sandbox_permissions":"require_escalated","justification":"test"}' ${MOCK_TLS:+-e MOCK_TLS=/out/$tag.pem} ${MOCK_OPTS:-} $image node /mock.mjs > /dev/null
until grep -q ready "$root/out/$tag.mock.jsonl" 2>/dev/null; do sleep 0.2; done
[ -n "${MOCK_TLS:-}" ] && set -- "$@" -e NODE_EXTRA_CA_CERTS=/out/$tag.pem
timeout 600 docker run --rm --init --name mia-spike-cc-agent-$tag "${common[@]}" "$@" $image node /kit/scenes.mjs $cli $scene /out/$tag
docker stop -t 1 mia-spike-cc-mock-$tag > /dev/null
