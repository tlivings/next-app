#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/activity.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Activity evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
target/debug/agent kitchen note window sizes "The kitchen window opening measures 48 × 36 inches."
target/debug/agent kitchen search "48" | grep -q "agent-sizes"
render() {
    echo "[$3]" > "$out/input.json"
    target/debug/gtd --window tasks --size "${4:-1120x740}" --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
target/debug/agent kitchen complete call confirmed 1 true "Installation confirmed for Friday."
target/debug/agent release note notes launch "The release draft is ready."
target/debug/agent kitchen note window sill "Allow an extra inch below the sill."
feed='{"t":0.35,"type":"tap","key":"activity"}'
render feed light "$feed"
grep -q 'Unseen  3' "$out/feed.json"
render inspector light "$feed,{\"t\":0.8,\"type\":\"tap\",\"key\":\"hit-0\"}"
grep -q '"key": "mark-next"' "$out/inspector.json"
render search light "$feed,{\"t\":0.6,\"type\":\"tap\",\"key\":\"search-activity\"},{\"t\":0.9,\"type\":\"type\",\"text\":\"kitchen\",\"every\":0.03}"
grep -q "Installation confirmed" "$out/search.json"
render narrow dark "$feed,{\"t\":0.8,\"type\":\"tap\",\"key\":\"feed-all\"}" 540x340
grep -q '"key": "hit-0"' "$out/narrow.json"
test "$(sqlite3 "$GTD_DB" 'select count(*) from seen')" = 0
render advance light "$feed,{\"t\":0.8,\"type\":\"tap\",\"key\":\"hit-0\"},{\"t\":1.2,\"type\":\"tap\",\"key\":\"mark-next\"}"
grep -q 'The release draft is ready' "$out/advance.json"
test "$(sqlite3 "$GTD_DB" 'select task_id from seen')" = window
render completed light '{"t":0.3,"type":"tap","key":"more"},{"t":0.6,"type":"tap","key":"history"}'
grep -q '"key": "task-movement"' "$out/completed.json"
grep -q '8 added' "$out/completed.json"
grep -q '3 completed' "$out/completed.json"
