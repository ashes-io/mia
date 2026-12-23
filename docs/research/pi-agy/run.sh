#!/bin/sh
# Throwaway harness. The image must exist: docker build -t mia-spike-pa-agents:pi1.11.0-agy1.6.3 .
#   run.sh up                      start the mock on an internal network (SUBNET=a.b.c.0/24 when Docker's pools are used up)
#   run.sh agent <name> <command>  run a command in an agent container, e.g. python3 /drive/pi.py
#   run.sh sink  <name> <command>  the same, but every DNS name leads to the mock, which speaks TLS with a throwaway CA
#   run.sh down                    remove the mock and the network
cd "$(dirname "$0")" || exit 1
IMG=mia-spike-pa-agents:pi1.11.0-agy1.6.3 NET=mia-spike-pa-net
mkdir -p out log ca; chmod 777 out log ca
V="-v $PWD/mock:/mock:ro -v $PWD/drive:/drive:ro -v $PWD/out:/out -v $PWD/ca:/ca -v $PWD/log:/log:ro"
E="-e PYTHONDONTWRITEBYTECODE=1 -e PI_OPTION_MODELS=anthropic/claude-haiku-4-5,anthropic/claude-opus-5-6,google/gemini-2.5-flash,google/gemini-4-neon,openai/gpt-6.2-sol"
c=$1; shift
case $c in
up) docker network inspect $NET >/dev/null 2>&1 || docker network create --internal ${SUBNET:+--subnet $SUBNET} $NET
    docker run -d --pull never --init --name mia-spike-pa-mock --network $NET --network-alias mock -u 0 \
      -e SINKHOLE=1 -v "$PWD/log:/log" -v "$PWD/mock:/mock:ro" -v "$PWD/ca:/ca" $IMG python3 /mock/mock.py ;;
agent) n=$1; shift; docker run --rm --pull never --init --name mia-spike-pa-$n --network $NET $V $E $IMG "$@" ;;
sink) n=$1; shift
    ip=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' mia-spike-pa-mock)
    echo "nameserver $ip" > ca/resolv.conf
    docker run --rm --pull never --init --name mia-spike-pa-$n --network $NET $V $E -v "$PWD/ca/resolv.conf:/etc/resolv.conf:ro" \
      -e SSL_CERT_FILE=/ca/ca.pem -e NODE_EXTRA_CA_CERTS=/ca/ca.pem $IMG "$@" ;;
down) docker rm -f mia-spike-pa-mock; docker network rm $NET ;;
esac
