#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/manage.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Management evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
cargo run --locked --manifest-path ../server/Cargo.toml -- kitchen --key-file "$out/reader.key" --register Codex
render() {
    echo "$3" > "$out/input.json"
    target/debug/gtd --window "${5:-tasks}" --size "${4:-1120x740}" --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
project='{"t":0.2,"type":"tap","key":"place-project-kitchen"},{"t":0.5,"type":"tap","key":"project-settings"},{"t":0.8,"type":"tap","key":"assign-project"}'
render refused light "[$project,{\"t\":1.1,\"type\":\"type\",\"text\":\"@codex\",\"every\":0.02},{\"t\":1.5,\"type\":\"tap\",\"key\":\"save-management\"}]"
grep -q 'Assign an agent to one task at a time' "$out/refused.json"
test "$(sqlite3 "$GTD_DB" 'select count(assignment) from projects')" = 0
project="$project,{\"t\":1.1,\"type\":\"type\",\"text\":\"Sam\",\"every\":0.02}"
render assignment light "[$project]"
grep -q 'management-input' "$out/assignment.json"
render assigned light "[$project,{\"t\":1.5,\"type\":\"tap\",\"key\":\"save-management\"}]"
target/debug/agent kitchen assigned SAM | grep -q "window"
test "$(target/debug/agent kitchen assigned Sam | grep -c 'assigned_to=')" = 4
render inspector light '[{"t":0.3,"type":"tap","key":"task-window"}]'
grep -q 'Sam · Project' "$out/inspector.json"
pick='{"t":0.2,"type":"tap","key":"task-call"},{"t":0.6,"type":"key","name":"Down","shift":true}'
render bulk dark "[$pick]"
render drop light "[$pick,{\"t\":1.2,\"type\":\"tap\",\"key\":\"panel-bulk-drop\"}]"
lib='{"t":0.3,"type":"tap","key":"settings-library"}'
render settings light "[$lib]" 560x540 settings
toggle="$lib,{\"t\":0.6,\"type\":\"tap\",\"key\":\"retention-toggle\"}"
render enabled light "[$toggle]" 560x540 settings
grep -q '90 days' "$out/enabled.json"
confirm="$toggle,{\"t\":1.0,\"type\":\"tap\",\"key\":\"inactivity-save\"}"
render preview light "[$confirm]" 560x540 settings
grep -q 'Existing dropped tasks · 2' "$out/preview.json"
test "$(sqlite3 "$GTD_DB" 'select count(expires_ms) from task_drops')" = 0
render saved dark "[$confirm,{\"t\":1.4,\"type\":\"tap\",\"key\":\"retention-confirm\"}]" 560x540 settings
test "$(sqlite3 "$GTD_DB" 'select count(expires_ms) from task_drops')" = 2
render dropped light '[{"t":0.2,"type":"tap","key":"more"},{"t":0.6,"type":"tap","key":"dropped"}]'
grep -q 'Deletes ' "$out/dropped.json"
render completed light '[{"t":0.2,"type":"tap","key":"more"},{"t":0.6,"type":"tap","key":"history"}]'
grep -q 'Yesterday' "$out/completed.json"
mention='{"t":0.2,"type":"tap","key":"task-window"},{"t":0.4,"type":"tap","key":"task-note"},{"t":0.6,"type":"type","text":"@co","every":0.02}'
render mention light "[$mention]"
grep -q 'suggest-task-note-0' "$out/mention.json"
render question light '[{"t":0.2,"type":"tap","key":"task-window"},{"t":0.4,"type":"tap","key":"task-note"},{"t":0.9,"type":"tap","key":"suggest-task-note-0"},{"t":1.1,"type":"type","text":"what do you think?","every":0.01},{"t":1.5,"type":"tap","key":"send-note"}]'
test "$(sqlite3 "$GTD_DB" "SELECT count(*) FROM mentions m JOIN notes n ON m.kind='note' AND m.source=n.id WHERE m.handle='codex' AND n.body='@codex what do you think?' AND NOT m.acknowledged")" = 1
