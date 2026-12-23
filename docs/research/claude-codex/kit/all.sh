#!/bin/bash
# Runs every scenario, eight at a time (about ten minutes: some wait 330 s on purpose).
# Needs the image and an internal network, whose subnet must be a free /24:
#   docker build -t mia-spike-cc-agents:cc2.1.357-codex0.180.0 - < ../Dockerfile
#   docker network create --internal --subnet <a.b.c.0/24> mia-spike-cc-net
cd "$(dirname "$0")"
basic=(
  "claude text" "claude write" "claude allow" "claude deny" "claude ask" "claude interrupt" "claude steer" "claude queue" "claude resume"
  "claude options" "claude mcp" "claude e429" "claude e429_once" "claude e500" "claude e500_once" "claude trunc" "claude trunc_once" "claude trunc_strict" "claude nologin"
  "codex text" "codex write" "codex allow" "codex deny" "codex ask" "codex interrupt" "codex steer" "codex resume"
  "codex options" "codex mcp" "codex e429" "codex e429_once" "codex e500" "codex e500_once" "codex trunc" "codex trunc_once" "codex sandbox" "codex direct" "codex exec"
)
bots_and_options=(
  "claude origins" "claude relay_mid" "claude peer_mid" "claude later" "claude now" "claude block_cancel" "claude block_peer" "claude block_now" "claude block_now_human"
  "claude block_timeout" "claude channel" "claude effort" "claude oldmodel" "claude fast" "claude block"
  "codex origins" "codex peer_mid" "codex block_cancel" "codex block_cancel_direct" "codex block_steer" "codex block_steer_direct"
  "codex block_timeout" "codex effort" "codex verbosity" "codex block" "codex block_direct" "codex block_default" "codex block_raised"
)
case ${1:-all} in
  basic) jobs=("${basic[@]}") ;;
  bots) jobs=("${bots_and_options[@]}") ;;
  *) jobs=("${basic[@]}" "${bots_and_options[@]}") ;;
esac
i=0
for j in "${jobs[@]}"; do printf '%s %s\n' $((i++)) "$j"; done | xargs -P 8 -L 1 ./run.sh

# These need their own container options.
NOISY=1 ./run.sh 101 claude noisy
CODEX_TOML=codex-quiet.toml ./run.sh 102 codex quiet
./run.sh 103 codex builtin builtin-ws
MOCK_OPTS="-e MOCK_WS=reject" ./run.sh 104 codex builtin builtin-sse
./run.sh 105 codex sandbox sandbox-userns --security-opt seccomp=unconfined --security-opt apparmor=unconfined

# Is the internet reachable from an agent container that uses Docker's own DNS?
image=mia-spike-cc-agents:cc2.1.357-codex0.180.0
docker run -d --rm --name mia-spike-cc-mock-egress --network-alias mock --network mia-spike-cc-net -v "$PWD:/kit:ro" -e MOCK_LOG=/tmp/m $image node /kit/mock.mjs > /dev/null
sleep 2
docker run --rm --name mia-spike-cc-agent-egress --network mia-spike-cc-net -v "$PWD:/kit:ro" $image sh /kit/egress.sh > ../out/egress.txt 2>&1
docker stop -t 1 mia-spike-cc-mock-egress > /dev/null
