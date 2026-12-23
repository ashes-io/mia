#!/bin/sh
# Throwaway harness. Images: ../pi-agy/Dockerfile, then `docker build -t mia-spike-pa-term:pi1.11.0-agy1.6.3 .` here.
#   run.sh up                      start the mock on an internal network (SUBNET=a.b.c.0/24 when Docker's pools are used up)
#   run.sh term <name> <command>   run a command in an agent container, e.g. python3 /drive/pi_term.py plain
#   run.sh down                    remove the mock and the network
cd "$(dirname "$0")" || exit 1
IMG=mia-spike-pa-term:pi1.11.0-agy1.6.3 NET=mia-spike-pa-net
mkdir -p out log; chmod 777 out log
c=$1; shift
case $c in
up) docker network inspect $NET >/dev/null 2>&1 || docker network create --internal ${SUBNET:+--subnet $SUBNET} $NET
    docker run -d --pull never --init --name mia-spike-pa-mock --network $NET --network-alias mock -u 0 \
      -v "$PWD/log:/log" -v "$PWD/mock:/mock:ro" $IMG python3 /mock/mock.py ;;
term) n=$1; shift; docker run --rm --pull never --init --name mia-spike-pa-$n --network $NET -e PYTHONDONTWRITEBYTECODE=1 \
      -v "$PWD/mock:/mock:ro" -v "$PWD/drive:/drive:ro" -v "$PWD/../pi-agy/drive:/rpc:ro" -v "$PWD/out:/out" -v "$PWD/log:/log:ro" $IMG "$@" ;;
down) docker rm -f mia-spike-pa-mock; docker network rm $NET ;;
esac
