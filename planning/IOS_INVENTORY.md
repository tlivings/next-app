# Next for iPhone · Source inventory

[Implementation order](IOS_PLAN.md) · [Runtime design](IOS_ARCHITECTURE.md) · [Verification](IOS_VERIFICATION.md)

This audit began at `8115f7b`. For current build boundaries see the [signed preview](IOS_ARCHITECTURE.md#stage-9-phone-build). The original audit covered Rust libraries, a Mac host and a browser study. [Stage 6](IOS_VERIFICATION.md#stage-6-simulator-result) adds the [native scene](../ios/rune/Next.swift), [phone worker](../ios/rune/src/phone/worker.rs) and [Rune screens](../ios/rune/src/phone/screen.rs). [Stage 7](IOS_VERIFICATION.md#stage-7-simulator-result) connects [native services](../ios/rune/Services.swift) to the product using the [shared pairing boundary](../sync/ios.rs). The earlier [simulator trial](IOS_VERIFICATION.md#stage-1-simulator-result) exercised the isolated core and diagnostic host. **Reuse** means call an existing implementation after target verification. **Adapt** means retain the behavior and replace a host dependency. **Build** means a new iOS responsibility. **Defer** means the capability remains outside the first client.

The [Stage 3 trial](IOS_VERIFICATION.md#stage-3-simulator-result) also covers the shared change through `16e81cf`. The [activity fixture](../core/examples/ios_engine/activity.rs) uses the owner’s `AcknowledgeEvent` for one update. The Mac conversation browser and per-task composer state in `23b1993` are host-specific. Track the NOTE-THREAD interaction in [client parity](CLIENT_PARITY.md#behavior-vectors) when implementing iPhone screens. Opening an alert leaves both updates unseen.

## Build and storage boundaries

| Current source | Disposition | What to prove or change |
| --- | --- | --- |
| [Core manifest](../core/Cargo.toml), [library](../core/src/lib.rs) | Reuse the library target | Rust 2024, bundled rusqlite with backup and functions, ring, serde and serde_json. The phone builds without the agent registry host or CLI. Shared participant and attribution projections still work on replicated data. |
| [Library open](../core/src/lib.rs), [schema baseline](../core/src/036.sql) | Reuse | `Library::open` initializes empty stores. It and `open_replica` can upgrade schema 36 to 37 in an immediate transaction. `open_replica` requires an existing replica. `open_current` and `open_existing` require schema 37. |
| [Capture checkpoint](../core/src/capture_draft.rs) | Reuse with container paths | File-backed owner draft beside SQLite, suffix derived from library and host, temporary file, sync and rename. Include the sidecar in protection and interruption checks. In-memory SQLite misses this behavior. |
| [Mac paths](../desktop/src/lib.rs), [selection](../desktop/src/sync.rs) | Adapt | Replace HOME, GTD_DB and the desktop selected-file convention with an explicit container location and durable selection. Keep the original local library when joining another. |
| [Sync manifest](../sync/Cargo.toml), [wire](../sync/src/wire.rs) | Adapt | Outbound Noise IK over TCP, ring, JSON and libc. The sync host feature adds the listener, QR SVG generation and administration for Mac and Linux. UIKit uses the camera and decodes invitations on the phone. |
| [Pairing](../sync/src/pair.rs), [worker](../sync/src/worker.rs) | Adapt | [Stage 4](IOS_VERIFICATION.md#stage-4-simulator-result) reuses owner approval, pinned transport and sync passes. The [iOS adapter](../ios/Pairing.swift) supplies a Keychain key and decodes QR images. Camera acquisition still needs hardware verification. |
| [Shutdown](../sync/src/shutdown.rs), [handoff](../sync/src/handoff.rs), [transfer](../core/src/transfer.rs) | Host build | The sync feature compiles out signal handling, listeners and the transfer CLI on the phone. Shared authority and epoch checks remain available for reconnection. |
| [Mac manifest](../desktop/Cargo.toml) | Adapt | Rune, rune-notify and rune-headless share pin `8e102fcbc9ae77ee948173914323959aa3b3fad4`. Inspect the wgpu, wgpu-hal and naga patches when adding a new Cargo root. Keep UI dependencies out of core and headless Linux. |

At that [Rune revision](https://github.com/anomalyco/rune/tree/8e102fcbc9ae77ee948173914323959aa3b3fad4/examples/ios-hello), the local example documents standalone launch and embedded `rune::ios::view_app` via RuneHostView or RuneViewController. The [trial crate](../ios/rune/Cargo.toml) uses that revision and the same GPU patches for both hosts. See [simulator evidence](IOS_VERIFICATION.md#stage-5-simulator-result) and the [UIKit decision](IOS_ARCHITECTURE.md#stage-5-native-presentation).

## Shared command and read surfaces

Use [Application and Queries](../core/src/application.rs) for snapshots, [Interactive](../core/src/interactive.rs) for owner admissions and [the parity guide](CLIENT_PARITY.md#owner-commands) for result semantics. The serialized replication `Command` and administrative helpers have different callers. Screens submit [TaskWrite](../core/src/task_write.rs) or [LibraryWrite](../core/src/library_write.rs). These are reuse candidates throughout.

| Workflow | Existing decision and write | Independent read or remaining host responsibility |
| --- | --- | --- |
| Quick and contextual entry | [CaptureDraft](../core/src/capture_draft.rs), `capture_outcome`, TaskWrite::Capture | Read destinations together. Recover the original target and operation. Verify detail, rows and command status. |
| Rename, Next, Maybe later, assignment, area, move | [Edit](../core/src/edit.rs), [effects](../core/src/edit_effects.rs), TaskWrite::Update | Preserve expected title, location or revision. Re-read detail, task events and affected lists. |
| Complete with result, Put Back, Drop, Restore | Same edit path, [deletion](../core/src/deletion.rs) for permanent removal | Preserve result, undo preconditions and drop identity. Recheck task and linked note revisions before delete. |
| Bulk edits and ordering | `execute_tasks`, TaskWrite::Reorder, LibraryWrite::ReorderView, [ordering](../core/src/order.rs), [sorting](../core/src/sorting.rs) | Local batch rollback is atomic. Track individual queued outcomes. `set_sort` is a separate preference write with view restrictions. |
| Areas, projects and defaults | [Organization](../core/src/organization.rs), CreateArea, ChangeArea, CreateProject, SetProjectArea, CloseProject, Manage | Read areas, projects and completed projects. Recheck inheritance, closure and effective assignment. |
| Participants and mentions | [Participant functions](../core/src/participants.rs), `participants`, `save_participant`, SetAssignment | Participant creation goes through the active-authority write guard. Keep it unavailable on replicas until there is a replicated operation. Mention lookup grants no access. |
| Task lists and actions | [TaskSnapshot and TaskView](../core/src/task_view.rs), [filters](../core/src/task_view/filters.rs), [actions](../core/src/task_view/actions.rs) | Supply focus, clock, filters, order, disclosure and checked slots. Reuse grouping, counts and [typed task offers](../core/src/offers.rs). A task can appear twice in Next. |
| Notes and corrections | [Notes](../core/src/notes.rs), Append, Correct, [edit drafts](../core/src/edit_draft.rs) | `note`, `task_notes`, `search_notes` and parent detail. Preserve authorship, revision and standalone status. Edit draft preparation alone does not establish durable editor recovery. |
| Search, activity and Unseen | [Search](../core/src/search.rs), [activity](../core/src/activity.rs), AcknowledgeActivity, AcknowledgeEvent | Supply group, scope and limit. Use `activity`, `unseen` and `task_events`. Keep acknowledgment explicit. |
| Timed and day reminders | [Reminder rules](../core/src/reminders.rs), SetReminder, SetReminderDay, AcknowledgeReminder | Use local date conversion and expected occurrence version. Distinguish list membership from permission to deliver. |
| Review | [Rediscovery](../core/src/rediscover.rs), LibraryWrite::review | Supply random draws. Re-read windows after prepare, decision, return and undo. |
| Inactivity and cleanup | [Inactivity](../core/src/inactivity.rs), [retention](../core/src/retention.rs), Policies, Retention | Preview exact scope before confirmation. [Maintenance](../core/src/maintenance.rs) gates shared jobs by role. Local timers cannot confer authority. |
| Replica recovery | [Store](../core/src/store.rs), [client](../core/src/client.rs), [sync](../core/src/sync.rs), [outbox](../core/src/outbox.rs) | Reopen SQLite checkpoints, base, intents and queue. Inspect `command_status`, `installation_status` and `replication_conflicts`. |
| Scope and reconciliation | [Project events](../core/src/project_events.rs), [owner pages](../core/src/owner_pages.rs), [conflicts](../core/src/conflicts.rs), [pass](../core/src/pass.rs) | Exercise both grants. Use `resolve_conflict` for reviewed choices. Reuse SyncHealth and recheck after new admissions. |

### Role boundaries that affect controls

- [Library::write_batch routing](../core/src/store.rs) sends active writes through the [epoch guard](../core/src/authority.rs). Whole-library replicas use the [owner queue](../core/src/owner_sync.rs). Project replicas accept only task writes and non-project view reorders at this boundary, then check scope and dependencies. Hide unsupported organization, review and policy writes and independently test refusal.
- A project-only copy cannot use unassociated Quick entry to create private work. Offer explicit capture into the authorized project or let the owner select the separate local library. Never silently retarget a private draft.
- [Initial join](../sync/src/worker.rs) creates a staging database, runs an owner pass loop or a project snapshot, then publishes by hard link. Test hard-link support, crash cleanup and expiration between pages. The current owner bootstrap loop can continue across many bounded passes. A mobile deadline must also bound that outer loop.

## Mac worker audit

The [desktop request enum and serve loop](../desktop/src/main.rs) mix application calls, timers and Rune handles. The table covers each request at this revision. Reuse the operations above. Adapt the scheduling and feedback below.

| Mac requests | Phone disposition |
| --- | --- |
| Destinations, Checkpoint, Capture, Place | Snapshot choices and serialize checkpoints before save. Replace window focus with sheet presentation. [Destination behavior](../desktop/src/organization.rs) |
| Refresh, Search, ReplicaStatus | Use coherent snapshots and discard obsolete query responses. Measure loading all note bodies before copying the desktop reload strategy. [Search state](../desktop/src/search.rs) |
| Update, Reminder, Note, Delete, MarkSeen, Bulk | Preserve expected values, per-item outcomes and stale refusal. Adapt [undo](../desktop/src/undo.rs), [bulk](../desktop/src/bulk.rs) and [journal navigation](../desktop/src/journal.rs) to stable IDs. |
| Sort, Reorder, SaveParticipant, Manage, Area, ProjectArea, CloseProject | Separate view preferences from durable mutations. Replace drag and desktop dialogs with touch actions. [Management](../desktop/src/manage.rs) |
| Review, Sweep, PreviewRetention, Inactivity | Drive date changes and bounded eligible work on wake. Keep preview and destructive confirmation separate. [Review](../desktop/src/review.rs), [preferences](../desktop/src/preferences.rs) |
| Editors | Save the complete draft set with `checkpoint_editors` and call `recover_editors` at startup. [Desktop recovery](../desktop/src/journal.rs) has local checks. iOS recovery remains unverified. |
| Permission, Deliver, Confirm, Observed | Adapt [permission, post and withdrawal](../desktop/src/notifications.rs). Supply `NativeReminders` observations to `reconcile_reminders`. The Mac clock checks every 15 seconds. iOS future scheduling requires a separate contract. |
| Sync, SyncRefresh, FinishSync | Replace [desktop service](../desktop/src/sync.rs) lifetime, two-second worker polling and QuitCleanup with bounded exchanges and restart recovery. |
| AgentAccess, Clients | Defer MCP administration. Preserve visible authors, scoped records and agent activity without running an MCP server. |

## Native work and deliberate differences

| Build or adapt | Reference and boundary |
| --- | --- |
| App container, signing, startup, protected files, Keychain, restoration | [Simulator host](../ios/App.swift) and [protected store](../ios/Storage.swift) implemented. Keychain-backed pairing passes in Simulator. Verify hardware protection on a signed iPhone. |
| Wake, reconnect, pairing input and network permission handling | Build lifecycle callbacks, invitation entry and optional camera scanning. Validate endpoints through existing authenticated transport. |
| Notification permission, scheduling, removal, response and routing | Use [UserNotifications](../ios/Notifications.swift) for future requests. See [pinned rune-notify](https://github.com/anomalyco/rune/tree/8e102fcbc9ae77ee948173914323959aa3b3fad4/crates/rune-notify/src). Its iOS post uses a null trigger. UIKit owns the delegate in the trial. |
| Tab stacks, sheets, Back, focus, keyboard, selection, VoiceOver, text size and appearance | Adapt [Mac views](../desktop/src/views/) to the phone. Keep global [hotkeys](../desktop/src/hotkey.rs), hover and window management on Mac. Preserve equivalent actions on touch. |
| Sync details and shared status | Build one presentation for all tabs. Preserve the same retry and conflict choices as [Mac pairing](../desktop/src/views/pairing.rs). |
| Optional push and integrations | The active authority sends generic alerts through APNs to registered owner phones. |

Track the remaining gaps against [verification cases](IOS_VERIFICATION.md). A feature absent from the first phone build remains a parity gap unless the distinction is explicitly platform-specific.
