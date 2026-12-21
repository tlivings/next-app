#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/selection.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Selection evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render() {
    echo "$3" > "$out/input.json"
    target/debug/gtd --window tasks --size "${4:-1120x740}" --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
render toolbar light '[]'
pick='{"t":0.2,"type":"tap","key":"task-call"},{"t":0.6,"type":"key","name":"Down","shift":true}'
render single light '[{"t":0.2,"type":"tap","key":"task-call"}]'
grep -q '"key": "details"' "$out/single.json"
render selection light "[$pick]"
grep -q '"text": "2 tasks selected"' "$out/selection.json"
if grep -q '"text": "2 selected"' "$out/selection.json"; then exit 1; fi
grep -q '"key": "panel-bulk-complete"' "$out/selection.json"
grep -q '"key": "done-call"' "$out/selection.json"
grep -q '"key": "next-call"' "$out/selection.json"
render compact dark "[$pick]" 540x680
grep -q '"key": "panel-bulk-complete"' "$out/compact.json"
render confirmation dark "[$pick,{\"t\":1.4,\"type\":\"tap\",\"key\":\"panel-bulk-delete\"}]"
grep -q '"key": "confirm-delete"' "$out/confirmation.json"
render completed light "[$pick,{\"t\":1.4,\"type\":\"tap\",\"key\":\"panel-bulk-complete\"}]"
test "$(sqlite3 "$GTD_DB" "SELECT count(*) FROM tasks WHERE id IN ('call','quote') AND completed_ms IS NOT NULL")" = 2
export GTD_DB="$out/notes.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example review -- "$GTD_DB"
render standalone dark '[{"t":0.2,"type":"tap","key":"notes"},{"t":0.4,"type":"tap","key":"new-note"},{"t":0.6,"type":"type","text":"Check the library hours.","every":0.01},{"t":1.3,"type":"tap","key":"save-note"}]'
render notes dark '[{"t":0.2,"type":"tap","key":"notes"},{"t":0.5,"type":"key","name":"a","cmd":true}]'
grep -q '"key": "panel-bulk-delete"' "$out/notes.json"
