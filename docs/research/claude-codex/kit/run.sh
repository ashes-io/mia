#!/bin/bash
# Runs one scenario: its own mock container, then a fresh agent container.
# Usage: run.sh <n> <claude|codex> <scenario> [label] [docker run options...]
# <n> picks the mock's address, so different numbers can run side by side.
set -u
n=$1 cli=$2 scenario=$3 label=${4:-$3}; shift 3; [ $# -gt 0 ] && shift
root=$(cd "$(dirname "$0")/.." && pwd)
image=${IMAGE:-mia-spike-cc-agents:cc2.1.357-codex0.180.0} net=mia-spike-cc-net
subnet=$(docker network inspect -f '{{(index .IPAM.Config 0).Subnet}}' $net) || exit 1
ip=${subnet%.*}.$((10 + n)) tag=$cli-$label
mkdir -p "$root/out" "$root/resolv"
echo "nameserver $ip" > "$root/resolv/$n"   # every name resolves to the mock
common=(--network $net -v "$root/kit:/kit:ro" -v "$root/out:/out" -v "$root/resolv/$n:/etc/resolv.conf:ro")
rm -f "$root/out/$tag".*
docker run -d --rm --name mia-spike-cc-mock-$tag --ip $ip "${common[@]}" \
  -e MOCK_LOG=/out/$tag.mock.jsonl ${MOCK_OPTS:-} $image node /kit/mock.mjs > /dev/null
until grep -q ready "$root/out/$tag.mock.jsonl" 2>/dev/null; do sleep 0.2; done
if [ $cli = claude ]; then env=(-e ANTHROPIC_BASE_URL=http://mock:8080 -e ANTHROPIC_API_KEY=dummy)
else env=(-e MOCK_API_KEY=dummy); fi
[ -z "${NOISY:-}" ] && [ $cli = claude ] && env+=(-e CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 -e CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1)
timeout 500 docker run --rm --init --name mia-spike-cc-agent-$tag "${common[@]}" "${env[@]}" "$@" $image \
  sh -c "mkdir -p ~/.codex && cp /kit/${CODEX_TOML:-codex.toml} ~/.codex/config.toml; node /kit/drive.mjs $cli $scenario /out/$tag.jsonl; ls -la /work > /out/$tag.files.txt"
sleep 1; docker stop -t 1 mia-spike-cc-mock-$tag > /dev/null
