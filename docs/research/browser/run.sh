#!/bin/sh
# Usage: run.sh build | run.sh up | run.sh exec [docker options] -- command... | run.sh down
set -eu
cd "$(dirname "$0")"
image=${IMAGE:-mia-spike-br-dev:chrome159}
volumes="-v $PWD:/work -v mia-spike-br-cargo:/usr/local/cargo/registry -v mia-spike-br-target:/cargo-target"
case $1 in
build) # The only step with internet access: it downloads crates.
  shift
  docker run --rm --name mia-spike-br-build $volumes -e CARGO_TARGET_DIR=/cargo-target "$image" cargo "$@" ;;
up)
  docker network inspect mia-spike-br-net >/dev/null 2>&1 || docker network create --internal --subnet 10.213.4.0/24 mia-spike-br-net
  docker run -d --name mia-spike-br-site --network mia-spike-br-net --network-alias site --network-alias elsewhere \
    $volumes "$image" /cargo-target/release/site ;;
exec)
  shift; options=
  while [ "$1" != -- ]; do options="$options $1"; shift; done; shift
  docker run --rm --name "mia-spike-br-run-$$" --network mia-spike-br-net --init $volumes $options "$image" "$@" ;;
down)
  docker rm -f mia-spike-br-site; docker network rm mia-spike-br-net ;;
esac
