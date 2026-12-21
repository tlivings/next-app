#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/sorting.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Sorting evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render() {
    printf '[%s]' "$2" > "$out/input.json"
    target/debug/gtd --window tasks --size "${3:-1120x740}" --theme "${4:-light}" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
menu='{"t":0.4,"type":"tap","key":"sort"}'
render menu "$menu"
grep -q '"key": "sort-updated"' "$out/menu.json"
render compact "$menu" 540x340 dark
grep -q '"key": "sort-custom"' "$out/compact.json"
render tasks '{"t":0.4,"type":"down","x":394,"y":119},{"t":0.45,"type":"move","x":394,"y":248},{"t":0.55,"type":"up","x":394,"y":248}'
grep -q 'Sort by Custom' "$out/tasks.json"
render projects '{"t":0.4,"type":"down","x":105,"y":426},{"t":0.45,"type":"move","x":105,"y":511},{"t":0.55,"type":"up","x":105,"y":511}'
render reopened ''
grep -q 'Sort by Custom' "$out/reopened.json"
test "$(sqlite3 "$GTD_DB" 'SELECT id FROM sidebar_order ORDER BY position DESC LIMIT 1')" = rust
test "$(sqlite3 "$GTD_DB" "SELECT id FROM task_slots WHERE project_id='kitchen' ORDER BY all_rank DESC LIMIT 1")" = call
render history '{"t":0.3,"type":"tap","key":"more"},{"t":0.6,"type":"tap","key":"history"}'
if grep -q '"key": "sort"' "$out/history.json"; then exit 1; fi
export GTD_DB="$out/multi.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render hover '{"t":0.4,"type":"move","x":394,"y":119}'
select='{"t":0.2,"type":"tap","key":"task-tiles"},{"t":0.6,"hold":"cmd"},{"t":0.7,"type":"tap","key":"task-call"},{"t":0.9,"hold":""}'
drag='{"t":1.2,"type":"down","x":247,"y":310},{"t":1.25,"type":"move","x":394,"y":104}'
render preview "$select,$drag"
grep -q '"key": "drop-line"' "$out/preview.json"
render block "$select,$drag,{\"t\":1.35,\"type\":\"up\",\"x\":394,\"y\":104}"
test "$(sqlite3 "$GTD_DB" "SELECT group_concat(id,',') FROM (SELECT id FROM task_slots WHERE project_id='kitchen' ORDER BY all_rank DESC)")" = call,tiles,window,quote
