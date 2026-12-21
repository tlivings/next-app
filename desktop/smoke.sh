#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked
out=$(mktemp -d "$PWD/target/capture.XXXXXX")
export GTD_DB="$out/tasks.db"
echo "Capture evidence in $out"
run() {
    name=${3:-$1}
    chrome=""
    if [ "$1" = tasks ]; then chrome="--chrome"; fi
    target/debug/gtd $chrome --window "$1" --theme "$2" --at 2 --tree "$out/$name-$2.json" --snap "$out/$name-$2.png" --script "$out/input.json" 2>>"$out/rune.log"
}
entry() {
    printf '[{"t":0.1,"type":"shortcut","chord":"ctrl+alt+cmd+n"},{"t":0.3,"type":"type","text":"%s","every":0.02},{"t":0.8,"type":"key","name":"%s","cmd":%s}]' "$1" "$2" "$3" > "$out/input.json"
    run entry light
}
entry "Call Sam" Enter false
entry "Buy tea" Enter true
entry "Discard" Escape false
cargo run --locked --manifest-path ../core/Cargo.toml -- "$GTD_DB" > "$out/reopened.txt"
test "$(wc -l < "$out/reopened.txt")" -eq 2
grep -F 'title: "Call Sam", next: false' "$out/reopened.txt"
grep -F 'title: "Buy tea", next: true' "$out/reopened.txt"
for theme in light dark; do
    echo '[]' > "$out/input.json"
    run tasks "$theme"
    grep -q '"text": "Call Sam"' "$out/tasks-$theme.json"
    grep -q '"text": "Buy tea"' "$out/tasks-$theme.json"
    echo '[{"t":0.1,"type":"type","text":"Call Sam","every":0.02}]' > "$out/input.json"
    (export GTD_DB="$out/entry-$theme.db"; run entry "$theme")
    grep -q '"value": "Call Sam"' "$out/entry-$theme.json"
done
cat > "$out/input.json" <<'JSON'
[
    {"t":0.2,"type":"key","name":"Down"},
    {"t":0.4,"type":"tap","key":"task-note"},
    {"t":0.6,"type":"type","text":"Pick up 100 g of jasmine pearls on the way home.","every":0.005},
    {"t":1.4,"type":"key","name":"Enter"}
]
JSON
run tasks light linked
cat > "$out/input.json" <<'JSON'
[
    {"t":0.2,"type":"tap","key":"notes"},
    {"t":0.4,"type":"tap","key":"new-note"},
    {"t":0.6,"type":"type","text":"The library closes at six on Fridays.","every":0.01},
    {"t":1.3,"type":"tap","key":"save-note"}
]
JSON
run tasks dark notes
cargo run --locked --manifest-path ../core/Cargo.toml -- "$GTD_DB" > "$out/with-notes.txt"
test "$(grep -c '^NoteRecord' "$out/with-notes.txt")" -eq 2
grep -q 'task_id: None.*library closes' "$out/with-notes.txt"
grep -q 'task_title: Some("Buy tea").*jasmine.*sources: \[\]' "$out/with-notes.txt"
for theme in light dark; do
    echo '[{"t":0.2,"type":"key","name":"Down"}]' > "$out/input.json"
    run tasks "$theme" timeline
    grep -q 'jasmine pearls' "$out/timeline-$theme.json"
    echo '[{"t":0.2,"type":"tap","key":"notes"}]' > "$out/input.json"
    run tasks "$theme" notes
    grep -q 'library closes' "$out/notes-$theme.json"
    grep -q 'jasmine pearls' "$out/notes-$theme.json"
done
export GTD_DB="$out/review.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example review -- "$GTD_DB"
echo '[{"t":0.2,"type":"tap","key":"task-order"}]' > "$out/input.json"
run tasks light review
grep -Eq 'Created [0-9]{4}-[0-9]{2}-[0-9]{2}' "$out/review-light.json"
grep -q '2 new' "$out/review-light.json"
grep -q '"text": "1 note"' "$out/review-light.json"
echo '[{"t":0.2,"type":"tap","key":"task-order"},{"t":0.4,"type":"tap","key":"mark-seen"},{"t":0.8,"type":"tap","key":"note-delivery"},{"t":1.0,"type":"tap","key":"edit-note"}]' > "$out/input.json"
run tasks dark edit
grep -q 'Edit note' "$out/edit-dark.json"
echo '[{"t":0.2,"type":"tap","key":"task-order"},{"t":0.4,"type":"tap","key":"task-note"},{"t":0.6,"type":"type","text":"Waiting for a delivery date.","every":0.01}]' > "$out/input.json"
run tasks light progress
grep -q 'send-note' "$out/progress-light.json"
if grep -E 'Put back|Save & put back|Complete with result' "$out/review-light.json" "$out/progress-light.json"; then exit 1; fi
export GTD_DB="$out/organization.db"
cargo run --locked --manifest-path ../core/Cargo.toml --example organization -- "$GTD_DB"
echo 'ctrl+alt+k' > "$GTD_DB.quick-entry"
echo '[]' > "$out/input.json"
run settings light shortcut
grep -q 'record-shortcut' "$out/shortcut-light.json"
echo '[{"t":0.1,"type":"shortcut","chord":"ctrl+alt+k"},{"t":0.3,"type":"tap","key":"quick-project"},{"t":0.7,"type":"tap","key":"quick-project-kitchen"}]' > "$out/input.json"
run entry light destination
grep -q 'Home' "$out/destination-light.json"
grep -q 'Kitchen remodel' "$out/destination-light.json"
echo '[{"t":0.2,"type":"tap","key":"filters"}]' > "$out/input.json"
run tasks light filters
grep -q 'filter-Project-No project' "$out/filters-light.json"
echo '[{"t":0.2,"type":"tap","key":"filters"},{"t":0.6,"type":"tap","key":"filter-Project-No project"}]' > "$out/input.json"
run tasks light no-project
grep -q 'remove-Project' "$out/no-project-light.json"
grep -q 'task-tea' "$out/no-project-light.json"
if grep -q 'task-window' "$out/no-project-light.json"; then exit 1; fi
echo '[{"t":0.2,"type":"tap","key":"search"},{"t":0.6,"type":"type","text":"window","every":0.02}]' > "$out/input.json"
run tasks dark search
grep -q 'task-window' "$out/search-dark.json"
if grep -q 'task-tea' "$out/search-dark.json"; then exit 1; fi
echo '[{"t":0.2,"type":"tap","key":"place-project-kitchen"}]' > "$out/input.json"
run tasks light project
grep -q 'area-label-heading' "$out/project-light.json"
grep -q 'area-label-sidebar-kitchen' "$out/project-light.json"
grep -q 'project-settings' "$out/project-light.json"
if grep -q 'area-label-window' "$out/project-light.json"; then exit 1; fi
echo '[{"t":0.1,"type":"tap","key":"area-selector"},{"t":0.2,"type":"tap","key":"place-home"},{"t":0.5,"type":"tap","key":"place-project-kitchen"},{"t":0.9,"type":"tap","key":"task-window"}]' > "$out/input.json"
run tasks dark focused-project
grep -q 'project-settings' "$out/focused-project-dark.json"
grep -q 'details' "$out/focused-project-dark.json"
if grep -q 'area-label-' "$out/focused-project-dark.json"; then exit 1; fi
echo '[]' > "$out/input.json"
run tasks light everything
grep -q 'area-label-window' "$out/everything-light.json"
grep -q 'Everything else' "$out/project-light.json"
echo '[{"t":0.1,"type":"tap","key":"area-selector"},{"t":0.2,"type":"tap","key":"place-home"},{"t":0.4,"type":"tap","key":"new-project"},{"t":0.6,"type":"type","text":"Garden","every":0.02}]' > "$out/input.json"
run tasks light create-project
grep -q 'Garden' "$out/create-project-light.json"
echo '[{"t":0.2,"type":"tap","key":"place-project-kitchen"},{"t":0.4,"type":"tap","key":"task-call"},{"t":0.7,"type":"tap","key":"move-task"}]' > "$out/input.json"
run tasks dark move
grep -q 'Move to' "$out/move-dark.json"
echo '[{"t":0.1,"type":"tap","key":"area-selector"},{"t":0.2,"type":"tap","key":"place-home"},{"t":0.4,"type":"tap","key":"task-window"}]' > "$out/input.json"
run tasks light area
grep -q 'inherited-area' "$out/area-light.json"
echo '[{"t":0.1,"type":"tap","key":"area-selector"},{"t":0.2,"type":"tap","key":"place-home"}]' > "$out/input.json"
run tasks light focus
if grep -q 'area-label-window' "$out/focus-light.json"; then exit 1; fi
grep -q 'group-kitchen' "$out/focus-light.json"
echo '[{"t":0.2,"type":"tap","key":"task-tea"},{"t":0.6,"type":"tap","key":"task-area"}]' > "$out/input.json"
run tasks light area-picker
grep -q 'move-area-work' "$out/area-picker-light.json"
echo '[{"t":0.2,"type":"tap","key":"next"},{"t":0.5,"type":"tap","key":"done-window"}]' > "$out/input.json"
run tasks light checked
grep -q 'checked-window' "$out/checked-light.json"
echo '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"history"}]' > "$out/input.json"
run tasks dark history
grep -q 'Today' "$out/history-dark.json"
grep -q 'checked-window' "$out/history-dark.json"
echo '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"history"},{"t":0.5,"type":"tap","key":"task-shop"}]' > "$out/input.json"
run tasks dark completed
grep -q 'created-date' "$out/completed-dark.json"
grep -q 'task-note' "$out/completed-dark.json"
echo '[{"t":0.1,"type":"tap","key":"next"},{"t":0.4,"type":"down","x":460,"y":94},{"t":1.0,"type":"move","x":125,"y":118}]' > "$out/input.json"
run tasks light drag
grep -q 'Remove area' "$out/drag-light.json"
echo '[{"t":0.2,"type":"tap","key":"place-project-release"},{"t":0.6,"type":"tap","key":"done-notes"}]' > "$out/input.json"
run tasks light project-ready
grep -q 'project-settings' "$out/project-ready-light.json"
grep -q 'checked-notes' "$out/project-ready-light.json"
echo '[{"t":0.2,"type":"tap","key":"place-project-release"},{"t":0.6,"type":"tap","key":"project-settings"},{"t":1.0,"type":"tap","key":"complete-project"}]' > "$out/input.json"
run tasks dark project-completed
grep -q 'project-completed' "$out/project-completed-dark.json"
echo '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"history"}]' > "$out/input.json"
run tasks light project-history
grep -q 'area-label-project-release' "$out/project-history-light.json"
grep -q 'area-label-window' "$out/project-history-light.json"
grep -q 'history-project-release' "$out/project-history-light.json"
echo '[{"t":0.2,"type":"tap","key":"task-tea"},{"t":0.5,"type":"tap","key":"reminder"},{"t":0.7,"type":"tap","key":"tomorrow"},{"t":0.85,"type":"tap","key":"timed"}]' > "$out/input.json"
run tasks light reminder-editor
grep -q 'reminder-time' "$out/reminder-editor-light.json"
# The previous launch checkpointed the timed reminder. Save the restored draft.
echo '[{"t":1.0,"type":"tap","key":"save-reminder"},{"t":1.4,"type":"tap","key":"next"},{"t":1.7,"type":"tap","key":"upcoming"}]' > "$out/input.json"
run tasks dark reminders
grep -q 'reminder-tea' "$out/reminders-dark.json"
grep -q '"text": "1 task"' "$out/reminders-dark.json"
if grep -q 'Upcoming reminders (' "$out/reminders-dark.json"; then exit 1; fi
echo '[{"t":0.2,"type":"tap","key":"task-call"},{"t":0.5,"type":"tap","key":"reminder"},{"t":0.9,"type":"tap","key":"save-reminder"},{"t":1.3,"type":"tap","key":"reminders"}]' > "$out/input.json"
run tasks light reminder-list
if grep -Eq 'reminder-call|Now and earlier' "$out/reminder-list-light.json"; then exit 1; fi
grep -q '"text": "1 upcoming reminder"' "$out/reminder-list-light.json"
grep -q '"text": "9:00 AM"' "$out/reminder-list-light.json"
grep -q '"text": "Tomorrow at 9:00 AM"' "$out/reminders-dark.json"
if grep -q '"text": "Upcoming' "$out/reminder-list-light.json"; then exit 1; fi
grep -q 'reminder-tea' "$out/reminder-list-light.json"
echo '[{"t":0.1,"type":"tap","key":"more"},{"t":0.2,"type":"tap","key":"task-quote"},{"t":0.6,"type":"tap","key":"task-actions"},{"t":0.9,"type":"tap","key":"maybe-later"},{"t":1.2,"type":"tap","key":"later"}]' > "$out/input.json"
run tasks light maybe-later
grep -q 'task-quote' "$out/maybe-later-light.json"
echo '[]' > "$out/input.json"
run tasks light attention
if grep -Eq 'task-quote|later-group' "$out/attention-light.json"; then exit 1; fi
grep -q '0 overlapping elements' "$out/rune.log"
if grep 'overlaps the traffic lights' "$out/rune.log"; then exit 1; fi
