#!/usr/bin/env bash
# Downloads the published gpui-fast-linux and applies our patch.
# Cargo.toml points `[patch.crates-io]` at the result.
set -euo pipefail
cd "$(dirname "$0")"
crate=gpui-fast-linux-0.1.24
rm -rf vendor
mkdir -p vendor
curl -fsSL "https://static.crates.io/crates/gpui-fast-linux/$crate.crate" | tar xz -C vendor
patch -d "vendor/$crate" -p1 < "patches/$crate-xim-caret.patch"
