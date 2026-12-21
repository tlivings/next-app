#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/attention.XXXXXX")
export GTD_DB="$out/attention.db"
echo "Attention evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render() {
    target/debug/gtd --window "$1" --size "$2" --theme "$3" --scale 1 --at 2 \
        --tree "$out/$4.json" --snap "$out/$4.png" --script "$out/input.json" 2>>"$out/rune.log"
}
echo '[{"t":0.2,"type":"tap","key":"task-tea"},{"t":0.5,"type":"tap","key":"reminder"},{"t":0.9,"type":"tap","key":"save-reminder"},{"t":1.2,"type":"tap","key":"next"},{"t":1.5,"type":"tap","key":"reminder-tea"}]' > "$out/input.json"
render tasks 1120x740 light reminder
if grep -Eq '"key": "(maybe-later|dismiss-reminder|remind-later|reminder-make-next|keep-active)"' "$out/reminder.json"; then exit 1; fi
echo '[{"t":0.2,"type":"tap","key":"next"},{"t":0.5,"type":"tap","key":"reminder-tea"}]' > "$out/input.json"
render tasks 820x740 dark narrow
echo '[{"t":0.2,"type":"tap","key":"next"},{"t":0.5,"type":"tap","key":"reminder-tea"},{"t":1.0,"type":"tap","key":"task-actions"}]' > "$out/input.json"
render tasks 1120x740 light menu
for action in dismiss-reminder remind-later reminder-make-next; do
    grep -q "\"key\": \"$action\"" "$out/menu.json"
done
echo '[{"t":0.2,"type":"tap","key":"next"},{"t":0.5,"type":"tap","key":"reminder-tea"},{"t":0.8,"type":"tap","key":"task-actions"},{"t":1.1,"type":"tap","key":"reminder-make-next"},{"t":1.4,"type":"tap","key":"next"}]' > "$out/input.json"
render tasks 1120x740 dark promoted
grep -q '"key": "task-tea"' "$out/promoted.json"
if grep -q '"key": "reminder-tea"' "$out/promoted.json"; then exit 1; fi
cargo run --locked --manifest-path ../core/Cargo.toml -- "$GTD_DB" > "$out/reopened.txt"
grep -q 'id: "tea".*next: true.*reminder_ms: None' "$out/reopened.txt"
echo '[{"t":0.2,"type":"tap","key":"settings-library"},{"t":0.5,"type":"tap","key":"inactivity-next-plus"},{"t":0.8,"type":"tap","key":"inactivity-later-toggle"},{"t":1.2,"type":"tap","key":"inactivity-save"}]' > "$out/input.json"
render settings 560x540 dark policy-edited
echo '[{"t":0.2,"type":"tap","key":"settings-library"}]' > "$out/input.json"
render settings 560x540 light policy-reopened
test "$(sqlite3 "$GTD_DB" "SELECT next_days FROM inactivity_policy WHERE later_days IS NULL")" = 4
grep -q '"key": "inactivity-next-plus"' "$out/policy-reopened.json"
if grep -q '"key": "keep-active"' "$out/menu.json"; then exit 1; fi

export GTD_DB="$out/inactive.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example attention -- "$GTD_DB"
echo '[]' > "$out/input.json"
render tasks 1120x740 light active
grep -q '"key": "task-measure"' "$out/active.json"
grep -q '"key": "task-order"' "$out/active.json"
if grep -q '"key": "task-shelves"' "$out/active.json"; then exit 1; fi
echo '[{"t":0.1,"type":"tap","key":"more"},{"t":0.3,"type":"tap","key":"later"},{"t":0.7,"type":"tap","key":"task-shelves"}]' > "$out/input.json"
render tasks 1120x740 dark shelved
grep -q '"key": "task-shelves"' "$out/shelved.json"
cargo run --locked --manifest-path ../core/Cargo.toml -- "$GTD_DB" > "$out/swept.txt"
grep -q 'id: "measure".*next: false.*maybe_later: false' "$out/swept.txt"
grep -q 'id: "shelves".*maybe_later: true' "$out/swept.txt"
grep -q 'id: "order".*reminder_ms: Some.*maybe_later: false' "$out/swept.txt"
grep -q 'id: "finish".*next: true.*maybe_later: false' "$out/swept.txt"
test "$(sqlite3 "$GTD_DB" "SELECT count(*) FROM changes WHERE kind='ApplyInactivity'")" = 2
echo '[{"t":0.3,"type":"tap","key":"settings-library"}]' > "$out/input.json"
render settings 560x540 light defaults
