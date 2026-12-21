# Next for iPhone · Runtime design

**Signed preview and simulator implementation.** [Source inventory](IOS_INVENTORY.md) · [Build sequence](IOS_PLAN.md) · [Acceptance cases](IOS_VERIFICATION.md)

Follow [R31 and R32](PRD.md#native-ios-r31), [installation boundaries](ARCHITECTURE.md#installations-and-optional-capabilities-r12) and [client parity](CLIENT_PARITY.md). [Hardware results](IOS_VERIFICATION.md#physical-results) cover isolated operation. Later design sections describe the gates for extending that coverage.

## Stage 9 phone build

[Phone](../ios/rune/src/phone.rs) keeps the displayed offer or edit draft in its sheet. Capture drafts survive navigation to reminder, assignment and destination pickers. A write attempt holds either one command, a batch or an undo. Only a successful write makes its inverse available. The undo timer starts on return to the list and carries a generation so an older timeout cannot dismiss a newer action. Checked rows belong to their originating list.

Worker diagnostics identify the operation and error category. SQLite failures also report the extended result code. Keep command payloads, user content, raw database errors and library paths out of these logs.

When reopening a paired library, the [iOS bridge](../sync/ios.rs) checks the external identity and saved pairing, then upgrades the existing replica before checking join readiness. Both the readiness check and the UI worker require the current schema. Deferring migration until worker startup would leave the selected library inaccessible after an upgrade.

The [NextPreview target](../ios/NextPreview.xcodeproj/project.pbxproj) links the release Rust library with UIKit, protected storage, local notifications and camera pairing. Its preview identifier owns a separate app container and Keychain identity. The signed app requests complete file protection. The app has no shared-container, push, background execution or associated-domain capability.

The phone builds [core](../core/Cargo.toml) without its agent registry host feature and [sync](../sync/Cargo.toml) without its host feature. Both features remain enabled by default for desktop and Linux. Agent identities, attribution, commands, projections and replication records still use the shared library contract. The phone uses an outbound sync connection and consumes authority decisions and snapshots. The inbound replication listener, invitation generation and approval, remote administration, process signal handling and handoff CLI are host builds. The distinct MCP service is outside the phone dependency graph. The phone's Rune configuration includes accessibility, embedded fonts and Metal. The Stage 5 lab and simulator fixture code are explicit build options.

Local notification permission, appearance and selection of a paired library are runtime choices. The phone still scans invitations and syncs with an approved authority when the owner opts in. Local commands and SQLite continue to work without a peer. See the [signing path and results](IOS_VERIFICATION.md#stage-9-signed-preview).

## Stage 8 presentation and performance

Library holds the open list, project and Review path within its tab. Rune mounts visible and nearby task rows. The worker builds the same task ID index as desktop after releasing the SQLite read transaction and publishes it with its rows. Virtual rows and detail resolve their stable IDs against that snapshot. The shared task projection supplies membership, ordering and action offers. Both the list and detail Next controls bind the displayed target and edit, then submit through the same retry-aware handler on tap. Search and capture carry generations through asynchronous replies so obsolete acknowledgements skip redraws. See [the paired simulator measurements](IOS_VERIFICATION.md#matched-performance-fixture).

The UIKit scene stores Appearance as an installation preference and applies it to the window. Sync details show local queue health and the time of the last successful sync recorded on this phone. The timestamp describes a past pass. Current health still comes from the replica snapshot and can change after a local write.

## Stage 7 connected client

The [scene services](../ios/rune/Services.swift) own camera capture, Keychain access, notification requests, the date picker and clipboard. A generation accompanies each callback from [Rune](../ios/rune/src/phone/platform.rs). Discard callbacks from a previous view after locking or switching stores. The test bundle can supply Mac-rendered QR pixels instead of camera frames.

The standalone store and the joined store use separate directories and installation identities. The [pairing client](../ios/Pairing.swift) claims the invitation using the shared [transport boundary](../sync/ios.rs). Only a validated ready replica can be selected. A restart validates the selected route and identity before opening the existing database. Selecting a store does not transfer authority or import records.

Pull, foreground entry, explicit retry and a 30-second foreground timer use the same single-flight pass. A successful pass must survive a fresh read of durable queue health. A local write can invalidate a previously clean result. The worker reads installation, activity, review, conflicts, tasks and notes inside one SQLite snapshot. The replication read joins that snapshot if one exists.

The [phone screen state](../ios/rune/src/phone.rs) retains project paths, list selection, filters and scroll positions by tab and view while area focus belongs to the library. A fresh snapshot reconciles unavailable project paths even while another tab is visible. Search keeps its text and rejects obsolete replies by generation. The [shared task view](../core/src/task_view.rs) supplies membership, ordering, checked slots and selection offers. The Mac and phone use the same disposition inverse, and the phone enables Undo while the resulting task revisions still match.

Capture saves the chosen project and direct area through the shared checkpoint. A project area takes precedence in the picker and appears as a read-only value. Contextual Reminders capture opens the UIKit date picker with time off. UIKit returns the chosen local value to the capture draft. The Rust worker validates the destination and reminder when saving. A batch retry retains its original commands and operation IDs. Queue outcomes for denied and uncertain writes contribute to the badge immediately when the store reopens.

After a successful read the phone sends only timed occurrence IDs, versions and timestamps to the system scheduler. It reconciles the first 60 future requests in order and checks the pending list again. Local permission is requested explicitly. A replica publishes an empty plan. Notification taps are checked against the current task and reminder version. The platform receives note text only for explicit copy actions.

Foreground refresh in standalone mode runs a bounded maintenance pass. The [policy controls](../ios/rune/src/phone/screen/controls.rs) request an owner preview from the worker. Only the displayed policy and its matching preview are submitted for confirmation. The core checks the revision and affected records again before applying the policy. Permanent task deletion binds the displayed task and linked note revisions. Replicas have no phone controls for policy changes or permanent deletion.

## Stage 6 standalone client

The [UIKit scene](../ios/rune/Next.swift) prepares the protected directory and installation identity, then transfers a retained Rune view to its controller. It owns the opaque application handle used for left-edge Back. On protected data loss or disconnection it releases the handle and replaces the view. The path crosses the [C boundary](../ios/rune/Next.h) once and Rust copies it before returning. The scene never receives private library records or a database handle.

The [worker](../ios/rune/src/phone/worker.rs) serializes reads, commands and checkpoints off the UI thread. A read transaction supplies TaskSnapshot and the notes projection together. The [screen state](../ios/rune/src/phone.rs) keeps the selected ID, query, area and project scope. Details overlay the mounted list so Back preserves its offset. The shared full-text search runs off-thread and discards superseded replies by generation. Write admission and follow-up reads have independent outcomes.

The Mac's current conversation model takes precedence over the older study. [Threads](../ios/rune/src/phone/notes.rs) key drafts by task, project or independent subject. A pending send keeps its prepared IDs while the composer accepts later typing. The owner editor checkpoint includes both. Startup uses the core receipt check to skip committed messages. Capture uses the separate owner capture checkpoint. Stage 7 reuses the Stage 4 transport for the selected replica.

## Stage 5 native presentation

Use [UIKit embedding](../ios/rune/Host.swift) for the next slice. The [same Rust fixture](../ios/rune/src/lib.rs) also runs under [standalone Rune](../ios/rune/src/main.rs). Both use Rune for rendering, scrolling, editing and accessibility. Embedding keeps the existing Swift scene and platform service ownership model, including the camera and notification delegate. Standalone would require moving those responsibilities to a different app entry point.

The scene creates one retained Rune view on the main thread and transfers ownership to Swift once. The controller owns the view for the window lifetime. The trial keeps only transient sample titles. It does not start the engine or touch an installation. Connect the serialized worker to Rust presentation state in Stage 6. Keep database connections and command handling out of Swift.

## Stage 3 simulator host

The [UIKit delegate](../ios/App.swift) owns one scene and notification callbacks. Foreground entry and protected-data availability gate the worker. Resigning active or losing data access cancels the current task. Synchronous Rust transactions finish on the serial worker. On return, reopen from disk and refresh notification settings. No correctness guarantee depends on an opportunity to run in the background.

[Protected storage](../ios/Storage.swift) requests complete protection for the private directory and files. An installation uses a Keychain secret accessible only when unlocked on that device. Only the public binding is stored alongside the database. A missing or mismatched key blocks reopening. The [diagnostic host](../ios/PlatformTrial.swift) uses a unique installation per trial. Stage 4 connects this boundary to Noise. Restoring a store with missing credentials still needs a physical trial.

[Local alerts](../ios/Notifications.swift) use one nonrepeating calendar request per opaque identifier. A replacement reuses the identifier and changes the version. Cancellation removes both pending and delivered copies. A cold response must match the pending trial and version. Opening leaves review state untouched. These synthetic requests produce no Rust delivery receipts. Future task scheduling needs its own reconciliation state and must exclude the same occurrence from immediate dispatch. Replicas do not schedule from their snapshots.

## Construction layers

| Layer, bottom up | Owns | Supplies to the next layer |
| --- | --- | --- |
| 1. Local resources | iOS container paths, file protection and optional secure credentials. Rust owns SQLite, migrations, receipts and capture checkpoints. | One explicitly selected library and its role. A locked or incompatible store reports an error. |
| 2. Shared engine | Core decisions, queries, projections, interactive admission, replication and maintenance eligibility. | Typed results, coherent reads, durable outstanding work and conflicts. |
| 3. Client runtime | One serialized local command worker, snapshot refresh, optional bounded sync driver and recovery. | Immutable display data, pending state and explicit host work. |
| 4. System adapters | Scene lifecycle, clocks, connectivity hints, identity storage, notification center and response routing. | Facts and completed effects delivered to the runtime. |
| 5. Presentation | Rune views and native hosting, safe areas, input, navigation, accessibility and appearance. | Stable record selections and explicit user intents. |
| 6. Product | Next, Library, Notes, Search and Settings. | Observable outcomes shared with Mac. |

Dependencies point inward to Rust contracts. Supply a minimal launch and storage adapter for the first two layers. An iOS integration test can call the runtime without a Rune view. Keep Rust as the owner of application state. Start with an iOS-local coordinator. Extract a shared client crate only when the Mac and phone exercise the same portable operation and both can test it. No FFI surface is required for ordinary Rust-to-Rust operations.

## Host and data ownership

- Use an Xcode-managed personal build. Repeat the [host comparison](IOS_VERIFICATION.md#stage-5-simulator-result) on hardware before expanding screens. For new Swift boundaries, define lifecycle, ownership of buffers, callback thread and cancellation explicitly. Keep database handles inside Rust.
- Place each library in a stable private application-support directory. Protect SQLite, its journal files, the capture sidecar and temporary replacements together. Resolve paths at launch. A protected file being unavailable must never trigger creation of an empty replacement.
- Keep local and joined stores separate. Persist selection only after a fresh open verifies the expected installation, grant and ready replica. On interrupted pairing, retain the original selection and expose the pending join. Never merge private captures or migrate authority as a side effect of pairing.
- The [device store](../sync/src/pair.rs) retains the existing file identity format on desktop and Linux. On iOS the private key comes from Keychain for each operation. The sync state stores only its public binding. An absent key, mismatched binding or missing state beside an existing replica blocks reopening. Decide backup and device migration policy before personal data.
- Supply authenticated access, decision time, local calendar, ID generation and review draws at invocation. Measure retry delays using elapsed time. Inject deterministic values in tests per the [environment contract](ARCHITECTURE.md#injectable-environment-and-pure-decisions). Keep test overrides out of commands and wire payloads.

## First operation through the engine

1. Open an isolated file with [Library::open](../core/src/lib.rs). Recover the owner capture checkpoint. Inspect role before starting any shared jobs. Publish a local snapshot immediately, even when the peer is unreachable.
2. Use `CaptureDefaults::for_view` for the in-app capture action. Start with the filing picker when Library or Search supplies no specific destination. The Home Screen Quick Entry action opens with default capture facts after the UIKit scene has loaded the library, or resumes the existing draft. Read valid areas and projects together. Serialize checkpoint edits and cancellation so a late save cannot resurrect discarded input.
3. On explicit Save, prepare the draft once with participant facts and fresh IDs. Hand it to `capture_outcome` on the worker. [The core](../core/src/capture_draft.rs) checkpoints the attempt and routes it through Interactive. Preserve the draft and original IDs after failure. Prevent a repeated tap from constructing a second intent.
4. Close on `Accepted` or `Pending`. The latter means the local transaction durably queued work. Re-read affected rows, detail and replica status together via `Snapshots::read_snapshot`. Refresh on local commit, incoming commit and foreground. Compare `data_version` for changes from other connections. Do not rely on it to detect a worker's own commit.
5. On restart recover the checkpoint before starting another capture. Consult `command_status` for the original operation. Follow [all status outcomes](CLIENT_PARITY.md#owner-commands), including reconciling and awaiting projection. Missing evidence alone cannot justify a new operation. Verify the result using a separate connection.

For title, note and reminder edits, use [edit drafts](../core/src/edit_draft.rs) and preserve input during a stale-value review. These drafts are currently in memory. Decide whether to add restart checkpoints before promising recovery for additional editors. A new reviewed replacement gets a fresh ID. A retry of the identical attempt keeps the old one.

## Scheduling and suspension

| Event | Runtime action | Restart point |
| --- | --- | --- |
| Cold launch | Resolve selection, open, recover draft, read snapshot, then start optional services. | Selected store, checkpoint and receipts |
| Local action | Serialize mutations off the UI thread. Apply results only to the selected library and current request. | Committed admission |
| Search or navigation | Tag requests by library and current query. Drop stale results. Preserve selection by ID. | Recompute from local reads |
| Foreground, clock or zone change | Re-read calendar projections, eligible maintenance, permission and scheduling state. Request a pass if paired. | SQLite plus OS requests |
| Background or expiration | Stop scheduling new exchanges. Bound in-flight transport. Checkpoint during editing so correctness survives loss of the final callback. | Last committed transaction and durable queue |
| Process restart | Discard volatile pass and UI state. Recover transport once per new worker and reconcile uncertain admissions. | SQLite and authenticated route |

Keep one active sender per library. Avoid holding a database transaction or UI lock during a network exchange. Time-bound both individual socket work and the pass. Coalesce wakeups while preserving a later save. Treat [background execution](https://developer.apple.com/documentation/backgroundtasks/choosing-background-strategies-for-your-app) as optional. Foreground recovery must work even if the app receives no background runtime.

## Pairing and visible sync

**The invitation follows the library authority.** In Mac Settings → Sync, Add device asks the current authority for a five-minute whole-library ticket. On a replica the existing authenticated channel carries both the request and the later approval. The [Mac QR control](../desktop/src/views/pairing.rs) renders the same one-use ticket as Copy invitation. It contains the authority endpoint, pinned public key, library, scope, expiration and claim secret. Treat the image as private.

The [phone client](../ios/Pairing.swift) accepts one QR code. Camera metadata and an image decoded by Core Image enter the same ticket parser. The [Rust bridge](../sync/examples/ios_client.rs) connects directly to the pinned authority using the installation’s Keychain key. A pending claim survives relaunch. The Mac owner compares codes and explicitly approves. The phone needs a route to the authority even when the Mac is reachable. Pairing leaves the library, authority and epoch unchanged.

Bootstrap uses a private staging database under the worker lock. An interrupted stage is discarded on retry. A complete snapshot is published without overwriting an existing file. A separate atomic selection marker is written only after reopening verifies the role, library, scope and installation. When the engine records revocation, clear that selection. The original standalone store stays separate. The [simulator evidence](IOS_VERIFICATION.md#stage-4-simulator-result) uses no personal data.

Use [mutual approval](../sync/src/pair.rs) and verify peer identity, library and scope before accepting pages. A project invitation cannot expose other projects, unfiled work or private standalone notes. Whole-library access requires a separate owner grant. Never promote a disconnected phone. Leave server listeners, automatic failover and transfer controls outside this client.

Reuse [bounded passes](../core/src/pass.rs) and [restart rules](CLIENT_PARITY.md#sync-a-paired-copy). The current [worker](../sync/src/worker.rs) owns transport, bootstrap and locking. The phone supplies a cancellation callback checked between exchanges and before initial publication. A socket already waiting for a reply can run to its timeout. Keep one owner of restart and retry handling. After a process restart call `restart_replication` once, advance elapsed time with `tick_replication`, and create a fresh pass. Continue the same pass on More. Respect Waiting and expose Stopped.

| Display | Evidence and action |
| --- | --- |
| Local only | No configured peer. Offer optional pairing. Distinguish unavailable or revoked access from standalone operation. |
| Syncing | Active pass. Show pending count. Pull and Sync now share the same work. |
| Synced | Complete with no pending, conflict, denied or uncertain work. Recheck against replica status after new edits. Retain last successful time separately. |
| Out of date | Pending, waiting, known stale or awaiting a fresh check. Explain connectivity and offer Sync now. |
| Sync failed | Failed exchange, stopped pass or unresolved work. Try again for transient failure. Route disputes to review and refusals to access details. |

Map [SyncHealth](../core/src/pass.rs) plus actual connection facts once for all tabs. Pull at the top of any tab targets the entire authorized library regardless of area, project or filter. A clean empty queue alone cannot establish freshness.

## Notification contract

### Timed reminders

Existing [maintenance](../core/src/maintenance.rs) runs only when authorized. [DeliverReminder](../core/src/reminders.rs) rechecks a due occurrence and records an attempt before immediate posting. The Mac can query delivered IDs and withdraw old notifications. This path cannot be used to mark a future request delivered at scheduling time.

**Standalone reminders.** The private library supports timed notifications. The following checks cover the scheduling boundary and recovery.

1. On opt-in, read [notification settings and request authorization](https://developer.apple.com/documentation/usernotifications/asking-permission-to-use-notifications). Recheck settings on foreground. Choose one notification center delegate and coordinate Rune callbacks with native launch routing.
2. Derive a stable opaque request identifier per library, task, reminder version and destination. Compare desired requests with pending OS requests. Remove obsolete versions and stale delivered entries as appropriate. Submit missing requests through [UserNotifications](https://developer.apple.com/documentation/usernotifications/scheduling-a-notification-locally-from-your-app).
3. Reconcile on edit, clear, completion, drop, deletion, permission change, clock change, launch and incoming changes. Handle failure between persistence and OS acceptance by re-reading both sides. Bound outstanding requests, prioritize near occurrences and expose any scheduling gap.
4. Distinguish desired, submitted, pending, observed delivery and user response. A missing pending request may have fired or been removed. Avoid replaying an expired request. Establish one posting path per occurrence before enabling scheduling alongside immediate dispatch.
5. On tap, resolve the selected library, authorization and current record. Handle a missing or superseded task without applying an edit. For cold launch defer routing until storage is ready. Keep Unseen and reminder acknowledgment explicit.

**Replica gate.** [Current rules](ARCHITECTURE.md#remote-activity-alerts-r32) prohibit posting from a synced snapshot alone. Keep replica scheduling disabled pending an explicit target and occurrence authorization protocol. An offline phone can display a previously scheduled request after cancellation elsewhere. Decide acceptable stale-alert behavior, revocation, expiration, transfer fencing and duplicate suppression before enabling this path. Linux timed relay is still open.

### Remote activity

Preserve independent opt-ins. Mac alerts follow confirmed local application of remote activity. Optional Hark/Sidetone delivery originates only at the active authority. Begin with agent completions and owner mentions. Suppress snapshots, reads, self edits and pending previews. Persist intent with the accepted event, coalesce backlogs and retry outside replication with a stable destination key. Recheck scope, configuration and authority epoch. Keep webhook secrets on the sender and payloads generic. A tap before sync can open authorized Activity and request refresh. Acceptance, display and review are distinct.

The signed preview has no push entitlement.
