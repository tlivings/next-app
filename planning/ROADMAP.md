# Next roadmap

[Installation and use](../README.md) · [Contributor guide](../CONTRIBUTING.md) · [iPhone evidence](IOS_VERIFICATION.md#stage-9-signed-preview)

The [Mac app](../desktop/README.md), [iPhone preview](../ios/README.md), [Linux services](../server/linux/README.md) and [MCP server](../server/README.md) build from source. The numbered phases below are engineering records. They describe checks on specific builds and devices.

## First release priorities

| Work | Current position | Completion check |
| --- | --- | --- |
| Public source release | The [repository](https://github.com/tlivings/next-app) and [setup site](https://tlivings.github.io/next-app/) are public. | Verify installation instructions, dependency checks and a release upgrade on each supported host. |
| [Backup, export and restore](ARCHITECTURE.md#backup-and-recovery-r25) | Open. The Linux upgrade and handoff procedures protect a specific operation. General recovery remains unverified. | Restore in isolation on a clean host. Verify tasks, notes, relationships, credentials, pending work and the single active authority. |

## Implementation record

| Area | Evidence |
| --- | --- |
| [Mac and Linux sync](#phase-2--identity-pairing-and-sync) | Isolated trials covered offline edits, revocation, reconciliation and Linux upgrade recovery. |
| [Agent invitations](#agent-onboarding) and [assignment notifications](#assignment-driven-agent-activation) | A scoped MCP client can be approved, attributed and revoked. An opted-in Codex listener asks before starting work. |
| [Notes](NOTES_PLAN.md) | Mac and iPhone support task, project and independent conversations. Keep platform-specific checks separate. |
| [Command contracts](PROJECTION_PLAN.md#phase-e-coverage) and [performance](PERFORMANCE_PLAN.md) | Phases A–E have focused local evidence. |
| [iPhone](#phase-3--native-ios) | A signed preview has run on hardware. See the [parity audit](IOS_VERIFICATION.md#stage-7-desktop-to-phone-audit) for remaining coverage. |

## Phase 0 · Rune desktop

Build and use the [Mac app](../README.md#run-on-macos) with local SQLite. For each change, verify the Rust command, committed effects and independent projection before checking the native interaction.

### Desktop evidence

The [desktop guide](../desktop/README.md) covers current controls. Run checks from the repository root. Use isolated libraries for smoke tests.

| Command | Evidence |
| --- | --- |
| `(cd core && cargo test --locked)` | [Capture](../core/tests/capture.rs) tests access, rollback, immutable replay and order. [Edits](../core/tests/edit.rs) test promotion and removal, completion with and without results, rollback, stale requests, title conflicts, search and separate ordering after restart. [Notes](../core/tests/notes.rs) cover concurrent writers, retry, rollback, denial, search and late appends. Tests also cover correction races, historical attribution, atomic put-back, owner-only review and out-of-order acknowledgments. [Organization tests](../core/tests/organization.rs) cover counts, inheritance, stale moves, replay loss of project read access and replay of area changes. |
| `(cd desktop && cargo test --locked)` | [Rune runtime](../desktop/src/tests.rs) drives both windows against temporary SQLite. Checks include retry after storage failure, cancellation, All selection, Next, Completed after reopening, concurrent rename resolution, the header drag request, task inspection, drag and drop, Escape cancellation and keyboard movement. Note checks cover linked and standalone drafts, automatic attribution, text search, reopening Completed and count placement at four widths. Additional cases exercise explicit replacement after conflict, saving progress during a concurrent rename, editing notes after completion and arrival of a new change during review. Organization checks create areas and projects, compare toolbar and Command-N project captures with unfiled Quick entry after reopening, check Next and Reminders defaults with location filters, regroup Next and move tasks through the inspector. Simulated pointer moves exercise immediate task and project drags and nonadjacent selections. View checks cover scoped counts, sidebar area selection, automatic drop targets during drag, selection across sidebar collapse, the inspector Next switch, retained checked rows, creation dates and Today in Completed. Project checks verify independent completion, area filtering and access to linked notes after restart. |
| `sh desktop/sort-smoke.sh` | [Ordering script](../desktop/sort-smoke.sh) renders the desktop and compact menus, drags a task, a sidebar project and a nonadjacent selection, then reopens the isolated library and checks SQLite ranks and the fixed Completed toolbar. [Owner sync tests](../core/src/owner_cases.rs) cover offline order, failed admission and recovery. |
| `sh desktop/smoke.sh` | [Script](../desktop/smoke.sh) exercises virtual shortcuts, Return, Command-Return and Escape. It also saves a linked note and standalone note, then exercises review and both note editors in a separate library. A separate core process reads the database after exit. The [organization fixture](../core/examples/organization.rs) exercises project sections, area selection, the creation form and move choices. Task window checks include the macOS window controls and fail on overlap. Light and dark CPU-rendered screenshots and element trees are written under the reported target directory. |
| `sh desktop/manage-smoke.sh` | [Management script](../desktop/manage-smoke.sh) checks inherited assignment and scoped agent discovery, bulk actions, retention switch, preview and deadlines, and Completed grouping. |
| `sh desktop/activity-smoke.sh` | [Activity script](../desktop/activity-smoke.sh) checks grouped agent updates, inspector, historical search, compact dark feed and explicit acknowledgement in an isolated library. |
| `sh desktop/search-smoke.sh` | [Script](../desktop/search-smoke.sh) checks the project agent, grouped results, compact dark notes, Completed, view search and both sidebar sections. [Runtime tests](../desktop/src/tests.rs) cover area overrides, preview, paging, selection restoration, opening records and external changes. Native Mac checks used an isolated app and sample library for the shortcut, preview, Escape, Return and a local search expanded to Completed. |
| `sh desktop/rediscover-smoke.sh` | [Script](../desktop/rediscover-smoke.sh) checks an agent note, five-task Review, Send to Next, Return, Keep, Drop and Undo across launches in an isolated library. [Core tests](../core/tests/rediscover.rs) check conditional reversal, retries and bounded sampling. Native keyboard feel and accessibility still need review. |
| `sh desktop/selection-smoke.sh` | [Script](../desktop/selection-smoke.sh) renders single and multiple selection, the compact inspector, note selection and the deletion preview. It verifies completed rows in SQLite. [Rune tests](../desktop/src/tests.rs) check reversible ranges, keyboard scrolling, text focus, inspector geometry, contextual actions, filter and area changes, duplicate reminders and stale batch recovery. [Batch tests](../core/tests/deletion.rs) cover stale scope rollback and retry. [Schema tests](../core/tests/schema.rs) check bootstrap and refusal of unsupported files. |
| `sh desktop/attention-smoke.sh` | [Script](../desktop/attention-smoke.sh) checks the compact reminder row, task menu, promotion and saved intervals. An [aged library](../core/examples/attention.rs) checks automatic movement, protection by a reminder and retention after a rename across restarts. |
| `sh desktop/retention-smoke.sh` | [Script](../desktop/retention-smoke.sh) reopens Dropped across processes, clears one X to return to All tasks and promotes another row with its arrow. Checks the element trees and SQLite membership and saves light and dark renders. |
| `sh desktop/package.sh` | Builds and verifies an ad hoc signed macOS release bundle. |

Still open on the actual desktop are shortcut delivery from another app and focus return, physical dragging, IME, menus, accessibility, large lists and native checks for edits, the inspector, notes, review, areas, projects and task moves. The script simulates a shortcut and the runtime verifies a drag request. Neither proves OS event delivery. Attachments and backup remain open. See the separate MCP and sync trials below.

Check notification permission, banner delivery, clicks, withdrawal and daylight-saving changes on a Mac.

## Phase 1 · Headless execution, MCP and portable distribution

The [MCP server](../server/README.md) supports stdio and Streamable HTTP. The [Linux guide](../server/linux/README.md) covers installation, upgrades and rollback. Keep the headless build independent of Rune and test access changes on both transports.

### Agent onboarding

**Implemented.** [Rune clipboard checks](../desktop/src/tests/pairing.rs) cover the secret-free connectivity prompt, the guided invitation and **Copy invitation data only** for [existing clients](../server/accept.py). The agent performs the network check and configures its own client.

1. Before issuing the five-minute secret, offer a connectivity check from the agent’s environment using only the endpoint. Recommend [Tailscale](../server/linux/README.md#invitation-gateway) for remote access. Use the configured host and route. Explain when localhost requires a local client or tunnel. Never assume network membership or suggest opening a public port.
2. Ask the agent to redeem the invitation once, store the bearer token securely outside chat and source control, return only the verification code and wait for [owner approval](../server/README.md#invite-an-agent). Show the intended handle, scope and permission to the owner.
3. After approval, configure persistent Streamable HTTP access named `gtd` with bearer authentication. Discover tools, check `get_access` and list authorized tasks without writing. Report any manual setup needed.

Test a fresh agent against an isolated library. Check an unreachable host, expiry, refusal and a successful restart. Verify the granted scope and unchanged tasks independently.

### Assignment-driven agent activation

**Verified locally for Codex.** The [Mac listener](../desktop/src/codex.rs) starts from Settings and resumes after launch. [Isolated tests](../desktop/src/codex/tests.rs) use a mock Codex socket and paired authority. The earlier [standalone trial](../server/README.md#codex-desktop-notifications) produced one unread question in Codex Recents with no tool calls or task changes. Native delivery to live Codex and project sidebar placement remain unverified. [Owner alerts](#remote-activity-notifications) remain independent.

1. The authority emits `task.assigned` for individual owner captures and reassignments to a [stable identity](ARCHITECTURE.md#assignment-contract-r11). Projects, areas and multi-selection accept only people. Agent actions cannot trigger another question.
2. Codex conversations have a separate default-off switch under Agents. The listener requires explicit opt-in confirmation, saves stream progress, checks current eligibility, deduplicates events and stops on uncertain delivery. [Tests](../server/codex/wake.test.mjs) exercise missing consent, rolling limits and interruption. Settings can disable all assignment events.
3. Wait for the owner's affirmative reply before work.

In isolation, assign an existing task and create one already assigned. Confirm one visible question per assignment even after disconnect, retry and restart. Check that silence, refusal and revocation leave tasks unchanged and start no further turns.

## Phase 2 · Identity, pairing and sync

### Sync phases

**Available today.** Pair devices over a private network such as Tailscale. A standalone Mac can [move its library to Linux](../server/linux/README.md#move-an-existing-library-to-linux). One main device orders changes. Offline clients keep pending edits locally.

**Planned sync work.** Owner-directed switching between synchronized whole-library devices still needs a two-way transfer trial. Verify a single active authority after interruption and confirm the former authority rejoins. The optional iCloud path is a later sync goal. Neither is a current installation option.

Use the [pairing guide](../sync/README.md) to test a project grant separately from whole-library access. Check offline edits across a restart, lost replies, revocation and an interrupted [main device transfer](ARCHITECTURE.md#authority-transfer).

### 2C · Deterministic sync simulation

Exercise [outbox](../core/tests/outbox.rs) and [sync](../core/tests/sync.rs) with isolated replicas before pairing real devices. Check [failure cases](ARCHITECTURE.md#deterministic-sync-simulation) at each durable step. After faults stop, compare visible records and unresolved work.

### Live project trial

A transfer trial verified that Linux could become the main device and the Mac could rejoin as an owner replica. All 25 replicated tables matched. The new project-scoped Linux MCP service read the Mac agent’s progress note exactly once with attribution intact.

### Remote activity notifications

[Mac and APNs alerts](ARCHITECTURE.md#remote-activity-alerts-r32) have per-device settings. Isolated tests cover registration, refusal, restart, revocation, mention boundaries and due times. The manual sandbox probe reached a physical phone. Check automatic OS delivery, interruption and handoff independently.

## Phase 2.5 · Shared client foundation

The foundation checks establish that a headless Rust client can use the [application contract](../core/src/application.rs) and [parity guide](CLIENT_PARITY.md) without importing Rune or consulting desktop code. Keep native input, navigation, rendering and lifecycle callbacks in each host.

| Task | Evidence to collect |
| --- | --- |
| 2.5.1 · Whole-library rename conflicts | **Verified locally.** [Isolated owner and project replicas](../core/src/owner_cases.rs) expose both titles after restart, reject stale choices and converge after either resolution. [Rune Settings](../desktop/src/tests/pairing.rs) edits and saves a whole-library draft. |
| 2.5.2 · Client commands and outcomes | **Verified locally.** [Interactive](../core/src/interactive.rs) routes owner writes on standalone, main and both replica scopes. [Headless tests](../core/tests/interactive.rs) cover local admission, refusal, rollback, lost replies, restart and confirmation after catch-up. |
| 2.5.3 · Capture and draft recovery | **Verified locally.** [Shared Rust](../core/src/capture_draft.rs) selects defaults and preserves a device-local draft. [Headless retries](../core/tests/interactive.rs) produce one task across interruption and offline admission. [Rune restart checks](../desktop/src/tests.rs) cover destination, assignment, reminder, save and cancel. |
| 2.5.4 · Task views and actions | **Verified locally.** [Shared views](../core/src/task_view.rs) project scoped rows, counts, ordering, filters and eligible actions. [Headless tests](../core/tests/task_view.rs) and [Rune](../desktop/src/tests.rs) use one fixture. [Replica checks](../core/tests/interactive.rs) compare offline and caught-up views. |
| 2.5.5 · Executable parity cases | **Verified locally.** [Headless cases](CLIENT_PARITY.md#run-the-headless-cases) drive capture, interruption, listing, rename, offline restart, lost replies and both conflict choices. Fresh reads verify local results and convergence under both grant types. |
| 2.5.6 · Bounded sync and health | **Verified locally.** [Shared Rust](../core/src/pass.rs) advances one exchange at a time and classifies sync health. [SYNC-03](CLIENT_PARITY.md#sync-a-paired-copy) covers late saves and restart after acceptance without resending under both grants. The [desktop worker test](../desktop/src/tests/pairing.rs) stops before confirmation. |
| 2.5.7 · Editing workflows | **Verified locally.** [Shared drafts](../core/src/edit_draft.rs) prepare retries and preserve conflict details for titles, notes and reminders. [Two-writer cases](../core/tests/parity/editing.rs) and [Rune controls](../desktop/src/tests.rs) verify review before replacement and protection against stale clears. |
| 2.5.8 · Transactional decisions | **Verified locally.** [Pure edit decisions](../core/src/edit_effects.rs) drive SQLite writes and project previews. [Rollback and replay](CLIENT_PARITY.md#verify-transactional-edits) cover mixed writes, changed intent and later edits. [Replica checks](../core/tests/interactive.rs) verify activity times under both grants. |

All eight foundation tasks have local evidence. The [original 23 headless cases](CLIENT_PARITY.md#run-the-headless-cases) establish the baseline for the first iOS slice. Native interactions and device lifecycle checks remain in Phase 3.

## Phase 3 · Native iOS

Follow the [engine-first plan](IOS_PLAN.md), [source inventory](IOS_INVENTORY.md), [runtime design](IOS_ARCHITECTURE.md) and [verification matrix](IOS_VERIFICATION.md). Use the [client parity guide](CLIENT_PARITY.md) for shared behaviors and mark native evidence separately.

The [iPhone guide](../ios/README.md) covers setup and everyday use. The historical results below separate simulator checks from device evidence.

**Stage 1 · Simulator evidence.** [Six process launches](IOS_VERIFICATION.md#stage-1-simulator-result) verified standalone capture, migration rollback, durable retry, stale destination refusal, rename, search and independent SQLite reads. Run `python3 ios/check.py SIMULATOR_UDID` with the simulator target installed. Device compilation succeeded for the core library. See Stage 9 for hardware results.

**Stage 2 · Simulator evidence.** [Engine mechanics](IOS_VERIFICATION.md#stage-2-simulator-result) passed under both in-process grants. Run `python3 ios/check.py --suite SIMULATOR_UDID` for the core tests and all three stages.

**Stage 3 · Simulator evidence.** [Platform trials](IOS_VERIFICATION.md#stage-3-simulator-result) exercise recovery, Keychain identity, notification scheduling and a cold tap. Run `python3 ios/check.py --platform-only SIMULATOR_UDID` and `python3 -B ios/permissions.py SIMULATOR_UDID` separately.

**Stage 4 · Simulator evidence.** [Project and owner pairing](IOS_VERIFICATION.md#stage-4-simulator-result) use an isolated Linux authority. A Mac replica displays the authority’s QR and approves the iPhone. Run `python3 -B ios/replication.py SIMULATOR_UDID` separately. Later stages cover product screens, notification scheduling and signed storage checks.

**Stage 5 · Simulator evidence.** The [native Rune trial](IOS_VERIFICATION.md#stage-5-simulator-result) compares standalone launch and UIKit embedding on the same list and editor. Run `python3 -B ios/rune_trial.py SIMULATOR_UDID`. Keep the UIKit scene for platform services. Touch-driven engine operations start in Stage 6.

**Stage 6 · Simulator evidence.** The [first product slice](IOS_VERIFICATION.md#stage-6-simulator-result) runs Next, All tasks, area and project capture, detail, Notes and local Search against a standalone library. Run `python3 -B ios/phone.py SIMULATOR_UDID --test` for disposable touch tests and independent database checks.

**Stage 7 · Simulator evidence.** The [connected product](IOS_VERIFICATION.md#stage-7-simulator-result) pairs through a Mac replica, pulls from all four tabs, switches back to the standalone store and reconciles local alerts. The [parity recheck](IOS_VERIFICATION.md#functional-parity-recheck) covers tab restoration, Notes conflict recovery, event-level review and paired recovery with disposable data. The [parity audit](IOS_VERIFICATION.md#stage-7-desktop-to-phone-audit) tracks the remaining interaction and role checks. Track camera access and replica alert ownership separately.

**Stage 8 · Simulator evidence.** [Visual polish and the matched performance fixture](IOS_VERIFICATION.md#stage-8-simulator-result) cover the redesigned Library, task controls and Settings, plus scrolling, search and typing. Use `--visual` for appearance and navigation and `--performance` for the disposable long-list benchmark.

**Stage 9 · Signed preview.** [Device checks](IOS_VERIFICATION.md#physical-results) cover installation, offline task and note capture, search after relaunch and an in-place update. [Install a preview](../ios/README.md). These checks do not establish reliable background delivery or full device parity.

Track installation, offline behavior, paired sync and notification delivery independently.
