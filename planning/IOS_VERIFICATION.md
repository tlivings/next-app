# Next for iPhone · Verification

For everyday setup, use the [iPhone guide](../ios/README.md). This log records results at each stage. Start with the [signed build](#stage-9-signed-preview), [physical results](#physical-results) or [parity audit](#stage-7-desktop-to-phone-audit). Earlier limitations describe the build tested at that stage.

[Plan](IOS_PLAN.md) · [Inventory](IOS_INVENTORY.md) · [Architecture](IOS_ARCHITECTURE.md) · [Shared vectors](CLIENT_PARITY.md#behavior-vectors)

## SQLite upgrade check

On December 21, 2026, build 33 showed “Library unavailable” on a paired iPhone at schema 36. The [bridge regression test](../sync/tests/ios_open.rs) checks that a mismatched key leaves the schema untouched and that the correct key upgrades the replica and supports another reopen.

Build 34 launched after an in-place update on the same phone. The replica reached schema 37, passed SQLite integrity and foreign key checks, and contained 1,315 named base rows. The app recorded a successful sync at 21:45 UTC. The ready replica matched the GB10 authority at epoch 2, position 319, with 73 tasks and 486 changes. Pending, denied, uncertain and conflicting counts were zero. This check did not create a live edit or exercise touch interactions.

The signed preview updated in place from build 31 to 32. CoreDevice reported build 32. Installation alone does not establish a successful launch or paired sync.

With SQLite 3.54.1, `python3 -B ios/check.py SIMULATOR_UDID --suite` passed the core suite, independent database checks, queued delivery and reconciliation, restart, platform lifecycle and identity checks. The simulator did not expose the data protection class.

The initial `python3 -B ios/phone.py SIMULATOR_UDID --test` run passed 9 of 16 cases after the upgrade and 8 of 16 on the preceding revision. All seven failing workflows also failed on the earlier revision.

The [phone tests](../ios/Tests/PhoneTests.swift) exercise actual hit targets, including filing after keyboard dismissal, inherited areas in Details, scrolling through activity and returning a review pick. The [independent verifier](../ios/phone.py) reads the databases after the UI run. Offline editing, recovery and project work each use a separate store so a recovered draft cannot change another case’s launch screen. Check the persisted task text, filing, note revisions, acknowledgments and operation counts alongside the XCTest results.

All seven previously failing workflows passed in simulator rechecks. The compact layout exposed intermediate accessibility positions during keyboard dismissal and page slides. The [filing sheet](../ios/rune/src/phone/screen/sheets.rs) now uses the final safe area, and [moving lists](../ios/rune/src/phone/screen.rs) publish accessibility controls after the slide. The scrolling test checks the same row within two points after switching tabs, an edge gesture and Back. The unsigned device build linked successfully. Physical VoiceOver and touch checks remain separate.

## Stage 1 simulator result

**Passed the standalone engine trial.** Working tree based on `8115f7b`, Rust 1.93.0 debug, Xcode 27.3 (27C47), iPhone 18 Pro simulator running iOS 27.3 on Apple silicon. The [driver](../ios/check.py) builds a static [Rust example](../core/examples/ios_engine.rs) with the shared [headless caller](../core/tests/support/headless.rs), links an ad hoc signed [UIKit host](../ios/App.swift) and installs it as `org.next.enginecheck`. The host runs Rust on a background queue without product views. The simulator build targets iOS 17 for linking only. No support floor has been established.

Run from the repository root with full Xcode, Python 3, Rust and an installed iPhone simulator. Use the UDID of a disposable simulator in place of SIMULATOR_UDID, or omit it with one simulator booted.

```sh
rustup target add aarch64-apple-ios-sim
xcrun simctl list devices available
python3 ios/check.py SIMULATOR_UDID
```

Each run boots the selected simulator if necessary and prints a fresh directory under the test app’s Application Support. It leaves the test bundle and synthetic data available for inspection. No GTD_DB, real library, peer, sync transport or network service is used. The simulator network itself was not disabled.

| Launch | Observed outcome |
| --- | --- |
| capture · E1, E2 | Created a schema 33 store. In separate fixtures, forced a migration error at schema 4, verified rollback to 1, retried through 33 and found the legacy task. Refused schema 999. Saved unfiled Call Sam and a Work task in Next, renamed the latter and checkpointed an unsaved third draft. |
| locked · E3, E4, E5 | Fresh process read the saved order, scope, search, detail and confirmed receipts. Focusing Work preserved Activity and Unseen. Recovered the draft, refused agent access and forced a real SQLite writer lock failure. The two committed tasks remained unchanged. |
| retry · E4 | Recovered the prepared attempt, retried with its original IDs and replayed for the same receipt. For a fourth task, checkpointed then executed TaskWrite::Capture directly to stop after commit with the sidecar still present. |
| stale · E3, E4 | Recovery cleared the already committed attempt. A second connection closed a selected project. Submission returned ProjectClosed without silently moving the draft. |
| cancel · E3 | Reopened the refused draft with the original project and title and explicitly discarded it. |
| verify · E4 | Reopened without a draft. Each interrupted save had one event and a confirmed receipt. All tasks contained exactly four entries. |

The driver matched each completion marker to the launched PID, terminated the app between phases and checked draft presence after every stop. After the sixth termination a separate read-only Python SQLite connection verified integrity, foreign keys, schema, exact task IDs, titles, Next flags and eight ordered ledger entries, including four captures. No capture sidecar or temporary file remained.

**Limits.** These are controlled process stops at durable boundaries. The post-commit case splits checkpoint and execution deliberately. A migration failure is injected with a conflicting table. Random termination inside migration, physical airplane mode, suspension, protected storage and product UI remain unverified. See Stage 2 for the subsequent parity and in-process replica trials. The core library also compiled with `(cd core && cargo build --locked --lib --target aarch64-apple-ios)` after installing the device target. That build has no device signing or runtime evidence.

## Stage 2 simulator result

**Passed on iPhone 18 Pro Simulator, iOS 27.3.** Same toolchain and base revision as Stage 1. There are two separate checks. Run the following from the repository root after installing the target and selecting a disposable iPhone UDID.

```sh
python3 ios/check.py --suite SIMULATOR_UDID
```

The optional `--suite` runs the Rust unit and integration test binaries compiled for `aarch64-apple-ios-sim` through `xcrun simctl spawn`. That run used the former migration fixtures. The suite passed 233 tests including all 24 [client parity cases](CLIENT_PARITY.md#run-the-headless-cases). The extended deterministic stress simulation is ignored by default. No tests were filtered out. The same core cases passed on macOS.

With or without that flag, the driver installs the diagnostic app and runs the original nine processes followed by four Stage 3 processes. Launches 1–6 repeat Stage 1. Launches 7–9 run [the shared mechanics trial](../core/tests/support/mechanics.rs) on the app worker with six additional SQLite files. Each launch ends before the next begins.

| Launch | App worker result | Evidence across the process boundary |
| --- | --- | --- |
| queue | Injected a SQLite abort on the final correction of a four-operation standalone batch. Made a Review pick and retried it. Created independent project and whole-library pairs. Refused agent and reader edits, refused project-wide access to library Review, and rolled back a reused operation ID with different intent. Accepted four offline changes per replica. | Read-only inspection saw the original standalone task, one Review pick, four queued operations per phone, unchanged authorities, and a private note excluded from the project replica. |
| reconcile | Reopened the failed batch with no receipts, retried and replayed it, returned the saved Review pick, recovered pending commands and exchanged them in process. Refused stale title, note and reminder changes without recording successful receipts. Only the authority ran the inactivity sweep at the supplied 14-day boundary. | The idle task moved once to Maybe later. The scheduled task stayed active. Both replica passes completed cleanly. |
| reopen | Re-read all stores. Confirmed the returned Review choice, corrected linked note, parent title, author, note revision, local search, private-note scope, confirmed command statuses and day-only reminder transition at local midnight on leap day. | A separate Python SQLite reader checked integrity, foreign keys, visible work, private note isolation, reversed Review receipt and all four settled acceptances on each replica. Settled receipt rows remain in the queue table. |

### Acceptance coverage

- **E6** · [Two-writer editing](../core/tests/parity/editing.rs) exercises repeated stale review, explicit replacements, retry and stale clear. The installed app also discards three rejected stale attempts and verifies the accepted values after relaunch.
- **E7** · The app tests rollback across process termination, retry, replay and atomic refusal on both replica scopes. EDIT-01 additionally checks replay after a later rename and rejects changed intent.
- **E8** · The app checks the leap-day boundary and maintenance role. The simulator suite covers [timed delivery decisions](../core/tests/reminders.rs), [stale sweep candidates](../core/tests/inactivity.rs), [retention deadlines](../core/tests/retention.rs), [Review undo](../core/tests/rediscover.rs) and [owner-replica cleanup](../core/src/owner_cases.rs).

**Limits.** Replica grants are test fixtures and exchanges call Rust directly between isolated stores. No network enrollment, physical-device suspension, system notification delivery, production library, interactive editor or product UI was exercised. The simulator OS network remained enabled.

## Stage 3 simulator result

The simulator suite passed 234 Rust tests with one extended stress case ignored. Same simulator and toolchain as Stage 1. The shared engine at `16e81cf` was unchanged by the Mac conversation update in `23b1993`. The refreshed desktop suite passed 126 tests with three ignored. Run the two commands separately on a disposable English-language iPhone simulator. The first uses provisional authorization on a fresh install. The second drives the system UI through [XCUITest](../ios/Tests/PlatformTests.swift), installs two unique app identifiers and removes them after inspection. Leave the simulator available for the test. An overlapping run interrupted the locked-save phase. Running the app harness and XCUITest separately passed all 13 launches and all five permission and response checks. Xcode writes the test result under `ios/build/UITests/Logs/Test/`.

```sh
python3 ios/check.py --platform-only SIMULATOR_UDID
python3 -B ios/permissions.py SIMULATOR_UDID
```

| Check | Observed outcome |
| --- | --- |
| H1 · [storage](../ios/Storage.swift) | Injecting unavailable protected data before open left the store absent. The trial checked the Keychain item’s when-unlocked, device-only accessibility attribute. The public binding survived backgrounding and process death. A different key and a deleted key both blocked access. Independent inspection found the same binding, intact database and draft, directory mode 0700 and file modes 0600. The trial scanned store files for the raw private key. |
| H2 · [lifecycle](../ios/App.swift) | Opening Settings backgrounded the scene. Returning reused the same process. Subsequent launches reopened the draft from disk with no background execution grant. The driver compared launch and marker PIDs. |
| N1 · [permission checks](../ios/permissions.py) | The test selected Don’t Allow and Allow in separate installations. Denial refused scheduling and the stored draft remained recoverable. XCUITest switched Allow Notifications on and off in Settings. The app independently reported authorized and denied on the two foreground returns. |
| N2–N3 · [synthetic requests](../ios/Notifications.swift) | The OS held one pending request after replacement and none after cancellation. An expired request was refused. Foreground delivery reached the delegate. Background and terminated deliveries appeared in Notification Center and were withdrawn. Tapping a banner launched a fresh process and recovered the matching trial and version. |
| [Individual review](../core/examples/ios_engine/activity.rs) | Two agent updates stayed unseen after reopening. The separate owner action acknowledged only sequence 3. Read-only SQLite inspection checked integrity, both event rows and the exact acknowledgement receipt. |

**Limits.** The host requests complete protection, but this simulator returned no file protection class. Verify encryption enforcement, Keychain accessibility during actual lock, unlock after reboot and hardware suspension on a signed phone. The unavailable-data check supplies the gate value. There was no radio disconnect, OS eviction mid-transaction, paired transport, restored pairing or live task scheduling. Future task reconciliation and immediate delivery remain separate as described in the [runtime design](IOS_ARCHITECTURE.md#stage-3-simulator-host).

## Stage 4 simulator result

**Passed on iPhone 18 Pro Simulator, iOS 27.3, with a Mac owner replica and a Linux authority.** Working tree based on `70dda32`. The [driver](../ios/replication.py) builds the [Rust client](../sync/examples/ios_client.rs) with the earlier engine example, installs the diagnostic app and exercises two separate grants. Use full Xcode, an Apple silicon simulator, the Rust simulator target, Python 3.9 or newer and Docker with `rust:1.93-slim-bookworm`. The first build may fetch locked crates and the Rust image. Linux compilation uses vendored sources with networking disabled.

```sh
python3 -B ios/replication.py SIMULATOR_UDID
```

Run separately from the other simulator drivers. Add `--scope project` or `--scope owner` for one grant. Use a disposable simulator. The driver starts a short-lived container published on loopback, forwards encrypted TCP through a local test link and uses isolated paths for all three installations. It removes the temporary Mac and Linux fixtures on exit. It leaves the simulator trial directories for inspection and deletes the trial keys after revocation.

| Check | Evidence |
| --- | --- |
| Invitation and approval | The project trial uses the Mac QR renderer with a Linux project ticket. The owner trial presses Add device in [Rune Settings](../desktop/src/tests/pairing.rs), captures the rendered QR pixels at 2× and passes only those pixels to [Core Image](../ios/Pairing.swift). A second phone launch recovers the comparison code. Mac Settings verifies it and approves the pending peer. No database is published before approval. |
| Authority and scope | The QR host and phone’s persisted endpoint, public key and library match the Mac’s upstream authority. Expired, wrong-key, scope-mismatched and replayed invitations fail. The project replica excludes the other project and private note and refuses unfiled creation, project creation and device management. The owner replica sees both projects and the private note. Neither can run shared jobs. |
| Bootstrap and recovery | The link withholds a response after staging starts. Terminating the phone leaves no published or selected database. A fresh process retries. A second restart between publication and selection reopens the ready store. The Mac pairing process has exited before bootstrap. |
| Delivery and conflicts | With the link down, the phone reopens and queues a capture and linked note. After Linux commits the capture, the driver withholds the reply and terminates the phone. Fresh SQLite reads verify one creation, one receipt per operation and matching note authorship on three stores. Agent and stale choices fail. Keeping the main title and submitting a reviewed replacement both converge with unrelated edits intact. |
| In-flight edits and access loss | A separate local write completes while a pull response is blocked. A second sender is refused. The first pass reports one outstanding edit and the following pass delivers it. Revocation prevents reopening and clears selection. Linux retains the same library, authority role, generation and epoch. |

The accompanying simulator Rust suite passed 252 active tests with one extended stress case ignored. That run checked fresh and migrated SQLite stores at schema 36. The linked Rust example also builds for `aarch64-apple-ios`.

**Limits.** This exercises real encrypted transport over loopback, controlled network loss and process termination. The simulator consumes QR images directly. Camera optics, live camera authorization, iOS local network denial, changing physical networks, locked-device protection and remote host reachability remain unverified. No personal library, live authority transfer, replica reminder scheduling or iPhone product screens were involved.

## Stage 5 simulator result

**Passed on iPhone 18 Pro Simulator, iOS 27.3, Xcode 27.3 (27C47), Apple silicon.** The pinned `ios-hello` switch changed its heading and incremented the count once. The standalone Rust app and the [embedded UIKit view](../ios/rune/Host.swift) ran the [same 200-row fixture](../ios/rune/src/lib.rs) in debug builds.

| Interaction | Observed in both hosts |
| --- | --- |
| Open and edit | Tapping a row exposes the title editor and excludes background rows from accessibility. Typing, deleting the final character and saving updates the row. Cancel preserves its prior value. Return commits the second edit. The keyboard clears after each dismissal. |
| Scroll and resume | Repeated drags reach later rows without opening the sheet. A tapped row opens its own editor. After Home and reactivation the same row remains reachable. Rotation reflows the list. Fast downward swipes return to the two edited rows. |
| End of list | Fast upward swipes reach sample 200. Type in portrait, rotate with the keyboard open, append in landscape and save. The last row shows the combined title on return to portrait. |
| Appearance and size | Light at Large and dark at Accessibility XXXL. Row height increases. The field and action buttons stay above the software keyboard in portrait and Save updates the label at maximum text size. |

Use [UIKit embedding](IOS_ARCHITECTURE.md#stage-5-native-presentation) to retain the Swift scene and platform service boundaries. The fixture does not compare release performance. The debug static library emitted a compact unwind size warning when linked into Swift.

Run the [native trial](../ios/rune_trial.py) on a disposable Apple silicon simulator with full Xcode and rustup. The [Cargo root](../ios/rune/Cargo.toml) pins Rust 1.99.1 and the desktop Rune revision. Python builds and installs two ad hoc signed apps under `org.next.runetrial`, runs focused [XCUITests](../ios/Tests/RuneTests.swift) and restores the original appearance and text size in a finally block. The apps remain installed for inspection. They contain synthetic rows and no user data. Reopening starts with the original samples.

```sh
rustup target add --toolchain 1.99.1 aarch64-apple-ios-sim aarch64-apple-ios
python3 -B ios/rune_trial.py SIMULATOR_UDID
(cd ios/rune && IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo build --locked --target aarch64-apple-ios --features rune-lab)
```

Inspect the retained screenshots in the Xcode test results under `ios/build/UITests/Logs/Test`. Verify the list stays inside the safe area, text and controls remain legible, rows drawn after scrolling match the activated row and the editor clears the software keyboard. The device Cargo build covers Rust compilation and linking only.

**Regression case.** Rune can retain focus on the row that opened a modal. After scrolling, the accessibility tree then reports the offscreen button with the entire viewport as its frame. Closing the editor explicitly focuses the stationary heading. The test scrolls both edited rows away, checks that neither is exposed and activates a visible row by its current label.

**Limits.** Accessibility queries verify labels, roles, frames and modal isolation. Check spoken VoiceOver order, hardware keyboard and marked text, Reduce Motion, smaller screens, interruption by real device locking, sustained scroll performance and touch latency on hardware. The trial has no product screens or persistence. Engine evidence remains separate.

## Stage 6 simulator result

**Standalone product UI on iPhone 18 Pro Simulator, iOS 27.3.** Xcode 27.3 (27C47), Apple silicon, Rust 1.99.1 debug. [Next](../ios/rune/Next.swift) embeds Rune and opens its own local SQLite database. From the repository root, use full Xcode with the iPhone Simulator runtime and rustup. The [manifest](../ios/rune/rust-toolchain.toml) requests the simulator target.

```sh
xcrun simctl list devices available
python3 -B ios/phone.py SIMULATOR_UDID
python3 -B ios/phone.py SIMULATOR_UDID --test
```

The first command after discovery installs and launches the standalone app as `org.next.iphone`. The test mode builds a different bundle with a fresh ID, enables [simulator-only faults](../ios/rune/src/phone/worker/failures.rs) and removes that bundle after verification. See screenshots in `ios/build/UITests/Logs/Test`. No Mac library, account, network server, camera or sync enrollment is involved.

| [Touch test](../ios/Tests/PhoneTests.swift) | Observed behavior |
| --- | --- |
| testOfflineLibrary | Create from Next, rename, remove and restore Next, send consecutive notes via Return and arrow, read and correct a message. Find the task, return to its search and find corrected note text. Reopen an unsaved capture after termination. Submit the unsent thread draft from task details after typing it in Notes before the restart. |
| testWork | Create Work, capture in focused Next and create a project inheriting Work. Quick entry stays unfiled. Toggle Next from the list. Open a project conversation through Notes. Start an independent multiline conversation and reply. |
| testRecovery | A second connection holds a real SQLite writer lock through failure. Terminate and relaunch. The prepared capture IDs agree. Recreate the post-commit sidecar, then relaunch without a duplicate editor. A second owner connection closes the selected project before Save. Keep the title, select Unfiled explicitly and retry. Cancel a different draft and reopen. Agent reads and discard attempts are refused. |
| testScrolling | Drag a list of 45 real captures. Open a visible task and compare the detail title. Return by left-edge gesture and by button, checking the original row position within two points each time. |

The [driver](../ios/phone.py) opens the test databases read-only after XCUITest. It checks the eight task titles and destinations, Next flags, capture count, linked message order and correction, independent versus project subjects, absence of review acknowledgements, integrity and checkpoint cleanup. The navigation library retains exactly 45 tasks and 45 changes.

**Limits.** Offline here means the app operates entirely against its standalone store without a connected peer. No physical airplane-mode, VoiceOver, IME, lock-cycle or performance result is claimed. The device SDK linked the Swift host and Rust library without provisioning or installation. The debug linker warned that compact unwind offsets exceeded its table size. The product UI does not yet enroll a replica, route alerts, manage reminders or expose the full desktop Notes, Review and organization toolsets. See [Stage 4](#stage-4-simulator-result) for transport evidence and [Stage 5](#stage-5-simulator-result) for isolated host checks.

## Stage 7 simulator result

The [product](../ios/rune/Next.swift) runs on iPhone 18 Pro Simulator with iOS 27.3 and Xcode 27.3. These runs use a disposable bundle for each suite. The connected tests require the Docker Desktop and Rust setup from [Stage 4](#stage-4-simulator-result). The harness uses the loopback interface, generated identities and temporary stores. Never point it at a personal authority.

```sh
python3 -B ios/phone.py SIMULATOR_UDID --test
python3 -B ios/phone.py SIMULATOR_UDID --reminder
python3 -B ios/services.py SIMULATOR_UDID
python3 -B ios/services.py SIMULATOR_UDID --project
python3 -B ios/replication.py SIMULATOR_UDID
```

| Check | Evidence |
| --- | --- |
| Standalone | All four [Stage 6 touch tests](#stage-6-simulator-result) and independent checks passed with the services linked. |
| Project grant | Kill after QR claim and resume from the saved comparison code. Only kitchen is visible and Quick entry is scoped there. Drop the next TCP connection. Settings reports Out of date and one pending change. Retry sync opens a new connection, the queue settles and Linux sees the expected project membership. Revoke, sync again, check that selection is removed and return to the separate private store. |
| S5 conflict | Rename on the phone and independently on Linux. Pull from Notes with a task-note filter hiding the affected record. Observe Sync failed, compare the two titles, keep the authority version and wait for Synced. A fresh read confirms that all three databases contain the remote title. |
| Pairing and sync | [ServicesTests](../ios/Tests/PhoneTests.swift) scans actual Mac Settings QR pixels with Core Image. The [driver](../ios/services.py) compares the phone and Mac routes, provides the phone's comparison code to Mac Settings and checks the Linux authority identity, role, generation and epoch. Quick entry on each tab invalidates Synced. A pull brings the whole grant current. The timer is disabled during these manual gesture checks. The phone reopens its selection after termination. |
| Product workflows | Assignment, Return to send, converting a task to an independent note, type filter and title sort, Copy as Markdown, undo conversion, Maybe later and return, selection completion and Undo, Drop, restore and Activity passed. Cancelled deletion and library policy preview left the task and linked message intact. SQLite independently checks command history and separation from shared tasks. Copy was invoked without inspecting the system clipboard. |
| Timed reminders | The test enables notifications through SpringBoard. Settings reads the pending request count after scheduling, relaunch and switching to day-only. The cold-launch test changes only the initial picker date to a near minute. A real local banner opens the expected task after termination. Acknowledgement clears the timestamp and produces one durable change. Replica mode has an empty schedule. Permission denial and system Settings changes are covered separately by [Stage 3](#stage-3-simulator-result). |
| Transport recovery | Repeated [Stage 4](#stage-4-simulator-result) for project and owner scopes through the shared client. The harness exercises lost replies, interrupted bootstrap, edits during sync, conflicts and revocation independently of Rune. |

The core regression for reading replication conflicts in an existing snapshot runs in [both grant types](../core/src/owner_cases.rs). Local regressions passed with 253 core tests, 154 desktop tests run serially and four sync tests. The unsigned arm64 device build linked with the existing debug compact-unwind size warning.

**Remaining evidence.** No real library or camera was used. This leaves physical protection transitions, local network prompts, airplane mode, suspension, VoiceOver, text scaling and DST or time-zone changes on hardware open. The product tests do not exhaust every denied or uncertain queue state, every review and ordering action, every filter combination, or all destructive maintenance outcomes. Replica alerts and remote activity delivery remain out of scope until delivery ownership is defined.

**Connected product boundaries.** The phone selects one joined store alongside its private store. Managing multiple joins, replacing a revoked identity, access administration and authority transfer have no phone workflow. Settings resolves conflicting renames. Other rejected operations show queue counts. Scheduled alerts cover the next 60 eligible occurrences and refill on refresh. The [parity audit](#stage-7-desktop-to-phone-audit) tracks newer phone paths, including Activity paging and tab restoration.

### Functional parity recheck

The December 20 work is based on `70dda32` and includes the earlier uncommitted iPhone stages. The first regression run reproduced both navigation failures. Library lost its open project when returning from Search, and Next lost a visible row when returning from Notes. After the fix, `testWork` restored the project and query and `testScrolling` restored the same row to within two points.

| Run | Observed result |
| --- | --- |
| Standalone product | `python3 -B ios/phone.py SIMULATOR_UDID --test` passed all six XCUITests and independent checks. A project closed through another connection while Library was in the background. Returning to Library discarded that project path and the capture needed an explicit new destination. The project fixture refused closure with open work, changed the inherited area, ordered A and C after D, retained that order after relaunch, kept completion slots, and closed and reopened the project. A note arriving during a destructive preview made the first confirmation stale. A fresh confirmation deleted the task and its linked note. |
| Focused Notes and Review | `python3 -B ios/phone.py SIMULATOR_UDID --attention` passed. A second connection changed an older note during a correction. The phone retained the draft, displayed the latest version and replaced it only after review. The harness independently checked the final note revision and exact iOS clipboard contents. Of three agent events, only the middle one was acknowledged across restart. Review prepared a fresh window and kept a pick available to return after relaunch. |
| Owner grant and standalone workflows | `python3 -B ios/services.py SIMULATOR_UDID` passed. The phone joined a disposable Linux authority through Mac Settings approval, pulled on all four tabs, resolved a rename and kept the private library separate. The private-library UI restored a shelved reminder through Undo. Fresh SQLite reads checked all three paired stores and the separate standalone store. |
| Restricted project grant | `python3 -B ios/services.py SIMULATOR_UDID --project` passed. The phone recovered approval after termination, restricted capture to the approved project, reported the failed connection and pending work, retried to acceptance and removed the joined store selection after revocation. The authority stored the expected project ID and the private phone store stayed separate. |
| Reminder | `python3 -B ios/phone.py SIMULATOR_UDID --reminder` passed. A real simulator banner opened the right task after termination. A fresh SQLite read found the cleared reminder and exactly one acknowledgement. |
| Transport recovery | `python3 -B ios/replication.py SIMULATOR_UDID` passed for project and owner grants. The disposable peers survived terminated bootstrap and a lost sync reply, converged after offline changes and conflicts, and removed access after revocation. The isolated Linux installation remained the original authority. |
| Rust | 253 core, 153 serial desktop and four sync tests passed. One core case and five desktop cases were ignored by their suites. The desktop loopback cases needed socket access. |
| Device link | The production-feature arm64 iPhone build linked against the iPhoneOS 27.3 SDK with the existing debug compact-unwind warning. Signing, installation and physical-device behavior remain open. |

### Capture and recovery follow-up

The iPhone 18 Pro simulator running iOS 27.3 passed the following checks with disposable libraries. The capture, rollback and reminder cases also passed in the full eight-test standalone suite. The Rust client parity suite passed 25 tests, and the sync crate passed four.

| Check | Evidence |
| --- | --- |
| Project and area capture | `testCaptureDestinationsAndReminderPicker` chose a direct area and an area-less project in both orders. One draft survived termination, and SQLite confirmed both associations after save. An area-bearing project displayed its inherited area as read-only and stored no direct override. The restricted-project run showed only the granted project and filed there. |
| Reminders capture | New task from Upcoming reminders opened the native picker immediately with time off. The test exercised the time switch, chose a day reminder and found the task in Next. SQLite recorded a day reminder with Next off. Cancel returned to the capture editor. The separate cold-banner test passed after the picker change. |
| Batch rollback and exact retry | `testBatchRollbackAndStaleReminders` used a fixture-only SQLite trigger to reject the second of two assignments. A fresh connection counted zero assignment effects and zero operation records before retry. Retry reused both original operation IDs and produced one assignment change per task. |
| Stale reminders | A second SQLite connection replaced the reminder while the editor held an older version. The phone displayed the saved day and the proposed day or Off. Explicit replacement advanced the revision once. Cancelling the stale clear preserved the newer day. SQLite verified the final dates and revisions. |
| Denied and uncertain sync | Run `python3 -B ios/services.py SIMULATOR_UDID --outcome denied` and repeat with `--outcome uncertain`. The disposable authority denied a queued phone write after its write grant was removed and retained the read route. For uncertainty, the authority committed once, the loopback fixture dropped the acknowledgement and the receipt decision was made unavailable. Both phone queues retained their respective terminal outcome and Sync failed status after relaunch. Independent reads confirmed zero authority effects for denial and one committed task for uncertainty. |

Run `python3 -B ios/phone.py SIMULATOR_UDID --stage7` for the two focused phone cases. Run the reminder and restricted-project regressions separately from the other simulator suites.

The updated arm64 iPhone binary linked without provisioning against the iPhoneOS 27.3 SDK. The debug compact-unwind warning remains. Physical-device verification remains open.

## Stage 8 simulator result

The first visual pass compared the running iPhone 18 Pro with the original iPhone study and the Mac controls. Library is a directory. Review opens inside its Library tab path. Task rows expose completion and Next as distinct controls. Capture, filing, reminder and note reading retain the shared Rust commands. The Library gear opens Settings and the sync icon opens status, pairing and recovery. Appearance is stored on the phone. Sync details display the most recent successful pass recorded by this installation.

Use these commands on Apple silicon with Xcode and an installed iPhone simulator. Run the suites serially. Each invocation opens a disposable app container.

```sh
python3 -B ios/phone.py SIMULATOR_UDID --visual
python3 -B ios/phone.py SIMULATOR_UDID --detail
python3 -B ios/phone.py SIMULATOR_UDID --feedback
python3 -B ios/phone.py SIMULATOR_UDID --test
python3 -B ios/phone.py SIMULATOR_UDID --stage7
python3 -B ios/phone.py SIMULATOR_UDID --performance
python3 -B ios/phone.py SIMULATOR_UDID --reminder
python3 -B ios/services.py SIMULATOR_UDID
python3 -B ios/services.py SIMULATOR_UDID --project
python3 -B ios/services.py SIMULATOR_UDID --outcome denied
python3 -B ios/services.py SIMULATOR_UDID --outcome uncertain
```

| Check | Observed result |
| --- | --- |
| Visual and accessibility layout | `--visual` passed on iPhone 18 Pro at standard text size and iPhone 17e at Accessibility Medium on iOS 27.3. Capture and its keyboard, full Reminders heading, task detail, empty and populated lists, focus, Settings and Sync were inspected from simulator screenshots. Dark survived relaunch, and Light and System applied from Settings. The compact recheck showed the full area label and kept Jump to newest out of an empty task conversation. |
| Standalone | All nine XCUITests passed. The full run independently checked task membership, conversation order, project ordering, project Markdown on the clipboard, explicit event acknowledgement and Review recovery. The read-only reminder audit still expected the old picker default. `--stage7` passed both focused tests and independent SQLite checks after the audit was updated to assert the saved day. The stale clear retained the remote day and the replacement advanced one revision. |
| Owner and project grants | The owner trial passed pulls on all four tabs, isolated Mac approval, rename resolution against Linux, device notification settings and separate private storage. The restricted trial passed pending work after disconnect, retry and revocation. Both used generated identities and disposable stores. |
| Terminal sync outcomes | Denied and uncertain status persisted across relaunch. Independent authority reads found zero committed denied tasks and one committed uncertain task. |
| Local notification | The simulator delivered a timed banner after termination. Tapping it opened the task and acknowledgement cleared the reminder with one recorded change. |
| Shared code | 253 core, 154 desktop and four sync tests passed. The suites ignored one core and five desktop cases. Mac and iPhone use the same project Markdown formatter. |

The arm64 iPhone build linked against the iPhoneOS 27.3 SDK with a minimum target of 17.0. The debug linker reported the existing compact-unwind size warning. Provisioning, installation on hardware, physical VoiceOver and interrupted network and protection transitions still need device checks.

### Matched performance fixture

The iPhone 18 Pro Simulator on iOS 27.3 ran the same debug-build fixture before and after the UI changes. The baseline was the original Stage 7 worktree based on `70dda32`. The fixture started with 320 Next tasks and 96 notes. It measured three process launches, searches and saves, plus five fixed drags. SQLite independently confirmed the additional three tasks and the unchanged note fixture. The updated test verified the active row and its scroll position after opening detail, going Back and switching tabs.

| Measurement | Before | After |
| --- | ---: | ---: |
| Launch to visible task, XCTest median | 4.44 s | 3.66 s |
| Type query to visible result, XCTest median | 1.37 s | 1.38 s |
| Type title to durable draft, XCTest median | 1.57 s | 1.53 s |
| Save tap to visible task, XCTest median | 1.72 s | 1.62 s |
| Late display callbacks during drag | 115 of 243 (47.3%) | 12 of 408 (2.9%) |
| Longest display callback interval | 65.28 ms | 39.98 ms |
| Median process footprint during drags | 80.6 MiB | 64.2 MiB |

Large task sections now build only the on-screen and nearby rows. Search shows up to four recent tasks before typing. Superseded search results and draft acknowledgements skip UI rebuilding. A callback counts as late when its interval exceeds 1.5 times the expected interval. This probes main-thread scheduling. XCTest timings include automation overhead. The fixture measures simulator debug behavior and leaves physical-device rendering and release-build performance open.

### Shared task lookup and command offers

The desktop and phone now build the same task ID index once per snapshot. A virtual row, a detail screen and a note's parent lookup can each resolve an ID without scanning all open, completed, dropped and later tasks. History requests its timeline once. The phone's list and detail Next controls retain the edit from the displayed offer and use the same submission and retry path. The [architecture](IOS_ARCHITECTURE.md#stage-8-presentation-and-performance) describes the worker and presentation boundary.

The debug simulator fixture ran on the iPhone 18 Pro, iOS 27.3, in disposable standalone libraries from the working tree based on `70dda32`. Each run used 320 Next tasks, 96 notes, three launches/searches/saves and five fixed drags. The table compares the pre-change run with a repeat after the other local test suites finished.

| Measurement | Before | After |
| --- | ---: | ---: |
| Launch to visible task, median | 3.849 s | 3.854 s |
| Type query to visible result, median | 1.384 s | 1.367 s |
| Type title to durable draft, median | 1.531 s | 1.509 s |
| Save tap to visible task, median | 1.617 s | 1.602 s |
| Worker initial snapshot, median | 33.08 ms | 33.39 ms |
| Worker refresh snapshot, median | 38.59 ms | 37.42 ms |
| Late display callbacks during drags | 14/403 (3.5%) | 11/407 (2.7%) |
| Longest callback interval | 44.05 ms | 43.01 ms |
| Median process footprint during drags | 62.8 MiB | 63.7 MiB |

An earlier post-change run overlapped Rust tests, recording a 4.284 s median launch, 65.04 ms initial snapshot and 24/400 late callbacks. These short runs show similar interaction latency under comparable load. Both updated runs preserved the scroll anchor across Back and tab switching. SQLite independently confirmed 323 Next tasks, the three saved titles, 96 notes and a cleared capture checkpoint.

The [Rust lookup benchmark](../core/tests/task_view.rs) isolates 1,600 task ID resolutions at 100 evenly spaced list offsets. These are medians of three optimized macOS runs on synthetic task rows. Index construction happens once per published snapshot, outside the read transaction. Run `cargo test --locked --release --test task_view virtual_row_lookup_cost -- --ignored --exact --nocapture` from `core/`.

| Tasks | Linear scan | Indexed lookup | Build index |
| ---: | ---: | ---: | ---: |
| 320 | 0.580 ms | 0.023 ms | 0.025 ms |
| 3,200 | 4.782 ms | 0.050 ms | 0.183 ms |
| 32,000 | 48.278 ms | 0.116 ms | 2.963 ms |

The simulator feedback test also exercised Remove from Next and Make Next in detail, shelving, undo, completion and reopening. The fixture checked the final three task dispositions in SQLite. Core and desktop passed their locked Cargo suites. Physical-device rendering, energy use and release-build phone latency remain unmeasured in this pass.

Two remaining costs have different owners.

- The [worker](../ios/rune/src/phone/worker.rs) reads the full workspace after writes and on Activity pagination. Measure the individual queries before introducing a partial refresh. Any narrower read needs to detect a change from another connection and preserve the current full-refresh recovery path.
- The [Notes view](../ios/rune/src/phone/screen/threads.rs) groups conversations on redraw and formats three clipboard payloads while rendering a selection. A large Notes selection fixture would distinguish grouping cost from export cost. The desktop already formats the selected export in its [copy handler](../desktop/src/copy.rs).

## Stage 9 signed preview

The signed iPhone target is [NextPreview](../ios/NextPreview.xcodeproj/project.pbxproj). It uses the same UIKit/Rune phone app as the simulator. Its configured bundle identifier gives it its own app container and Keychain account. Keep its local trial library across updates by reinstalling over that ID with the same team. Select only disposable authorities when testing pairing.

### Build, sign and install

Use full Xcode and rustup. Sign in to the development account in Xcode, connect and trust the phone over USB, and enable Developer Mode on the iPhone. The iCloud account on the phone is independent of the signing account. Configure the team and bundle identifier in [the local signing file](../ios/README.md#install-on-your-iphone). Xcode automatic provisioning signs this private development build. See [Apple's Developer Mode guide](https://developer.apple.com/documentation/xcode/enabling-developer-mode-on-a-device) and [Xcode capability setup](https://developer.apple.com/documentation/xcode/adding-capabilities-to-your-app).

```sh
rustup target add --toolchain 1.99.1 aarch64-apple-ios
xcrun devicectl list devices
xcodebuild -project ios/NextPreview.xcodeproj -scheme NextPreview \
  -destination "platform=iOS,arch=arm64,id=$PREVIEW_DEVICE" \
  -derivedDataPath ios/build/Preview \
  -allowProvisioningUpdates -allowProvisioningDeviceRegistration build

preview_app=ios/build/Preview/Build/Products/Release-iphoneos/Next.app
codesign --verify --strict "$preview_app"
codesign -d --entitlements - "$preview_app"
xcrun devicectl device install app --device "$PREVIEW_DEVICE" "$preview_app"
preview_id=$(plutil -extract CFBundleIdentifier raw "$preview_app/Info.plist")
xcrun devicectl device info apps --device "$PREVIEW_DEVICE" --bundle-id "$preview_id"
xcrun devicectl device process launch --device "$PREVIEW_DEVICE" "$preview_id"
```

Set `PREVIEW_DEVICE` to the physical UDID listed by CoreDevice and use `PREVIEW_TEAM` only for the separate test runner below. Keep per-user signing settings out of the tracked project. For a link-only check use `-destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO` and a separate derived data directory. Check that the signed identity is for the preview and carries `NSFileProtectionComplete`. The development provisioning profile has an expiry date. Re-sign and update the same app before expiry to keep using the trial library.

### Build boundary evidence

The iPhoneOS release executable is arm64 with an iOS 17 deployment target. `cargo tree --manifest-path ios/rune/Cargo.toml --locked --target aarch64-apple-ios -e features` resolves the SQLite and outbound replication client. MCP, the sidecar agent registry feature, QR generation, Rune media and developer tooling, and the standalone Rune example are absent from the resolved build. The Mach-O imports `connect` and omits `bind`, `listen` and `accept`. Its symbols exclude the sync listener and administrative entry points, the agent registry and Stage 5 lab. Rune retains a generic accessor for an empty inspect socket slot. Its server implementation and start path are compiled out. The Swift target excludes the diagnostic apps and performance source and defines no `NEXT_TESTS`. Rust simulator fixtures are also excluded. See [runtime choices](IOS_ARCHITECTURE.md#stage-9-phone-build).

Core, sync and the local MCP server passed on macOS. Serial desktop passed 153 tests with five ignored after rerunning with loopback available. The client-only core independently passed the replicated directory and mention convergence case. Eight standalone simulator tests passed together. The Work case lost its test runner during an overlapping simulator run and passed on its own with exclusive simulator access. The disposable [connected product fixture](../ios/services.py) built a Linux sync authority, paired through a Mac-rendered QR, pulled on all four simulator tabs and verified equivalent SQLite state on all three installations. A separate project-grant run verified scope enforcement, retry and revocation.

### Physical results

Xcode 27.3 signed and installed the preview on a physical iPhone. CoreDevice independently reported the installed identity and launched it. The first copy of `Library/Application Support/Next` from the running preview contained a newly created SQLite library with zero tasks and a passing integrity check. Its identity binding belongs to this preview.

The [physical capture case](../ios/Tests/PhoneTests.swift) used the wired XCTest runner while the phone was in Airplane Mode. It typed and saved a task and linked note, went to the Home Screen and returned, terminated and reopened the app, and located the task and its note through Search. A fresh SQLite read found the task and note linked by the change history. The first in-place update preserved the exact task, note and installation binding. A file read through CoreDevice while `passcodeRequired` was true failed at the protected database with a permission error. After unlock and a second update the preview relaunched, the original identity was present and SQLite integrity passed. The later read found a permanent deletion in the trial history.

Build 3 was installed with the [opaque full-bleed icon](../ios/PreviewAssets.xcassets/AppIcon.appiconset/Next.png). CoreDevice returned the installed icon with the iOS mask and no placeholder. The physical timed-reminder run was stopped for the owner trial before delivery or cold routing could be verified. Physical VoiceOver, larger text, sustained scrolling, camera pairing and network transitions remain open.

### Repeat on a physical device

Set `PREVIEW_TEAM` to your Team ID. Sign the separate runner and install it as a development app. With Xcode 27.3, running the existing simulator suite scheme directly against this iPhone selected an unsupported root install mode. [PreviewDevice.xctestrun](../ios/PreviewDevice.xctestrun) is a template. Insert the signed app’s `preview_id` from the build above so XCTest launches that app. The resulting file tells Xcode to use the two already-installed bundles. Test records stay in the disposable preview library.

```sh
xcodebuild build-for-testing -project ios/PlatformTests.xcodeproj -scheme PlatformTests \
  -destination "platform=iOS,arch=arm64,id=$PREVIEW_DEVICE" \
  -derivedDataPath ios/build/PreviewTests DEVELOPMENT_TEAM="$PREVIEW_TEAM" \
  CODE_SIGN_STYLE=Automatic -allowProvisioningUpdates
xcrun devicectl device install app --device "$PREVIEW_DEVICE" \
  ios/build/PreviewTests/Build/Products/Debug-iphoneos/PlatformTests-Runner.app
plutil -insert PlatformTests.UITargetAppBundleIdentifier -string "$preview_id" \
  -o ios/build/PreviewTests/PreviewDevice.xctestrun ios/PreviewDevice.xctestrun
xcodebuild test-without-building -xctestrun ios/build/PreviewTests/PreviewDevice.xctestrun \
  -destination "platform=iOS,arch=arm64,id=$PREVIEW_DEVICE" \
  -only-testing:PlatformTests/PreviewDeviceTests/testStandaloneCaptureAfterRestart \
  -parallel-testing-enabled NO
```

Keep USB connected and the device unlocked for the runner. For offline evidence, enable Airplane Mode and turn Wi-Fi off before the test. Copy the preview's application support directory after each test and open its database read-only. Compare task and note IDs with the prior copy during upgrade or lock recovery. Physical checks for network changes and restrictions, camera pairing, accessibility and local notification settings have separate acceptance cases below.

### Project header and Activity follow-up

The iPhone project title has the full row. Project notes and project settings are reachable from the project toolbar. Activity opens on Unseen from the toolbar and Library browsing, with All activity still available. Per-task history opens the full feed for that task. In the feed, each unseen event has a separate, labeled acknowledgement control.

The iPhone 17e simulator at Accessibility Medium passed the project-title and toolbar layout checks, the Unseen empty state and reopening on Unseen after visiting All activity. The iPhone 18 Pro simulator showed three unseen events with separate acknowledgement controls. Independent SQLite reads confirmed only the explicitly acknowledged event was marked seen, including after restart. The production iPhoneOS preview target linked without signing. Build 4 includes this follow-up.

### Search follow-up

Search centers the query in a full-width field with an inline clear button. Task results have a separate completion target using the same shared offer and command as list rows. Completed matches move to the Completed group and can be undone while the completion offer is current. The result title opens the task and Back preserves the query.

The iPhone 17e simulator at Accessibility Medium exercised the search field, adjacent tap targets, completion, undo and detail navigation. A read-only SQLite query found one CompleteTask and one ReopenTask event and the task active again. The arm64 iPhoneOS preview linked without signing.

### Navigation, settings and capture update

For `--feedback`, inspect the simulator recording between taps as well as the final screens. A navigation root with Rune’s `mount_whole()` suppresses the entrance slide even when the destination and Back assertions pass. The simulator exercises pull, completion and reopening. Verify tactile feedback separately on hardware.

Upcoming reminders opened from Next stays under Next. Back restores the parent view and reselecting a tab returns to its root. The iPhone uses Rune's slide transitions for list, task and conversation drill-ins, including Rune's Reduce Motion handling. The shared view-settings control uses the desktop sliders icon and exposes Area, local filters, Project settings where applicable, and App settings. The bottom plus starts Quick Entry. The add control beside the title supplies contextual defaults.

The compact iPhone 17e simulator at Accessibility Medium passed the Next → Upcoming reminders → Back path, tab reselection, unfiled Quick Entry, contextual reminder capture, project and app settings, search, and Activity defaults. The signed Next Preview 0.1.0 build 4 installed in place over CoreDevice's local-network connection. CoreDevice reported build 4 under the existing preview bundle identifier. No app launch or physical-device tests accompanied this update. Synced-library notifications remain pending. Timed reminders in the private library continue to use the existing scheduler.

### Completion circle follow-up

The phone scales the completion circle from the desktop's 18-point circle beside a 15-point title. The ring and checked fill use the same diameter in Lists, Search and task detail, with a 44-point tap target. The iPhone 17e simulator at Accessibility Medium showed the resized ring and passed direct completion and undo. Signed Next Preview 0.1.0 build 5 was installed over the local network and verified by its installed bundle version. The app was left for the owner to open.

### Reminders header follow-up

iPhone page titles use the full content width, with contextual actions on the row below. The [visual case](../ios/Tests/PhoneTests.swift) opens Upcoming reminders from Next and checks that Add task and Select sit below the full title, align and remain tappable. It passed on iPhone 18 Pro at standard text and iPhone 17e at Accessibility Medium, both on iOS 27.3. Signed Next Preview 0.1.0 build 6 was installed over the local network and verified by its installed bundle version.

### Library capture follow-up

The Library directory uses the bottom plus for Quick Entry. The [visual case](../ios/Tests/PhoneTests.swift) confirmed the header has no Add task button, Quick Entry starts unfiled, and a project still offers its contextual add button. It passed on the iPhone 18 Pro simulator. Signed Next Preview 0.1.0 build 7 was installed over the local network and verified by its installed bundle version.

### View settings follow-up

The iPhone view settings sheet uses aligned icon rows, inset dividers and a trailing close button. The Area row displays the current focus. The [visual case](../ios/Tests/PhoneTests.swift) checked the row alignment, tap targets, and project and Library settings entries on iPhone 18 Pro at standard text and iPhone 17e at Accessibility Medium. Signed Next Preview 0.1.0 build 8 was installed over the local network and verified by its installed bundle version.

### Contextual capture and Home Screen Quick Entry

The blue plus is the capture control for the current view. Next keeps the Next default, projects supply their filing, Reminders opens the date picker, and Notes opens a note. Library and Search show the filing picker before opening a task. Review, Maybe later, Completed and Dropped have no capture control. The [Home Screen case](../ios/Tests/PhoneTests.swift) tapped Quick Entry through SpringBoard with Next running and after termination. It verified unfiled capture, saved draft recovery and subsequent fresh capture. Both updated visual and shortcut cases passed on iPhone 18 Pro Simulator. Signed Next Preview 0.1.0 build 9 was installed over the local network and verified by its installed bundle version.

### Filing picker layout follow-up

The filing picker shares the View Settings header, row sizing and inset dividers. It uses tray, folder and grid icons for Unfiled, projects and areas. Project rows show their area where applicable. The [visual case](../ios/Tests/PhoneTests.swift) checked the header alignment, filing rows and project selection on the iPhone 18 Pro simulator. Signed Next Preview 0.1.0 build 10 was installed over the local network and verified by its installed bundle version.

### Activity on list views

The main list toolbar always includes Activity, including on projects and reminder drill-ins. It opens on Unseen and dismisses back to the current list. Task and conversation detail use their existing actions. The [visual case](../ios/Tests/PhoneTests.swift) checked the project toolbar beside Back, list access, and detail headers on the iPhone 18 Pro at standard text and iPhone 17e at Accessibility Medium. The separate Quick Entry test passed on iPhone 18 Pro. On the compact simulator it could not see the saved-draft status below the keyboard. Signed Next Preview 0.1.0 build 11 was installed over the local network and verified by its installed bundle version.

### Quick Entry status and Activity controls

Quick Entry shows the saved-draft status in the capture header. The iPhone 17e simulator at Accessibility Medium verified that the status stayed above the keyboard and the draft reopened through the Home Screen shortcut. In Activity, a balanced header centers the title and Unseen offers Mark all as read. The iPhone 18 Pro simulator checked that the action honored the current Area, preserved unread events outside the Area, and survived restart. An independent SQLite check read the resulting per-task read cursors. Signed Next Preview 0.1.0 build 12 was installed over the local network and verified by its installed bundle version.

### Activity after marking all as read

The current iPhone label is **Mark all as seen**. In a thread this action targets only unseen note events for the displayed conversation. In Activity it applies to the current Area. The `--attention` run uses separate simulator libraries to check these scopes independently.

Once the batch succeeds, Unseen switches to All activity in the same Area. The [Activity case](../ios/Tests/PhoneTests.swift) checks that newly read rows are visible there, updates outside the focused Area remain unread, and the read state survives restart. Signed Next Preview 0.1.0 build 13 was installed over the local network and verified by its installed bundle version.

### Build 18 interaction checks

The phone and desktop now share their workspace colors and reminder calendar rules. The phone keeps view actions, Activity and View settings in the top toolbar. View settings shows sync status.

Use `--visual` in [the simulator runner](../ios/phone.py) to check capture status during typing, Project notes Back, inline reminders, the dedicated timeline, Library ordering and both appearances. Use `--attention` for filtered note entry and returning from a reader’s toolbar, and `--feedback` for reverse, dismiss and expiry of an undo offer. Each uses a disposable library.

### Build 21 simplified task screens

The iPhone 18 Pro simulator opened a task with its filing context visible and Details collapsed, then expanded the project, inherited Area and assignment fields. The Notes and Search cases opened a specific task entry, edited through the reader, and returned to the parent task. The filtered Notes case checked the older entry was visible in task history after Done and the filter survived Back. The feedback case exercised completion and Undo. The signed preview was installed over CoreDevice’s local-network connection on the paired physical iPhone 18 Pro. Its installed app inventory reported version 0.1.0, build 21.

### Registered-phone OTA export

Archive the Release `NextPreview` scheme for generic iOS and use Xcode’s Debugging export with the same team and bundle identifier as the installed preview. Before publishing, compare the exported app’s signed `application-identifier` and team with the last working export. Stop if either differs. Check the signature and the registered device in the **exported IPA**. Build 20 uses the existing preview identifier and adds the dedicated Review tab.

For a private cellular install, serve the IPA, an installation manifest and a landing page over trusted HTTPS on the tailnet. The manifest’s software-package URL names the IPA and its metadata matches the exported app’s identifier and build. The page opens `itms-services://?action=download-manifest&url=…` with the encoded HTTPS manifest URL. The Mac app version of Tailscale Serve can proxy a loopback server. Expose only the installation files. Verify the downloaded IPA against the export and confirm the build separately on the phone. In Safari, the owner opens the page with Tailscale connected and confirms installation.

## Reproduce the baseline

Run from the repository root during implementation. Record the revision and actual case counts, including failures and filtered cases. These commands exercise existing targets.

```sh
(cd core && cargo test --locked --test client_parity)
(cd core && cargo test --locked --test interactive)
(cd core && cargo test --locked)
(cd sync && cargo test --locked)
(cd desktop && cargo test --locked)
```

Inspect [local cases](../core/tests/client_parity.rs), [editing races](../core/tests/parity/editing.rs), [replicas](../core/tests/parity/replicas.rs) and [headless caller](../core/tests/support/headless.rs). The harness reopens databases, reconstructs a post-commit checkpoint and exchanges messages in process. Add real termination, system scheduling and network trials separately. Record actual Xcode schemes, destinations and commands after the first successful builds.

## Test discipline

- Use disposable application containers, peer identities and libraries. Never inherit the desktop database path, project binding, production credentials or a real notification destination. Use a test recipient only with permission.
- Start from a goal such as “Save Call Sam for Work and find it after restart.” Have a fresh caller discover the operation from public contracts. Include an allowed choice and a refusal. Record where discovery failed. Follow [R26](ARCHITECTURE.md#headless-behavior-and-verification-r26).
- Seed project P in Work, private unfiled U, a Home task, a linked note, a standalone note and a known owner. Use separate empty fixtures for bootstrap. Supply time, calendar, IDs and retry advances in the harness. Keep one fixture manifest across hosts.
- Assert with a fresh connection via `Library::open_current` after commit or process restart. Compare stable IDs, effective membership, history, receipt status, note links and outstanding work. For convergence, read each peer independently. A success label, server response or screenshot alone cannot pass a storage case.
- Run applicable write cases on standalone and both grant types. Project scope must refuse or hide out-of-scope operations. A second client cannot gain access by presenting another actor.

## Engine gates

| ID and reference | Exercise | Independent pass condition |
| --- | --- | --- |
| E1 · bootstrap | Build the core library for simulator and device. Link it into a minimal iOS host. Create and reopen a file, then try older and newer fixtures. | Fresh connection sees schema 37, intact links and working participant search. Both unsupported stores remain untouched. Record actual device launch. |
| E2 · CAP-01, CAP-03 | In airplane mode save unfiled Quick entry, contextual Next in Work and project capture. Read Next, All and detail. | Exactly one task per intent. Correct area, project and Next defaults. No leakage into the next Quick entry. |
| E3 · CAP-02, CAP-04 | Hold another writer lock through failure. Retry twice. Close the chosen project in a second connection before another Save. | Same IDs produce one creation. Stale destination preserves input and requires an explicit new choice. Cancel persists nothing. |
| E4 · CAP-05, CAP-06 | Terminate after a completed draft checkpoint, after persisting the prepared attempt inside `capture_outcome` and after commit before cleanup. Try reading and discarding the draft as an agent. | Unsubmitted text and destination recover without creation. Accepted or pending save leaves one task and no resumed editor. Agent access denied. Repeat on both replicas. |
| E5 · VIEW-01, TASK-01 | Search, rename, toggle Next, relaunch offline and filter by area. Read without touching the task. | Detail, search, list order and history agree. Passive reads preserve activity time and Unseen. |
| E6 · TASK-03, NOTE-02, TIME-03 | Race two title changes, correct a note elsewhere and replace a reminder before clear. | Each stale version requires review. Cancel preserves the winning edit. An identical retry has one effect. |
| E7 · EDIT-01 | Fail the final correction in a mixed batch. Retry, make a later change and replay. | No partial writes or receipts after rollback. Replay preserves later work. Changed payload under the same ID fails. |
| E8 · role and calendar | Advance a supplied time across day boundaries and inactivity or cleanup deadlines. Run maintenance on authority and replica. | Due membership matches [reminder cases](../core/tests/reminders.rs). Only eligible authority performs shared jobs. Stale candidates survive or fail according to [inactivity](../core/tests/inactivity.rs) and [retention](../core/tests/retention.rs). |

## Platform and transport gates

| ID | Exercise | Pass condition |
| --- | --- | --- |
| H1 · files and identity | Lock, unlock, cold launch, simulate missing key and failed protected-file access. Switch stores after a pending join. | No replacement database, key regeneration for an existing pairing, plaintext secret copy or cross-library draft. Original store remains selectable. |
| H2 · lifecycle | Suspend during checkpoint, active read and network wait. Deliver duplicate wakeups and stale query responses. Deny background time. | Foreground restores committed data, discards obsolete responses and starts at most one sender per library. Local edits do not wait on a socket. |
| S1 · ACCESS-01 | Reject wrong or expired invitation. Approve P after key comparison. Interrupt initial snapshot before publication and again before selection. Refuse private capture and project creation on P. Deliver a late page after revocation. Repeat separately with explicit owner grant. | Interrupted bootstrap preserves the original library. P never exposes U or standalone private notes. Revoked data cannot be reapplied. Only owner scope includes private work. Verify selected store after restart. |
| S2 · SYNC-01 | Offline capture and attributed note, restart, lose an accepted reply, reconnect. | One task and one linked note with correct authorship on phone, Mac and isolated Linux peer. No outstanding operations. |
| S3 · SYNC-02 | Diverge titles and save unrelated work. Try agent and stale resolutions. Separately keep main and save a reviewed replacement. | Refusals preserve dispute. Both valid outcomes converge with unrelated work intact. No green badge during conflict. |
| S4 · SYNC-03 | Save during a pull. Suspend between exchanges and terminate after acceptance. Advance retry time virtually, then repeat over real transport. | Later save gets another pass. Known acceptance catches up without another push. No duplicate effect after uncertain reply. |
| S5 · status | From every tab pull with filters active. Inject waiting, disconnect, stopped, denied, uncertain and complete outcomes. Retry. | Entire grant refreshes, including records outside the filter. Status and counts agree across tabs. Only clean completion earns Synced. New local save clears it. |
| S6 · connectivity | Deny local network access, change network, leave authority asleep, then reconnect. | Local reads and writes remain usable. Explain the failure, respect backoff and recover through foreground or explicit retry. A disconnected replica stays a replica. |

## Notifications on a physical phone

### Automatic notifications

Follow the [automatic setup](../ios/README.md#automatic-notifications) on a development-signed phone paired to a disposable whole-library authority. Open Next, allow notifications, set a handle under Identity and enable all three categories. Wait for **Saved on main device** before locking the phone.

Have a permitted agent complete a task and then mention the configured handle in a separate note. Set a future timed reminder. Space the events apart so each can produce a distinct alert. Check that each lock-screen alert omits library content and opens Next. Disable mentions, wait for confirmation and repeat with a new mention. Verify the note syncs without an alert and that the Mac retains its own preferences.

The paired simulator test checks sync and local storage. The sandbox probe below checks one-off delivery. Neither establishes automatic delivery on a physical phone.

### APNs sandbox probe

This experiment sends a single generic alert. It does not connect task events to pushes. Use a registered test phone and a development profile with Push Notifications enabled for the [configured App ID](../ios/README.md#install-on-your-iphone). The ordinary preview does not need this capability.

In [Apple Developer Identifiers](https://developer.apple.com/account/resources/identifiers/list), select the explicit App ID matching your local bundle identifier, enable Push Notifications and save. Sign in to Xcode with that team. Set `PREVIEW_DEVICE` from `xcrun devicectl list devices`. Run from the checkout root. The provisioning flag lets Xcode update the signing profile.

```sh
xcodebuild -project ios/NextPreview.xcodeproj -scheme NextPreview \
  -destination generic/platform=iOS -derivedDataPath ios/build/PushProbe \
  SWIFT_ACTIVE_COMPILATION_CONDITIONS=NEXT_APNS_PROBE \
  CODE_SIGN_ENTITLEMENTS=PushProbe.entitlements -allowProvisioningUpdates build
probe=ios/build/PushProbe/Build/Products/Release-iphoneos/Next.app
codesign --verify --strict "$probe"
codesign -d --entitlements - "$probe"
```

Verify the existing application identifier, complete data protection and development APNs entitlement before installing in place. Close Next, unlock the phone and launch the probe once.

```sh
probe_id=$(plutil -extract CFBundleIdentifier raw "$probe/Info.plist")
xcrun devicectl device install app --device "$PREVIEW_DEVICE" "$probe"
xcrun devicectl device process launch --terminate-existing --device "$PREVIEW_DEVICE" "$probe_id" -- -nextPushProbe
```

Allow alerts and choose **Copy token**. The clipboard item expires after two minutes and may transfer via Universal Clipboard. Keep the token out of logs and chat. In the [Apple Push Notifications Console](https://developer.apple.com/notifications/push-notifications-console/), select your app and Development, paste the device token and prepare an alert. Lock the phone before sending. Repeat with the [Linux sender](../server/linux/README.md#send-a-sandbox-push). To get a fresh token, unlock the phone and repeat just the launch command.

**Physical result.** A development-signed build 36 received a console alert. The standalone Linux sender then obtained APNs acceptance twice. The owner confirmed a visible notification and opening Next by tapping it. Force-quit delivery, reminder state and task-specific navigation were not verified. A regular signed build restores the ordinary preview without the probe.

### Physical delivery checks

Use synthetic requests first. Observe the OS pending list, delivered list where available, actual display and tap routing separately. Record permission and device settings. Do not infer display from acceptance.

| ID | Trial | Required result |
| --- | --- | --- |
| N1 · authorization | Decline, enable in Settings, later disable. Repeat while offline. | Saves and surfaced reminders always work. No prompt loop. Refresh permission on return. |
| N2 · TIME-01 | Day-only and timed reminders. Exercise foreground, background and terminated app, locked phone, local midnight, time-zone change and daylight-saving boundary. | Only authorized timed occurrences request alerts. Compare due instants with Rust and observe the actual phone separately. |
| N3 · TIME-02, TIME-03 | Replace, clear, complete, drop and delete before due. Kill between committing the decision and adding or removing the OS request. Force scheduling failure. | Reconciliation removes obsolete requests, preserves the latest version and prevents duplicate immediate posting. Report unscheduled work. A stale tap cannot alter a replacement. |
| N4 · replica safety | Sync a reminder to a replica and revoke its grant. Model cancellation elsewhere while the phone is offline. | Current replica schedules nothing. Future relay remains gated on explicit destination, version and bounded stale-alert policy. |
| N5 · remote activity | Test opt-out, self edits, initial snapshot, agent completion, owner mention, backlog, duplicate, sender crash, revocation and handoff. | Only eligible confirmed events. Old sender fenced. Generic payload, bounded retries, one logical intent per destination. Delivery failure leaves sync usable. |
| N6 · routing | Open a permitted test alert before its change syncs, then with the record removed or access revoked. | Cold and warm launch show authorized Activity or safe unavailable state. Unseen stays unchanged. Record Mac, provider and physical phone results separately. |

## Product parity and release evidence

Use [the behavior vectors](CLIENT_PARITY.md#behavior-vectors) for exact setups. Run matching fixtures on Mac and phone. Log the equivalent touch path or the missing action.

### Stage 7 desktop-to-phone audit

The desktop reference is the current Mac checkout based on `70dda32`, including the command handlers and their tests. Phone status describes the product path. The evidence column distinguishes simulator runs from engine-only coverage and remaining checks. All phone tests named below are in [PhoneTests.swift](../ios/Tests/PhoneTests.swift). [phone.py](../ios/phone.py) checks the separate standalone fixtures after the UI tests. [services.py](../ios/services.py) checks the owner and project replicas and the isolated Linux authority.

| Vectors | Mac reference | Phone path and status | Evidence and gaps |
| --- | --- | --- | --- |
| CAP-01, CAP-03 | [Contextual capture](../desktop/src/organization.rs) and [Quick Entry](../desktop/src/capture.rs) | **Working capture paths.** Quick Entry starts unfiled in a private or owner library. It accepts an area and an area-less project, and displays an inherited area as read-only. New task from Reminders opens the native date picker. | `testWork`, `testCaptureDestinationsAndReminderPicker` and `testProject` cover context, both selection orders, draft recovery, the picker and the restricted grant. |
| CAP-02, CAP-04–06 | [Capture recovery](../desktop/src/capture.rs) and [interactive checks](../core/tests/interactive.rs) | **Partial.** Draft checkpoint, identical prepared retry, cancel and explicit refile after closure. | `testRecovery` passed a held writer lock, restart, post-commit checkpoint, closure from a separate connection and cancel. The full reminder-and-assignee draft and interruption matrix for both grants is unverified in Rune. |
| VIEW-01, FIND-01 | [Mac view state](../desktop/src/controls.rs) and [search controller](../desktop/src/search.rs) | **Partial.** Tab-local projects, lists, search text, filters, selection and scroll positions. Shared area focus changes queries. Tasks, projects and notes open by ID and Back returns to the originating path. | `testWork`, `testScrolling` and `testRecovery` passed query, project, row and invalid-destination cases. Verify search cancellation across all result kinds. |
| VIEW-02, TIME-01 | [Reminders](../desktop/src/reminders.rs) and [timeline](../desktop/src/views/reminders/timeline.rs) | **Partial.** Next deduplicates surfaced reminders. Library shows upcoming by day. Timed delivery is standalone. | `testColdOpen` checks simulator delivery and acknowledgement. Verify exact simultaneous membership, selection order and date-boundary counts. |
| VIEW-03, ORG-01–02 | [Mac organization](../desktop/src/organization.rs) and [ordering](../desktop/src/reorder.rs) | **Partial.** Grouped tasks, project area, closure and reopen, completed timeline and saved task sort. | `testOrganizationAndSelection` exercises these touch paths and independent SQLite. Verify project-level sorting, project history navigation and additional focus combinations. |
| VIEW-04, TASK-01–03 | [Inspector](../desktop/src/views.rs), [task actions](../desktop/src/task_actions.rs) and [editing races](../core/tests/parity/editing.rs) | **Partial.** Rename, Next, filtered status views, checked slots and completion undo. Stale title editor can show both versions. | `testOfflineLibrary` covers rename and search. `testOrganizationAndSelection` checks retained checkmarks. Verify repeating title conflicts and status-specific offers after restart. |
| PEOPLE-01 | [Management](../desktop/src/manage.rs) and [inheritance tests](../core/tests/management.rs) | **Partial.** Area and project defaults, individual assignment, explicit Unassigned and inheritance. | `testConnectedProduct` changes an individual assignee. Exercise precedence, historical, renamed and restricted participants on the phone. |
| NOTE-MAC, NOTE-THREAD, NOTE-01 | [Mac journal](../desktop/src/journal.rs) and [Notes views](../desktop/src/views/notes.rs) | **Partial.** Three subject types, per-thread drafts, chronological messages, full reader, siblings, linked task and copy. | `testOfflineLibrary`, `testWork` and `testAttentionAndNoteConflict` cover portions of this path. Verify linked context for completed and dropped tasks and repeated entry while a previous submission is unconfirmed. |
| NOTE-FILE | [Mac capture mode and filing](../desktop/src/capture.rs) | **Partial.** Switch Quick entry between task and note and file the note in a project or area. Project and independent conversations support replies. | `testWork` checks direct project and independent filing. Verify project checklist export and a recovered Quick entry note. |
| NOTE-SELECTION, NOTE-ORDER, NOTE-BROWSE, COPY-MAC | [Conversation grouping](../desktop/src/views/notes/conversations.rs), [bulk selection](../desktop/src/bulk.rs) and [copy](../desktop/src/copy.rs) | **Partial.** Sort full conversations before filtering. Select conversations and copy matching messages or full conversations. The task selection menu offers copy in visible order. | `testAttentionAndNoteConflict` checked the exact filtered clipboard payload. Range selection, title-only matches and more copy formats remain unverified or missing. |
| NOTE-JUMP, NOTE-02 | [History measurements](../desktop/src/views/notes.rs) and [note draft tests](../core/tests/parity/editing.rs) | **Partial.** Jump appears on overflow. Older messages retain their original order. Stale correction keeps the draft alongside the current text. | `testAttentionAndNoteConflict` drives the correction from a separate writer. Check overflow independently in both the task thread and Notes. |
| NOTE-CONVERT | [Conversion controller](../desktop/src/journal.rs) | **Partial.** Convert a task or an independent conversation and undo the resulting conversion. | `testConnectedProduct` covers history and undo in the standalone store. Restart with an outstanding undo and verify reminder and draft edges. |
| FEED-01–02, PEOPLE-02 | [Activity](../desktop/src/views/activity.rs), [inline review](../desktop/src/views/notes.rs) and [mentions](../desktop/src/views/mentions.rs) | **Partial.** Activity, task history and older pages. Unseen grouped by task. Individual acknowledgement and explicit acknowledgement of displayed notes. Search and Notes can find mentions. | `testAttentionAndNoteConflict` checks the middle event across restart. Verify a new arrival during sync, pagination, and the dedicated agent mention workflow. |
| REVIEW-01–02, AGE-01 | [Mac Review](../desktop/src/review.rs) and [inactivity](../core/tests/inactivity.rs) | **Partial.** Accessible candidate selection, show others, shuffle, Keep, Send to Next, Drop and typed return or undo. | `testAttentionAndNoteConflict` checks resuming a saved pick. Test the full protected and stale candidate matrix. Inactivity timing is covered by core tests. |
| TIME-02–03, FEEDBACK-01–02 | [Reminder actions](../desktop/src/reminders.rs) and [task feedback](../desktop/src/task_actions.rs) | **Partial.** Dismiss a surfaced reminder, optionally set Next, reschedule or review a stale edit. Undo shares the Mac's disposition inverse. Task details, linked notes and Activity read the shared automation summary. | `testConnectedProduct` restores a reminder after shelving. `testBatchRollbackAndStaleReminders` verifies stale replacement and a cancelled stale clear. Stale Undo and reminder conflicts on both grants, cleanup explanations and physical alert cancellation still need coverage. |
| LIST-01–02, EDIT-01 | [Mac reorder](../desktop/src/reorder.rs) and [batch](../desktop/src/bulk.rs) | **Partial.** Move a selection before or after a visible anchor. File, assign, complete or shelve a disjoint selection through shared batch commands. | `testOrganizationAndSelection` covers disjoint reorder and relaunch. `testBatchRollbackAndStaleReminders` verifies a final-write failure and rollback through the selection UI, followed by an identical retry. Full mixed edit replay remains covered by the core case. |
| DELETE-01–03 | [Mac cleanup policy](../desktop/src/preferences.rs) and [deletion](../core/tests/deletion.rs) | **Partial.** Restore, permanent-delete confirmation and previewed retention changes in the standalone store. | `testConnectedProduct` covers cancellation. `testOrganizationAndSelection` proved stale refusal and a fresh confirmation. Phone coverage for retention expiry with both linked and standalone notes remains open. |
| SYNC-01–04, ACCESS-01 | [Mac sync](../desktop/src/sync.rs) and [pairing tests](../desktop/src/tests/pairing.rs) | **Partial.** QR approval, whole-grant pull, queue counts, stop and retry, offered title resolution and private-store fallback. | The owner denial and uncertainty fixtures prove durable outcome counts and failed sync status across relaunch. The restricted-project fixture covers retry and revocation. The stopped-sync matrix and other conflict actions remain open. |
| MAC-01, LIST-MAC, MAC-APPEARANCE | [Mac views](../desktop/src/views.rs), [reorder](../desktop/src/reorder.rs) and [appearance](../desktop/src/appearance.rs) | **Intentionally desktop-only.** Track the underlying completion and ordering behaviors above. iOS follows system appearance. | Phone touch, large text and Reduce Motion still need hardware checks. |
| MCP-01–04, ACCESS-02, ADMIN-01, R32 | [Mac device settings](../desktop/src/views/pairing.rs), [access controls](../server/README.md) and [alert plan](ARCHITECTURE.md#remote-activity-alerts-r32) | **Intentionally desktop or authority-only for Stage 7.** Phone administration, multiple joined libraries, authority transfer and remote activity delivery stay outside this gate. | Keep these distinctions visible when evaluating release readiness. |

| Group | Checks |
| --- | --- |
| First slice | E2–E5 through native controls. Verify thumb reach, focus, autocorrection, multiline input, keyboard insets, interactive Back, cancellation and relaunch. |
| Lists and organization | TASK-02, VIEW-02–04, ORG-01–02, LIST-01–02. Preserve checked slots, duplicate reminder identity, grouping and scope. Use touch alternatives for hover and drag. |
| Reading and attention | NOTE-01–02, FIND-01, PEOPLE-01–02, FEED-01. Test long notes, Copy, explicit Edit, sibling and parent navigation, search return and authorship. |
| Review and controls | FEEDBACK-01–02, AGE-01, REVIEW-01–02, DELETE-01–03. Test accessible Undo, deadlines, stale previews, cancel and explicit confirmation. |
| Deferred administration | ACCESS-02 and ADMIN-01 remain gaps while phone administration and transfer are deferred. MAC-01 hover is Mac-specific. Check row stability and Reduce Motion independently. |
| Native quality | Small and large phones, VoiceOver order and action labels, largest supported text, Reduce Motion, light and dark, long lists and repeated tab switches. Record cold open, input-to-save, first search result, memory and scrolling stalls against the same fixture and build type. |

For each run record revision, build flags, toolchain, OS, simulator or device, library role, fixture, steps, expected result, actual result, independent read and evidence link. Redact secrets and personal records. Label unrun, blocked, failed and passed cases separately. Record the first repeatable build commands in the [roadmap](ROADMAP.md#phase-3--native-ios) and host evidence in [client parity](CLIENT_PARITY.md#recording-parity).
