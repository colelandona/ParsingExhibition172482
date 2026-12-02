#!/usr/bin/env bash
# Build the WebAssembly version into ./dist (ready to host on any static site).
#
#   ./build_web.sh
#   python3 -m http.server -d dist 8000     # then open http://localhost:8000
set -euo pipefail
cd "$(dirname "$0")"

rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown

rm -rf dist
mkdir dist
cp target/wasm32-unknown-unknown/release/shunting_yard.wasm dist/
cp web/index.html dist/

# macroquad ships the matching JS glue; copy the copy that belongs to the exact
# macroquad version in Cargo.lock so the two can never get out of sync.
MQ_MANIFEST=$(cargo metadata --format-version 1 \
  | python3 -c "import json,sys; m=json.load(sys.stdin); print(next(p['manifest_path'] for p in m['packages'] if p['name']=='macroquad'))")
cp "$(dirname "$MQ_MANIFEST")/js/mq_js_bundle.js" dist/

touch dist/.nojekyll
echo "Built dist/:"
ls -la dist
