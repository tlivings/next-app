#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
cargo build --locked --manifest-path ../core/Cargo.toml --example organization
mkdir -p target/client
npm install --prefix target/client --no-audit --no-fund --ignore-scripts --save-exact @modelcontextprotocol/sdk@1.32.2
cp smoke.mjs target/client/
out=$(mktemp -d "$PWD/target/mcp.XXXXXX")
node target/client/smoke.mjs "$out"
if [ "${1:-}" = "--desktop" ]; then
    (cd ../desktop && cargo build --locked)
    export GTD_DB="$out/tasks.db"
    echo '[{"t":0.35,"type":"tap","key":"activity"}]' > "$out/steps.json"
    ../desktop/target/debug/gtd --window tasks --size 1120x740 --theme light --scale 1 --at 2 \
        --tree "$out/feed.json" --snap "$out/feed.png" --script "$out/steps.json" 2>"$out/rune.log"
    grep -q 'Unseen  1' "$out/feed.json"
    grep -q 'Verify shipment Local agent made 5 updates' "$out/feed.json"
    grep -q 'Verified shipment receipt' "$out/feed.json"
    test "$(sqlite3 "$GTD_DB" 'select count(*) from seen')" = 0
    cp access-smoke.mjs target/client/
    node target/client/access-smoke.mjs "$out"
fi
