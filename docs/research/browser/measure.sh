#!/bin/sh
# Runs every measurement once: measure.sh <output folder>. Prints the machine load beside each table.
cd "$(dirname "$0")"
out=$1; mkdir -p "$out"; chmod 777 "$out"
common="-u 1000 -e HOME=/tmp -e LANG=C.UTF-8 --security-opt seccomp=seccomp-userns.json --shm-size 512m -e SAVE=/work/$out"
for engine in /opt/chrome-linux64/chrome /opt/chrome-headless-shell-linux64/chrome-headless-shell; do
  uptime; ./run.sh exec $common -e CHROME=$engine -- /cargo-target/release/measure
done
for scale in 1 2; do
  uptime; IMAGE=mia-spike-br-cef:158 ./run.sh exec $common -e SCALE=$scale -e CEF_FLAGS="--ozone-platform=headless" -- /cargo-target/cef/release/cef-spike 2>"$out/cef-$scale.err"
done
