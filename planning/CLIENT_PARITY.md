# Building a Next client

Start with one row below. Run its example on an isolated library, build the interaction, then check what the person sees and what a fresh read returns. The [Mac guide](../desktop/README.md) and [iPhone guide](../ios/README.md) describe the controls. The [requirements](PRD.md) include future work. Use the [iOS audit](IOS_VERIFICATION.md#stage-7-desktop-to-phone-audit) to distinguish implemented interactions from outstanding checks.

Parity means the same choices, defaults, durable outcomes and recovery for the same role and facts. A phone can use a sheet for the inspector and a menu for a drag. Record the equivalent path. A missing action is a gap. A desktop-only shortcut is a platform difference.

### Late replies and navigation

Enter two queries, deliver the first result last, then close search while a refresh is pending. Only the current result may render. Closing restores the previous focus once. For writes, send two notes and keep typing a third. A failed save must preserve the corresponding draft and its operation ID. Reopening agent settings after a pending invitation must read current access without copying the dismissed ticket. See [search](../desktop/src/search.rs), [note retry](../desktop/src/tests.rs) and [agent settings](../desktop/src/preferences.rs).

## Run the headless cases

From the repository root, run all 25 cases or select a named case by its lowercase ID with an underscore. For the reminder boundary case use the filter `reminder_look_ahead`. The second command runs the four SYNC-02 cases.

```sh
(cd core && cargo test --locked --test client_parity)
(cd core && cargo test --locked --test client_parity sync_02)
```

The [headless client](../core/tests/support/headless.rs) uses the public Rust application contract. Each test creates disposable SQLite libraries. The [local cases](../core/tests/client_parity.rs) and [replica cases](../core/tests/parity/replicas.rs) open fresh connections to verify results. Pairing and transport run in process. No installed app, project binding, server or real peer is needed.

| Vector | Executable behavior | Runs |
| --- | --- | --- |
| CAP-01 to CAP-05 | Compare contextual and quick capture, hold a SQLite writer lock through a failed save, retry and cancel, apply filtered defaults, close a project elsewhere and resume a draft after restart. | 5 |
| CAP-06 | Interrupt before submission and recreate the checkpoint left after a successful save. Verify denied draft access, stable IDs, one task and a clear editor on standalone and both replica scopes. | 3 |
| VIEW-01 and TASK-01 | Check filtered membership and unchanged activity. Rename, search and toggle Next from a list and details. Verify order and history. | 2 |
| TASK-03, NOTE-02 and TIME-03 | Review conflicting titles, note corrections and reminders. Retry the reviewed command without a second effect. | 3 |
| `interrupted_edit` | Recover an owner edit after restart with the same attempt, deny unauthorized access and skip committed work. Checked locally on Mac only. | 1 |
| EDIT-01 | Fail the last write in a batch and verify rollback. Retry, make a later edit and replay the original batch. | 1 |
| TIME-01 | Check the reminder boundary offline and after sync with the same supplied clock. | 1 |
| SYNC-01 | Restart offline, lose an accepted capture reply, then reconcile one task and its attributed note on both grant types. | 2 |
| SYNC-02 | Reject agent and stale resolutions, preserve unrelated work, then keep main or submit a reviewed replacement under each grant type. | 4 |
| SYNC-03 | Pause between exchanges. Save during a pull, restart after acceptance and confirm without another push under both grants. | 2 |
| E6–E8 | [Offline edits, Review and maintenance](../core/tests/support/mechanics.rs) across restarts. Filter with `offline_edits_review`. | 1 |

**Headless Rust · passes.** The original 24 cases passed on macOS arm64 and the iOS 27.3 simulator with Rust 1.93.0, working tree based on `8115f7b`. The four SYNC-02 runs also passed separately offline. Both rejection paths preserved the dispute. Both reviewed choices converged with unrelated work intact and zero outstanding operations.

A restart here drops the client and reopens its database. The post-commit interruption in CAP-06 restores the saved checkpoint explicitly. These checks do not exercise process termination, native controls or network transport. Other vector IDs retain their individual references below.

For another client, start with a vector’s setup and expected result. Exercise the equivalent action through that client, then check the same IDs, membership and history with a fresh read. Keep the independent assertions when replacing the headless interaction. A passing Rust case leaves the native client untested until it passes its own check.

## Where to start in the source

| Responsibility | Entry point | What the client supplies |
| --- | --- | --- |
| Interaction | [Capture panel and worker](../desktop/src/main.rs), [Home](../desktop/src/home.rs), [views](../desktop/src/views.rs) | Selection, focus, filters, draft, pending gesture, explicit target and navigation. Keep identity stable when rows move. |
| Decisions and writes | [Interactive](../core/src/interactive.rs), [TaskWrite](../core/src/task_write.rs), [LibraryWrite](../core/src/library_write.rs) | Authenticated access, reviewed values, operation ID and decision time. Call the shared operation. Keep eligibility and conflict rules in Rust. |
| Local effects | [Library store](../core/src/store.rs), [maintenance](../core/src/maintenance.rs) | A local store and worker. Let the core commit the change or queue it durably. Ask whether this installation can run shared jobs. |
| Task lists | [TaskSnapshot and TaskView](../core/src/task_view.rs), [filters](../core/src/task_view/filters.rs), [actions](../core/src/task_view/actions.rs) | Supply local time, area focus, project scope, search, filters, disclosure state and any checked slots. |
| Display | [Snapshots::read_snapshot](../core/src/application.rs), [desktop reload](../desktop/src/workspace.rs) | Read related projections together. Refresh after local and external changes. Preserve local drafts and distinguish pending work from confirmed history. |
| Replication | [Client](../core/src/client.rs), [Sync](../core/src/sync.rs), [Outbox](../core/src/outbox.rs), [pass](../core/src/pass.rs) | Wake on launch, foreground and reconnect. Drive the shared pass and render status and conflicts. The machines own ordering, retries and reconciliation. |
| Device effects | [Notifications](../desktop/src/notifications.rs), [shortcut](../desktop/src/hotkey.rs), [settings](../desktop/src/preferences.rs) | OS permissions, scheduling, secure credentials, lifecycle, input and accessibility. Report actual delivery results to the core. |

### Owner commands

Use [TaskView::projection](../core/src/task_view/actions.rs) for owner task controls. For example, `view.projection(task).offers.toggle_next` is absent on a completed task. On a dropped task, `offer.command(operation_id)` restores that specific drop into Next. A rename offer needs the proposed title and captures the displayed title automatically. Send the resulting `TaskWrite` through the normal owner path. Refresh after admission and review stale input before trying again. See the [offer cases](../core/tests/task_view.rs).

Use `view.selection_offers(&tasks)` for multi-selection. Bind the offer at display time and pass the current selected IDs to `commands` before allocating operation IDs. Assignment and movement retain their bound targets while the picker is open. An unavailable target requires a new selection. A conflict replacement uses the offered expected title and a fresh operation ID. Re-read conflicts if the title changes.

Pass `&dyn Queries` to a read handler. Give the owner submission handler `&mut dyn Interactive`. The host supplies authenticated access and decision time. MCP uses scoped `AgentCommands`. The [compiled rename example](../core/src/interactive.rs) shows how to bind a command and read back the task without losing a successful admission.

```rust
use gtd_core::{Access, Error, Interactive, Outcome, TaskWrite};

fn save(client: &mut dyn Interactive, access: Access<'_>, write: TaskWrite, now: i64)
    -> Result<Outcome, Error>
{
    client.execute_outcome(access, write.into(), now)
}
```

Save the original operation ID before submitting. Use `LibraryWrite` directly for organization, review, view order and policies. `LibraryWrite::review` takes a source of random draws. Use `execute_batch` for a locally atomic selection and track each outcome in input order. The older `execute` and `execute_tasks` helpers return admission alone. Each queued operation settles independently. Direct helpers such as `capture_in` require an active authority and can fail on a replica.

Use `outcome.changes` to skip confirmed unchanged edits, refresh affected records or reload a scoped snapshot. Pending targets can remain visible. Use `outcome.project(|| client.detail(access, id))` when a detail is useful. If that read fails, keep the admission and retry the query alone.

A successful call sets `outcome.admission` to `Admission::Pending` for a durable local save or `Admission::Accepted` for an authority decision. Sequence and revision are optional. A local refusal returns the specific `Error`. Preserve input and correct the cause. After interruption, read `command_status(access, operation_id)` on the originating installation. Use the same ID only for identical intent.

| Status | Client action |
| --- | --- |
| Pending | Show saved locally. Leave delivery to the outbox. |
| Reconciling | A send may have succeeded. Let sync recover the receipt. |
| AwaitingProjection | Acceptance is known. Wait for the local copy to catch up before showing a confirmed change. |
| Confirmed | Read the current projection. Later edits may already have changed it. |
| Conflict | Read `replication_conflicts`. Use `resolve_conflict` for the reviewed choice. A replacement has its own operation ID. |
| Reviewed | The original dispute was addressed. Check any replacement separately. |
| Denied | Explain the refusal and check the grant. |
| Uncertain | Preserve the draft. Check evidence before submitting any replacement. |
| No record (`None`) | This installation has no matching evidence. Absence alone cannot authorize a new operation. |

See the [headless contract tests](../core/tests/interactive.rs) for complete examples, including restart after an accepted write loses its reply.

### Recover a stale edit

Use [edit drafts](../core/src/edit_draft.rs) alongside the native text field or picker. Keep one draft per open editor. The host owns input, focus, the pending flag and explicit cancellation. Call `checkpoint_editors` with the complete set of local drafts on input, before submission and after dismissal. Call `recover_editors` as owner on startup. Resume the saved comparison and operation ID for unchanged inputs. Show conflicts before allowing explicit replacement. The desktop checkpoint covers title, note, task thread and reminder editors.

1. Start a `TitleDraft` or `ReminderDraft` with the displayed task. For notes use `NoteDraft::new(task_id)` with an optional parent or `NoteDraft::edit` with the displayed record.
2. On Save call `prepare` with the field value and a fresh ID generator. A note yields its ID and a `TaskWrite`. Wrap title updates in `TaskWrite::Update`. For reminders pass a local day, a day and time or `None` to clear. Call `ReminderSave::resolve` on the storage worker before wrapping the update.
3. Submit through `Interactive::execute_outcome`. Close on accepted or pending. Preserve input on failure. Identical retries reuse IDs. After an uncertain result check operation status before changing intent.
4. Feed `TitleConflict` or `NoteConflict` values to `changed_elsewhere`. For a stale reminder supply the refreshed task. If it returns false, leave the editor and review task availability. Otherwise show the saved value (including Off) beside the draft. Cancel keeps the saved value. Only explicit replacement or clear prepares another attempt against that version. Repeat review if another writer wins again.

Run `(cd core && cargo test --locked --offline --test client_parity editing::)` for the [three races and batch rollback](../core/tests/parity/editing.rs).

### Verify transactional edits

Run these from the repository root on isolated libraries.

```sh
(cd core && cargo test --locked --offline --test client_parity edit_01)
(cd core && cargo test --locked --offline --test interactive edit_effects)
(cd core && cargo test --locked --offline --lib edit_effects)
```

[EDIT-01](../core/tests/parity/editing.rs) submits a title, day reminder, append and correction together through `execute_tasks`. An injected SQLite failure on the correction must roll back all four writes and receipts. Reuse the same command IDs after rollback. After a later rename, replay must return the original receipts and leave the newer title visible on both the task and its note. Reusing the rename ID with different text must fail.

[Activity checks](../core/tests/interactive.rs) use supplied times on main, project and whole-library copies. Trimming a correction to the saved body advances its revision without resetting inactivity. Changed text restarts the clock once. Both replica scopes converge on the authority’s decision time after catch-up. [Decision tests](../core/src/edit_effects.rs) check the exact reminder instant, a stale dismissal and a satisfied rename without SQLite.

### Sync a paired copy

Run one sender per library. On process restart call `restart_replication()` once before starting a fresh [pass](../core/src/pass.rs) with `db.replication_state()?.start_pass()`. Supply elapsed retry time through `tick_replication`. Keep transport and lifecycle deadlines in the host.

- Call `pass.step(&mut db, exchange)` for at most one exchange outside the transaction. Check the time and stop request before each step. A step can wait on transport, so bound its timeout too. Use `run` for a fixed exchange budget.
- On `More`, keep the pass to resume the same queue boundary. If the process exits, discard the pass and restart from SQLite. On `Waiting`, respect retry delays. On `Stopped`, show the reason.
- Render `progress.health()`. Only `Complete` with no outstanding changes is `Synced`. Show pending counts separately from conflicts, denied and uncertain edits. Schedule another pass for later saves. Between passes use `db.installation_status(Owner)?.health(health)` to clear a stale green indicator. An empty queue alone cannot earn green.

Run `(cd core && cargo test --locked --offline --test client_parity sync_03)` for both grant types.

### Trace a capture

1. On startup call `recover_capture(Owner)` on the file-backed library. Resume any returned [CaptureDraft](../core/src/capture_draft.rs) on the next capture action. For a new draft use `CaptureDefaults::default()` for Quick entry or `CaptureDefaults::for_view` for a contextual action. Supply the selected day from the local calendar if a reminder is requested.
2. Call `draft.edit(fields)` on changes. Serialize `checkpoint_capture(Owner, Some(&draft))` on the storage worker while the title or assignee has text. Use `None` to discard. On explicit save call `draft.prepare(make_next, people, id)` with the known participants and a closure that returns a fresh ID string on each call. Then call `capture_outcome(Owner, &mut draft, now)`. Reuse the draft on failure. The core checkpoints the exact attempt and routes it through `Interactive::execute_outcome`.
3. [Capture decision](../core/src/lib.rs) compares the command, actor, prior receipt and task existence. Creation and replay are distinct. The [store](../core/src/store.rs) handles transactions and replica admission. An identical retry must yield one task.
4. Both successful admissions let the editor close. Pending still requires sync. Read `rows`, `detail` and `replica_status` to check placement and pending work. A failure keeps the draft available.
5. Run CAP-02, CAP-05 and CAP-06 below. Then run SYNC-01 with a paired copy. A successful local save alone cannot prove delivery.

The capture decision is a pure function. Other paths combine reads and writes inside a transaction. The replication machines update their own state. The host keeps interaction state across frames and supplies it to the shared projections.

### Project a task list

Read the owner snapshot in one `Snapshots::read_snapshot` transaction. Use the selected installation’s local clock. A project reader requesting this owner snapshot receives `Error::Denied`. Use `Queries::rows` with the authenticated project scope for a scoped task list. The [headless cases](../core/tests/task_view.rs) run from `core` with `cargo test --locked --test task_view`. They share the [focus fixture](../core/tests/support/focus.rs) with the desktop tests.

```rust
use gtd_core::{Access, Snapshots, Error, List, task_view::{Filter, TaskSnapshot}};

fn next_ids(db: &impl Snapshots, now: i64, area: &str) -> Result<Vec<String>, Error> {
    let snapshot = db.read_snapshot(|q| TaskSnapshot::read(q, Access::Owner, now))?;
    let mut view = snapshot.view(List::Next);
    view.focus = Some(area);
    view.filters = &[Filter::Notes(true)];
    Ok(view.selectable_tasks().iter().map(|t| t.id.clone()).collect())
}
```

- `count(list)` gives the sidebar total within the focused area before search or filters. `visible()` gives ordered task rows. The Reminders view lists and counts only occurrences strictly after the snapshot time. Mac and iPhone pin Today and let you expand gaps. Neither adds selectable tasks. See `reminder_timeline_keeps_today_fixed`. In Next, render `reminders().surfaced`, chosen rows and the optional upcoming section. `selectable_tasks()` returns unique targets in display order. Use `timeline()` to interleave completed tasks and projects.
- Set `scope` to a project location for a project view. Use `matching_tasks()` to count collapsed Maybe Later rows. Ask `view().facets(...)` and `options(...)` for filter choices. Reconcile per-view filters after area or project changes.
- Before completion, use `checked` to record selected rows. Merge the returned slots in index order into `kept`, retain confirmed completions on refresh and clear them on navigation or focus change. Checked rows stay visible and selectable for inspection and notes. Bind the checkbox to the matching owner reopen offer and checked slot. Retain reminder dates for display only until reopened.
- Resolve stable IDs with `action_target`, then use `projection(task).offers` or `selection_offers(&tasks)`. Use `selectable` and `can_reorder` for list gestures. Editable tasks support rename, assignment, filing, completion, shelving or returning, and drop. Dropped tasks can restore directly or into Next. Completed tasks still allow inspection and deletion preview. The command independently checks access and current state.

## Settings inventory

| Desktop setting | iPhone counterpart |
| --- | --- |
| This device → Appearance | App settings → Appearance offers System, Light and Dark. Each installation remembers its own choice. |
| This device → Quick Entry shortcut | The customizable global keyboard shortcut belongs to macOS. iPhone offers Quick Entry from the Home Screen. |
| Library → inactivity | App settings → Task automation lets a whole-library owner set or disable each interval. Remove from Next starts at 3 days and Move to Maybe Later at 14. A pending reminder protects the task. |
| Library → dropped and completed task retention | Task automation has a separate switch and editable day count for each. Review changes shows affected tasks, linked notes and results before saving. Only the authority performs cleanup. Project-only devices cannot change library-wide rules. |
| Notifications | Settings → Identity sets the local mention handle. Independently enable agent completions, mentions and timed reminders per device. Verify that switching off Mentions silences the next matching agent note on that device while it remains in Activity. A running Mac uses local notifications. A whole-library iPhone uses [APNs](../server/linux/README.md#automatic-iphone-notifications) and a private phone schedules reminders locally. |
| Sync → pairing, status and recovery | The iPhone can scan an invitation, check status, retry, review conflicts, stop syncing or return to its private library. Title conflicts accept an edited resolution. Other rejected changes expose their draft for review. |
| Hosting, invitations, listener configuration and agent access | Desktop manages connections, issues invitations and administers agent grants. iPhone joins as a client. |

Run `ios/phone.py SIMULATOR_UDID --automation` for the standalone editor. Run `ios/services.py SIMULATOR_UDID --automation` for owner replication and add `--project` for the project-only access boundary.

## Behavior vectors

Use a fresh owner library per case unless pairing is specified. Create Work and Home areas, a Work project P and an unfiled task U as needed. Give records distinct IDs. Use a fixed local day and supplied time for calendar cases. For mutations, compare the visible result with a fresh authorized read after reopening. For passive actions compare activity and membership before and after.

The last column gives a search term in the [desktop runtime tests](../desktop/src/tests.rs) unless linked elsewhere. These are starting points for assertions. A reference can cover only part of a case. Each client needs its own evidence.

### Capture, navigation and organization

| ID | Setup and action | Expected behavior | Reference |
| --- | --- | --- | --- |
| CAP-01 | In P, create A from the toolbar and B from global Quick entry. Explicitly file C in Home, then start another quick entry. | A belongs to P and inherits Work. B is unfiled. C belongs to Home. The next quick entry starts unfiled. | `project_toolbar_and_global`, `quick_entry_chooses` |
| CAP-02 | Block storage, save “Call Sam”, restore storage and submit twice. Cancel a second draft. | Error leaves the original text editable. Retry creates one task with its original ID. The canceled draft creates none. | `capture_cancel_retry_and_reopen`, [receipt tests](../core/tests/capture.rs) |
| CAP-03 | Create from Next filtered to Work. Repeat from Reminders filtered to P. | Preserve location and the view default together. Next starts selected in Next. Reminders starts with a reminder and Next off. Neither setting leaks into global entry. | `toolbar_combines_view_defaults` |
| CAP-04 | Close P elsewhere while a new task for P is being typed. Save. | Explain the closure and keep the draft. Saving elsewhere requires a new choice. No silent move. | `closing_a_project_during_toolbar` |
| CAP-05 | Type a title and assignee, choose P and a timed reminder. Interrupt after checkpoint. Reopen via another capture action. Repeat with a contextual Next draft, then cancel. | Original fields and destination survive. No task appears before save. Cancel leaves no draft on restart. | [Rune](../desktop/src/tests.rs) `interrupted_quick_entry`, `recovered_context` |
| CAP-06 | Interrupt after preparing a save. Restore, retry unchanged twice, then simulate interruption after commit before draft cleanup. Repeat offline on both replica scopes. | The original IDs produce one task. An accepted or pending operation leaves no editor on restart. Agents cannot read or discard the draft. | [Headless](../core/tests/interactive.rs) `interrupted_capture`, `pending_capture`, `failed_capture` |
| TASK-01 | Rename U, search for the new title, toggle Next from the list and clear it in details. | Search and details agree. U stays open in All tasks with its original order and history. | `sidebar_and_inspector`, [edits](../core/tests/edit.rs) |
| EDIT-01 | Fail a correction at the end of a mixed edit batch. Retry and replay after another rename. | No partial updates or receipts. Replay preserves newer work. Changed intent under an old ID is refused. | [Batch checks](../core/tests/parity/editing.rs) |
| MAC-01 | Open a task, hover its completion circle and click once. Repeat with Reduce Motion. | On Mac the inspector fades in, or appears immediately with Reduce Motion. Hover previews a check without writing. Completion leaves the checked row in its slot. | `task_feedback_keeps_targets_stable`, visual check for the hover preview |
| TASK-02 | Check two tasks out of order. Leave the view and return. | Checked rows hold their slots until navigation. Completed shows both with completion dates. Neither remains active. | `checking_multiple_tasks`, `focus_filters_notes` |
| TASK-03 | Rename while another writer changes the title twice. | Review each saved title. Retry the final replacement without another revision. | [Title draft](../core/tests/parity/editing.rs) |
| VIEW-01 | Load the shared fixture. Focus Home, filter to Next with notes and search for “wind”. Switch to Work. | All tasks starts with Tiles, Window, Tea. Home shows Window with a sidebar total of two. Work shows no match. | [Headless](../core/tests/task_view.rs) `focus_and_filters`, [Rune](../desktop/src/tests.rs) `rendered_order_filters` |
| VIEW-02 | Give chosen Tea and unchosen Window due reminders. Give unchosen Tiles a future reminder. Expand upcoming. | Next counts two. Selection contains Tea once, Window and then Tiles. Reminders lists and counts only Tiles. At its scheduled time Tiles leaves Reminders and appears in Next. Only surfaced occurrences offer dismissal. | `reminders_count_once`, `reminders_sidebar_scopes`, `reminder_look_ahead` |
| VIEW-03 | Change All to Updated, reorder two Kitchen tasks, switch to Custom. Complete both and close Kitchen. | Group order preserves unfiled Tea. Project sections stay distinct. Home history shows Kitchen, Tiles and Window newest first. | `updated_and_custom_order`, `completed_timeline`, `sorting_projects_groups` |
| IOS-ORDER | At standard and accessibility text sizes, choose Updated, hold a title and drag across several rows in both directions. Move a nonadjacent selection together. Relaunch and drag a Library project. | The full row follows the finger. Neighbors slide aside for a single item. A badge counts selected tasks. The view uses Custom, the selection keeps display order and downward drags leave pull-to-refresh idle. | [testDragOrder](../ios/Tests/PhoneTests.swift) and [SQLite checks](../ios/phone.py) with `--ordering` |
| IOS-LIBRARY | Reorder two Library projects, close one after finishing its work, then open it from Completed. Use Back to return to the timeline and reopen the project. | Library retains saved project order and the closed project shows its completed tasks. Reopening keeps the tasks completed. Area focus remains available inside the Library paths. | [Phone navigation and organization cases](../ios/Tests/PhoneTests.swift) |
| VIEW-04 | Inspect a checked row, a task in Completed, a shelved task and a dropped task. | Checked rows accept notes and can be unchecked in place. Completed allows deletion preview. Shelved tasks can enter Next but cannot schedule reminders. Dropped offers restore. | `checked_slots`, `retained_task_accepts_notes`, `project_sections_hidden`, `rendered_order_filters` |
| ORG-01 | Create a project without an area. Give its task a direct area, then assign the project to Work. Switch between Home, Work and Everything. | Task keeps its project. Work now owns the inherited area. Lists, counts, notes and history follow focus. Everything removes the restriction. The Mac shows the area beside the project title only in Everything. | `everything_labels_direct`, `inspector_keeps_the_project`, [organization](../core/tests/organization.rs) |
| ORG-02 | Try to finish P with open work, finish the tasks, close P, then reopen P. | Resolve open tasks first. Completed retains the project and its notes. Reopening restores the project while its completed tasks stay finished. | `project_has_its_own_completion` |
| LIST-01 | Select A and C among A, B, C, D. Move them after D. Switch to Updated, append a note to B, then return to Custom. | Custom shows B, D, A, C. Updated puts B first. Other view orders stay independent. | `non_adjacent_selection`, `sorting_adopts_updated` |
| LIST-02 | Select disjoint tasks, cancel a move, then assign, move or shelve the selection. | Cancellation changes no records. Only selected tasks change. Shelving clears Next and reminders. | `bulk_assign_move`, `selection_cancels` |
| LIST-MAC | Drag across a row boundary during an unrelated library refresh. Release a project between two sidebar rows. | The preview stays stable through small pointer reversals and unrelated refreshes. The drop saves the previewed order. Removing the dragged task cancels the gesture. | `drag_survives_unrelated_refresh`, `drag_project_keeps_the_insertion_point` |

### Context, attention and recovery

| ID | Setup and action | Expected behavior | Reference |
| --- | --- | --- | --- |
| NOTE-MAC | Type a task note, switch tasks and return. Submit with Return, then type a second note with Shift+Return between lines. | The first draft survives switching tasks within the session. Return and the arrow leave focus in the composer. Each submission appends once in chronological order. An unconfirmed write can be retried with its original ID without losing later typing. | `task_note_return_keeps_focus_and_separates_drafts`, `task_note_delayed_save_keeps_later_typing_and_retries_the_same_write`, `task_note_history_follows_the_latest_save_as_the_field_grows`, `linked_notes_and_standalone` |
| NOTE-THREAD | Switch between task, project and independent conversations. Send with Return and the arrow. Leave a draft, restart and return. | On Mac, every row opens the same chronological thread with a persistent input. Clicking an entry opens the reader. Drafts follow the conversation, including through conversion. Replies preserve review. | `notes_inline_replies_keep_drafts_separate_across_switches_and_restart`, `notes_conversations_share_manual_review`, `notes_project_updates_topics_copy_and_convert` |
| NOTE-SELECTION | Search only by title and press ⌘A. Then select a range of conversations. | Conversation selection offers copy only. Matching copy excludes unrelated messages. A title without entries remains searchable and has no message preview. | `notes_title_hit_selects_only_the_subject`, `title_only_conversion_is_not_a_message` |
| NOTE-ORDER | Correct an older message. Open a project update during a filtered search. | Last updated moves the conversation without moving the message. Opening the project leaves that search intact. | `notes_correction_moves_subject_but_keeps_entry_order`, `notes_project_update_preserves_search_and_opens_project` |
| NOTE-BROWSE | Filter two conversations to a project and an older matching message. Sort by creation, reverse and sort by title. | Full conversations determine ordering. Copy matches omits unrelated entries. Copy entire conversation includes them. | `notes_sort_filter_and_copy_only_matching_entries` |
| NOTE-PROJECT | Open the project title, send two notes and visit a task. Open Project settings. | Normal entry collapses Details. Settings expands it. The count matches task history (“No notes yet”, “1 note”, “2 notes”) and aligns with Details on iPhone. The composer stays below the project thread. Mac deselection restores the prior inspector. iPhone Back restores the list. Task drafts and updates stay separate. | `project_inspector_restores_drafts_and_disclosure_after_task_selection`, `project_settings_open_expanded_and_escape_closes_the_inspector`, `ios/phone.py DEVICE --projects` |
| NOTE-FILE | Switch Quick entry to Note, add a project update, start an independent topic and reply. | Mac keeps the draft, pins the project thread and copies selected conversations in order. Project Markdown includes direct updates and the checklist. | `notes_quick_capture_switches_without_losing_text`, `notes_project_updates_topics_copy_and_convert` |
| NOTE-CONVERT | Convert a Review candidate, undo, then convert with unseen history, copy and mark one seen. Try Undo with stale content or an elapsed reminder. | Opening and copying preserve review. A stale conversion leaves the latest content intact. A disconnected owner can convert and restart. | `notes_review_can_keep_a_candidate_as_reference_and_undo`, `notes_conversion_keeps_unseen_and_supports_explicit_review`, `conversion_checks_history_and_survives_offline_undo`, `conversion_restores_only_a_live_reminder_and_rejects_later_edits` |
| NOTE-JUMP | Open a long history in task details and Notes. Jump to newest and switch to a short history. | The Mac link remains at the bottom of a scrollable history and disappears when everything fits. Unseen state stays unchanged. | `jump_to_newest_tracks_overflow_without_marking_history_seen` |
| COPY-MAC | Copy tasks with ⌘C, as Markdown with ⇧⌘C or with notes from the menu. | Preserve visible order. Only Copy with Notes includes task history. Text fields retain native shortcuts. | `copy_tasks_keeps_visible_order_and_history_is_explicit` |
| NOTE-01 | Save a standalone note and a long task note. Complete the task, add another note and search offline. | On Mac, check the area beside the task title in Everything and the completion badge beside the timestamp. Preview shows up to three lines. Open reads the full text. On Mac, copy it, open a sibling note and follow the linked task from its status and project details. Standalone notes omit the task card. Edit is explicit. Linked notes keep their parent and authorship. Adding one does not reopen the task. | `linked_notes_and_standalone`, `previews_clamp`, `notes_group_by_parent_and_reader_opens_the_task` |
| NOTE-02 | Edit one note from two clients. Save B, then save A against the previous text. | A keeps its draft and sees the conflict. B’s text remains until explicit replacement after review. | `edit_note_preserves_draft` |
| IOS-NOTE | Filter task notes to an older message and open its preview. Tap Done, then Back. Repeat from Search. | The exact entry opens read-only over its task. Done reveals the entry in task history. Back restores the originating filter or query. | [Phone Notes checks](../ios/Tests/PhoneTests.swift) |
| FIND-01 | Filter a list, select U, open library search, rapidly change queries, preview a result and cancel. Repeat and open a completed result. | Latest query wins. Cancel restores selection and local filter. Opening reaches the identified record in its proper view. | `library_search_escape`, `library_search_handles`, `library_search_opens` |
| FIND-02 | On iPhone search for an active task and tap its checkbox, then undo and tap its title. | Completion moves the result to Completed in the same query. Undo restores the active result. Tapping the title opens the task and Back preserves the query. | [iPhone Search interaction](../ios/Tests/PhoneTests.swift) |
| IOS-NAV | Expand Upcoming reminders on Next, open a reminder, go Back and collapse the section. Open Next and Notes from Library. From a project, enter Project notes, go Back and tap +. | Upcoming rows appear within Next. Next opens its tab root. Notes opens inside Library. Review has its own tab. Back from Project notes restores the project and its capture destination. | [iPhone navigation checks](../ios/Tests/PhoneTests.swift) |
| IOS-CAPTURE | Tap the bottom plus in Library, a project, Reminders and Notes. Long-press the Home Screen icon and choose Quick Entry. | Library asks where to file the task. The project, reminder and note capture actions inherit their view. The Home Screen shortcut opens Quick Entry unfiled in a personal library and resumes an existing saved draft. Project-only grants still restrict destinations. | [Capture defaults and UI checks](../ios/Tests/PhoneTests.swift) |
| IOS-TASK-ENTRY | Open New task, type a wrapped title with the keyboard open, wait for Draft saved, then tap Save. | The editor uses Dynamic Type and scrolls long titles within the writing area. Destination has its own row above Next, Reminder and Assigned to. The header and filing controls stay in place as the draft saves. | `testSettingsAppearanceAndSyncNavigation` |
| PEOPLE-01 | Give Work and P different defaults. Override a task, clear it explicitly, resume inheritance, complete it and rename the assignee. | Project precedes area. Explicitly unassigned stays empty. Completion preserves the historical name. | `project_and_area_defaults` |
| PEOPLE-02 | Mention a registered agent in a note and follow the mention. Read it as that agent. | Related records are searchable within scope. No new grant, assignment or owner acknowledgment results. | `remembered_name`, [participants](../core/src/participants.rs) |
| IOS-FEEDBACK | Switch from Next to Review and back. Switch Activity between an empty Unseen and a longer All activity feed. Pull from the top of Next and Activity. | Tabs retain their positions while + is disabled in Review. The panel grows and shrinks from the bottom and remains dismissible. A short pull cancels. Releasing past the threshold shows status above the content, then restores the layout. | [iPhone navigation and feedback checks](../ios/Tests/PhoneTests.swift) |
| FEED-01 | Show two agent changes on one task. Receive a third before Seen & next. | Mac and iPhone show Unseen first and All activity second. Both open Unseen from Activity even after viewing All activity. Unseen groups by task. View all activity on a task opens its full history. Only explicitly acknowledged changes become seen. | `mark_seen_only`, `feed_groups`, [iPhone Activity checks](../ios/Tests/PhoneTests.swift) |
| IOS-ACTIVITY | Open Activity from an iPhone project list and close it. Open a task or conversation. | The list toolbar opens Unseen, and closing it returns to the same project. List, task and conversation toolbars place view actions before Activity and View settings. Sync status is inside settings. Task history is available through the task’s own actions. | [iPhone list and detail checks](../ios/Tests/PhoneTests.swift) |
| IOS-THREAD-SEEN | Open a task conversation with multiple unseen notes. Mark one, then mark the remainder and relaunch. | Each unseen note has an inline check. Mark all as seen stays above the composer when multiple notes are unseen. It affects only the notes in this conversation. | [iPhone note checks](../ios/Tests/PhoneTests.swift) |
| IOS-MARK-READ | Focus an Area with unseen events on multiple tasks, then choose Mark all as seen in Unseen. Return to Everything and relaunch. | After saving, Activity switches to All activity in the same Area. Unseen events outside the Area and events arriving after the displayed snapshot remain unread. The new read state survives restart. | [iPhone Activity check](../ios/Tests/PhoneTests.swift) |
| FEED-02 | Mark the middle of three agent notes seen offline, restart and sync after a fourth arrives. | Only the middle note loses its highlight. Mac shows each note once, preserves the draft and keeps the remaining count and Mark all as seen above the composer. | `thread_reviews_one_note`, `manual_review_link_fits` |
| TIME-01 | Schedule one day-only reminder and one timed reminder. Advance to each occurrence on the main device. | Both surface in Next. Only the timed one can post with permission. Verify actual OS delivery separately. | `delivery_requires_positive`, [reminders](../core/tests/reminders.rs) |
| TIME-02 | Reschedule elsewhere while a surfaced reminder is open. Dismiss the old occurrence. | Replacement survives. On a current occurrence Dismiss preserves Next, Make Next selects it and Remind later replaces the schedule. | `stale_dismiss`, `surfaced_actions` |
| TIME-03 | Save against a changed reminder. Replace it after review, then try an obsolete clear. | Preserve the picker and show the newer schedule or Off. A stale clear cannot erase another schedule. | [Reminder draft](../core/tests/parity/editing.rs), `reminder_editor_and_next_sections` |
| FEEDBACK-01 | Hover over Next and the row arrow on Mac. Shelve a Next task with a reminder offline, undo, then sync. Repeat with Drop. | Mac tooltips explain the action. Undo or ⌘Z restores Next and the reminder. A later revision invalidates the offer. On touch, use explicit action labels and an accessible undo control. | `task_feedback_explains_controls`, `offline_undo_restores_shelved_reminders`, `task_feedback_moves_keyboard_focus` |
| FEEDBACK-02 | Inspect inactivity events, a due reminder and a completed task with cleanup enabled. Open a linked note. | Explain the state in task details. Identify automatic changes in Activity using text and a distinct visual treatment. Show the deletion date on the linked note. After cleanup, show only counts and time in unfiltered Activity. | `startup_and_policy_save`, `completion_notes_keep_the_area`, `capture_assignment_resets_and_expiry` |
| IOS-DETAIL | Open a task with a long project name and an inherited Area, expand Details and add two notes. | Filing context appears under the title. Both clients show “No notes yet”, “1 note” or the plural count above task history. On iPhone the count aligns with the Details label. Notes and the composer are immediately available. Details exposes Project, Area, Assigned to, Next and Reminder. The inherited Area remains read-only. | [testTaskDetailLayout](../ios/Tests/PhoneTests.swift) |
| FEEDBACK-03 | On iPhone pull down on Next and Activity. Move a task to Maybe later, then dismiss, wait or undo. | Pulling from the top refreshes the library and shows the outcome. Dismissal and expiry leave the change intact. Only Undo restores the task. | [testListFeedback](../ios/Tests/PhoneTests.swift) |
| FEEDBACK-04 | On iPhone open Library → All tasks → a task, then go back. Pull past the refresh threshold and check off a task. | Pages slide in and reverse on Back. Tabs crossfade. With Reduce Motion enabled, navigation fades in place. On supported hardware, expect a light tick at the pull threshold and one impact after a successful completion, including a batch. | [Simulator interaction](../ios/Tests/PhoneTests.swift) plus physical haptic check |
| AGE-01 | With defaults, leave two Next tasks idle. Protect one with a future reminder. Read the other without editing. Run maintenance after 3 and 14 days from last activity. | Unprotected work leaves Next then enters Maybe Later. Reading never extends the clock. Protected work avoids automatic shelving. Restore returns shelved work to All. | [inactivity](../core/tests/inactivity.rs), `startup_and_policy` |
| REVIEW-01 | Start with empty Next, active and shelved candidates plus a protected task. Pick a nonfirst row, pick another, then return the first unchanged pick. | Up to five eligible tasks appear at once. Protected work stays out. Both picks enter Next. Returning one leaves the other in Next. | `review_scans_five` |
| IOS-REVIEW | Start Review on iPhone, select a queued task and expand its latest note. Send the task to Next, reopen the app and return the pick. | One card holds the decisions. Selecting another candidate keeps the window intact. Shelved cards use the recorded entry date when available, otherwise they show last activity. | [iPhone interaction](../ios/Tests/PhoneTests.swift), [review projection](../core/tests/rediscover.rs) |
| IOS-NEXT-EMPTY | From an empty Next, start with the center action or Review tab. Return to Next midway, then repeat with an empty library. | Either entry opens a card in one tap. Continue retains the selected card. A paired phone waiting for the main device to refill a window starts sync automatically. Browse Library becomes primary when the current focus has no candidates. | [iPhone interaction](../ios/Tests/PhoneTests.swift), [scoped eligibility](../core/tests/rediscover.rs) |
| REVIEW-SYNC | Request a refill offline, reopen the phone and tap Review again. Recover a legacy duplicate start against its accepted parent. | The phone reuses the outstanding request. Owner-directed recovery preserves the original decisions and task versions. A partial list, attempted delivery or a stale preview prevents rebinding the decision chain. | `exhausted_owner_window_waits_for_authority_to_replenish`, `legacy_duplicate_review_recovers_only_the_unsent_choices_for_the_accepted_window` |
| REVIEW-02 | Shuffle, show others, Keep one, Drop another, restart and undo. On Mac, switch to Notes from the sidebar and return to Review to check the same set and selection. Repeat after a conflicting edit. | Browsing leaves history alone. Keep preserves inactivity. Drop is recoverable. Resume the saved set. Undo cannot overwrite a newer decision. | `rediscover_resumes`, [Review](../core/tests/rediscover.rs) |
| DELETE-01 | Drop a task with notes and restore it. Preview permanent deletion, add a note elsewhere, then confirm the old preview. | Restore keeps notes. Stale confirmation deletes nothing. A fresh confirmed task deletion removes linked notes. Deleting a note alone leaves its task. | `context_actions_target`, [deletion](../core/tests/deletion.rs) |
| DELETE-02 | Enable retention on old drops, cancel the preview, then repeat and confirm. Restore one before expiry. | Default is off. Preview shows affected work. Only confirmed, still-dropped items expire based on original drop time. | `retention_preview`, [retention](../core/tests/retention.rs) |
| DELETE-03 | Enable completed cleanup in Mac Library settings. Cancel, change a note during review, then review again and confirm. Sync and check the deadline. | Off by default. Only the authority deletes completed tasks and linked notes and results. Standalone notes survive. Dropped settings stay independent. | `completed_cleanup_is_optional_reviewable_and_independent_of_dropped_tasks`, `completed_retention_syncs_but_only_the_authority_expires_tasks`, [retention](../core/tests/retention.rs) |

### Paired installations and optional administration

The iPhone participates as an outbound sync client with a local library. Pairing and agent-attributed records use the same replica contract. The authority's listener, transfer controls and optional MCP service are host capabilities. See the [verified iPhone build boundary](IOS_VERIFICATION.md#build-boundary-evidence).

| ID | Setup and action | Expected behavior | Reference |
| --- | --- | --- | --- |
| SYNC-01 | Pair an owner replica, go offline, capture and append a note. Restart. Reconnect and lose the first accepted reply. | Both records remain readable offline. Pending is visible until confirmed. Both installations converge on one task and one attributed note. | `device_settings_report`, [owner cases](../core/src/owner_cases.rs) |
| SYNC-02 | Rename the same task differently offline and on main. Save unrelated work. Reconnect and restart. Try a stale title, then keep main or save a reviewed replacement in separate runs. Repeat for project and whole-library grants. | Show both titles. A stale choice keeps the draft. After a valid choice both copies converge. Unrelated work survives. A clean sync indicator requires no pending or unresolved changes. | [Both scopes](../core/src/owner_cases.rs), [Settings](../desktop/src/tests/pairing.rs), `sync_badge_requires`, [paired trial](../desktop/sync_trial.py) |
| SYNC-03 | Save during a pull. Stop the next pass after acceptance, before confirmation. Reopen and finish with reads alone. | The first completed pass still reports pending. The accepted task stays pending until projected. Only confirmation earns green. Another save clears it. Agents cannot read owner health. | [Bounded passes](../core/tests/parity/replicas.rs), [worker stop](../desktop/src/tests/pairing.rs) |
| SYNC-04 | Use a Linux owner invitation in Mac Settings. Try a wrong code and project approval, then approve the displayed code. | Only matching owner approval succeeds. The original library stays separate. After restart, edits sync both ways until revocation. | [Rune and CLI trial](../desktop/sync_trial.py) with `--owner` |
| MCP-01 | In Mac Settings copy the connection check, create an invitation, then copy data only. Approve one client and enable assignment events. | The check creates no invitation. The two copies share a ticket. Only the opted-in client discovers direct assignments. Stop events without revoking task access. | [Rune clipboard](../desktop/src/tests/pairing.rs), [gateway](../server/src/gateway.rs) |
| MCP-03 | Enable assignment events, then opt into Codex notifications separately. Stop all events and re-enable only assignment events. | Notifications default off and stay off until explicitly enabled again. Task access survives. Ordinary streams cannot wake the Codex listener. | [Settings](../desktop/src/tests/pairing.rs), [gateway](../server/src/gateway.rs), [listener](../server/codex/wake.test.mjs) |
| MCP-04 | Enable the Mac listener on a registered codex client, restart Next, disconnect Codex, then stop delivery. | Resume only on the opted-in Mac. Keep the existing project scope, suppress duplicates and pause uncertain attempts for review. | [Rune, owner connection and mock Codex](../desktop/src/codex/tests.rs) |
| MAC-APPEARANCE | Choose Dark on a light system, reopen, choose Light on a dark system, then return to System. | Tasks, Quick Entry and Settings update together and retain the local override across launches. System follows OS appearance. Verify native menus on Mac separately. | [Window and restart test](../desktop/src/tests.rs), [device preference](../desktop/src/appearance.rs) |
| IOS-APPEARANCE | Open the Library gear, set Dark in Appearance, open Sync, go Back, then restart and restore System. | Appearance applies across the app and survives relaunch as a device preference. Sync opened from Settings returns to Settings. Sync opened from the tab header returns to that tab. | [Phone appearance and navigation check](../ios/Tests/PhoneTests.swift) |
| MCP-02 | Choose an agent on a single task. Try the same handle on a project, area and multi-selection. Repeat offline on an owner replica and try an agent-authored assignment. | Only confirmed individual owner assignments can prompt a question. Reject agent defaults and bulk targets. No event on an agent write or retry. | [Management](../core/tests/management.rs), [owner sync](../core/src/owner_cases.rs), [Rune](../desktop/src/tests.rs), [gateway](../server/src/gateway.rs) |
| ACCESS-01 | Pair only P, attempt to read U, revoke P and deliver a late page. Repeat with a separately approved owner replica. | Project scope hides U. Revocation blocks late data. Only the owner grant includes private records. | [pairing](../desktop/src/tests/pairing.rs), [sync](../core/tests/sync.rs) |
| ACCESS-02 | Invite a project reader and editor. Verify codes, approve, attempt a write as each, then revoke both. | Reader cannot edit. Editor changes retain attribution. Neither can review for the owner or retain access after revocation. | [agent trial](../desktop/agent_trial.py) |
| ADMIN-01 | Interrupt an owner transfer before release and again after release. Restart both installations. | Before release only the source can cancel. After release the source cannot resume writing. The target needs valid proof. Disconnection never elects a main device. | [transfer rules](ARCHITECTURE.md#authority-transfer), [implementation](../core/src/transfer.rs) |

## Recording parity

For each client record the vector ID, source revision, build, platform, action path, observed result and test or recording. Use **untested**, **passes**, **fails** or **unsupported**. Explain unsupported roles and platform substitutions. Keep them visible in the comparison. Split a row when only some assertions pass. Update the vector and its reference with the behavior change.

See the [Stage 7 desktop-to-phone audit](IOS_VERIFICATION.md#stage-7-desktop-to-phone-audit) for the Mac references, current phone entry points and remaining evidence by vector.

The [iOS simulator engine trial](IOS_VERIFICATION.md#stage-1-simulator-result) passes the standalone unfiled and Work-focused Next paths, writer-lock retry, closed-project refusal, checkpoint recovery, passive focus, rename and search portions of CAP-01–06, VIEW-01 and TASK-01. The [Stage 2 trial](IOS_VERIFICATION.md#stage-2-simulator-result) adds standalone and replica batch recovery, linked notes, calendar, Review and maintenance. All 24 Cargo cases including SYNC-01 passed in simulator test processes. The [Stage 3 simulator host](IOS_VERIFICATION.md#stage-3-simulator-result) passes synthetic notification delivery and cold routing. Two updates remain unseen across reopening. An explicit owner command acknowledges only the selected event. The [Stage 4 simulator trial](IOS_VERIFICATION.md#stage-4-simulator-result) covers direct TCP replication with Linux, Mac approval of a phone after a QR scan, both grants, interrupted bootstrap, lost replies, conflict resolution and revocation. The [Stage 5 fixture](IOS_VERIFICATION.md#stage-5-simulator-result) verifies native Rune input, modal isolation and long-list touch interactions on synthetic rows. The [Stage 6 product tests](IOS_VERIFICATION.md#stage-6-simulator-result) cover standalone task capture, focus, search, rename, Next, draft recovery and conversation editing. The [Stage 7 product trial](IOS_VERIFICATION.md#stage-7-simulator-result) pairs via Settings, queues a new task on each tab, pulls to a clean pass, reopens the replica and verifies separate local reminder scheduling. Live camera scanning and physical-device behavior remain open. Check force quit, suspension during save, keyboard insets, touch, VoiceOver, text scaling and appearance on a physical phone. Record simulator results separately. On Mac check shortcut registration and reset, focus return from another app, physical dragging, text composition and permission changes. [Desktop evidence](ROADMAP.md#desktop-evidence) distinguishes automated checks from outstanding native checks.

Backup and restore, remote activity alerts and Linux relay of timed reminders have no verified desktop baseline here. Track those separately on the [roadmap](ROADMAP.md). A passing core test cannot establish that a client exposes the action, preserves the draft or presents the outcome correctly.
