#!/usr/bin/env bash
# Builds the demo into demo/www/ (pkg/: the wasm; markdo/: markdo's
# assets) and, with `serve`, serves it at http://localhost:8000. Needs the
# wasm-bindgen CLI at the version pinned in demo/Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
bindgen=$(command -v wasm-bindgen || true)
if [ -z "$bindgen" ] || ! "$bindgen" --version | grep -q " $version\$"; then
  bindgen="$HOME/.local/share/.dx/tools/wasm-bindgen-$version/wasm-bindgen"
fi
[ -x "$bindgen" ] || { echo "wasm-bindgen $version not found: cargo install wasm-bindgen-cli --version $version" >&2; exit 1; }

cargo build -p markdo-demo --target wasm32-unknown-unknown --release
target="${CARGO_TARGET_DIR:-target}"
rm -rf demo/www/pkg demo/www/markdo
"$bindgen" --target web --no-typescript --out-dir demo/www/pkg "$target/wasm32-unknown-unknown/release/markdo_demo.wasm"
cp -r crates/markdo/assets demo/www/markdo
rm demo/www/markdo/manifest.rs

if [ "${1:-}" = serve ]; then
  python3 -m http.server 8000 --directory demo/www
fi
