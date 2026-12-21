#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/rediscover.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Rediscover evidence in $out"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
render() {
    echo "[{\"t\":0.25,\"type\":\"tap\",\"key\":\"review\"}$3]" > "$out/input.json"
    target/debug/gtd --window tasks --size "${4:-1120x740}" --theme "$2" --scale 1 --at 2 \
        --tree "$out/$1.json" --snap "$out/$1.png" --script "$out/input.json" 2>>"$out/rune.log"
}
sqlite3 "$GTD_DB" "UPDATE tasks SET created_ms=created_ms-11*86400000,last_activity_ms=created_ms-11*86400000 WHERE is_next=0"
render first light ''
grep -q 'Draft release notes' "$out/first.json"
target/debug/agent release note notes release-update 'Collect the changes from the team and include the new keyboard shortcuts.'
render review light ''
grep -q '"key": "review-keep"' "$out/review.json"
if grep -q 'Draft release notes' "$out/review.json"; then exit 1; fi
render next dark ',{"t":0.75,"type":"key","name":"Up"}'
test "$(sqlite3 "$GTD_DB" 'SELECT count(*) FROM review_queue q JOIN tasks t ON q.task_id=t.id WHERE t.is_next')" = 1
render keep light ',{"t":0.75,"type":"key","name":"Right"}'
grep -q 'Kept' "$out/keep.json"
render drop dark ',{"t":0.75,"type":"tap","key":"review-drop"}'
test "$(sqlite3 "$GTD_DB" 'SELECT count(*) FROM task_drops')" = 1
render undo light ',{"t":0.75,"type":"key","name":"z","cmd":true}' 540x480
test "$(sqlite3 "$GTD_DB" 'SELECT count(*) FROM task_drops')" = 0
export GTD_DB="$out/empty-next.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
target/debug/agent kitchen note quote bids 'The lowest quote leaves out installation. Ask for the full price before choosing an installer.'
sqlite3 "$GTD_DB" "UPDATE tasks SET is_next=0;
    UPDATE tasks SET maybe_later=1 WHERE id='tiles';
    UPDATE tasks SET last_activity_ms=last_activity_ms-3*86400000 WHERE id='quote';"
render scan light ''
grep -q 'The lowest quote' "$out/scan.json"
grep -q '"key": "review-others"' "$out/scan.json"
render picked dark ',{"t":0.7,"type":"key","name":"Up"}'
grep -q '"key": "review-return-quote"' "$out/picked.json"
test "$(sqlite3 "$GTD_DB" 'SELECT id FROM tasks WHERE is_next')" = quote
render returned light ',{"t":0.7,"type":"tap","key":"review-return-quote"}'
test "$(sqlite3 "$GTD_DB" 'SELECT count(*) FROM tasks WHERE is_next')" = 0
grep -q '"key": "review-next"' "$out/returned.json"
