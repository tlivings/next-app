#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/search.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Search evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
target/debug/agent kitchen note window sizes "The kitchen window opening measures 48 × 36 inches."
target/debug/agent kitchen search "48" | grep -q "agent-sizes"
render() {
    echo "[$3]" > "$out/input.json"
    target/debug/gtd --window tasks --size "${4:-1120x740}" --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
open='{"t":0.35,"type":"key","name":"f","cmd":true,"shift":true},{"t":0.6,"type":"type","text":"kitchen","every":0.03}'
render library light "{\"t\":0.2,\"type\":\"tap\",\"key\":\"task-call\"},$open"
grep -q '"key": "hit-0"' "$out/library.json"
render notes dark "$open,{\"t\":1.2,\"type\":\"tap\",\"key\":\"find-Notes\"}" 540x480
grep -q "48 × 36" "$out/notes.json"
render completed light "$open,{\"t\":1.3,\"type\":\"tap\",\"key\":\"find-Completed\"}"
grep -q 'Visit the tile showroom' "$out/completed.json"
render local light '{"t":0.25,"type":"key","name":"f","cmd":true},{"t":0.6,"type":"type","text":"window","every":0.02}'
grep -q '"key": "search-library"' "$out/local.json"
render sidebar light ''
grep -q '"key": "place-project-kitchen"' "$out/sidebar.json"
if grep -q '"key": "history"' "$out/sidebar.json"; then exit 1; fi
render more light '{"t":0.3,"type":"tap","key":"more"},{"t":0.7,"type":"tap","key":"toggle-projects"}'
grep -q '"key": "history"' "$out/more.json"
if grep -q '"key": "place-project-kitchen"' "$out/more.json"; then exit 1; fi
