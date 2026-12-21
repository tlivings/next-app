#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/retention.XXXXXX")
export GTD_DB="$out/retention.db"
echo "Retention evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render() {
    echo "$3" > "$out/input.json"
    target/debug/gtd --window tasks --size 1120x740 --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
render menu light '[{"t":0.3,"type":"tap","key":"task-window"},{"t":0.7,"type":"tap","key":"task-actions"}]'
grep -q '"key": "drop-task"' "$out/menu.json"
render second light '[{"t":0.2,"type":"tap","key":"task-quote"},{"t":0.5,"type":"tap","key":"task-actions"},{"t":0.8,"type":"tap","key":"drop-task"}]'
render dropped light '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"task-window"},{"t":0.5,"type":"tap","key":"task-actions"},{"t":0.8,"type":"tap","key":"drop-task"},{"t":1.1,"type":"tap","key":"dropped"},{"t":1.5,"type":"tap","key":"task-window"}]'
test "$(sqlite3 "$GTD_DB" "SELECT disposition FROM task_drops WHERE task_id='window' AND expires_ms IS NULL")" = next
render reopened dark '[{"t":0.1,"type":"tap","key":"more"},{"t":0.3,"type":"tap","key":"dropped"},{"t":0.7,"type":"tap","key":"task-window"}]'
grep -q '"key": "restore-dropped"' "$out/reopened.json"
render cleared light '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"dropped"},{"t":0.5,"type":"tap","key":"restore-window"},{"t":1.1,"type":"tap","key":"all"}]'
grep -q '"key": "task-window"' "$out/cleared.json"
test "$(sqlite3 "$GTD_DB" "SELECT is_next FROM open_tasks WHERE id='window' AND project_id='kitchen'")" = 0
render restored light '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"dropped"},{"t":0.5,"type":"tap","key":"next-quote"},{"t":1.3,"type":"tap","key":"next"}]'
grep -q '"key": "task-quote"' "$out/restored.json"
test "$(sqlite3 "$GTD_DB" "SELECT count(*) FROM task_drops")" = 0
test "$(sqlite3 "$GTD_DB" "SELECT is_next FROM open_tasks WHERE id='quote' AND project_id='kitchen'")" = 1
