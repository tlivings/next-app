# Command → projection → offers

**Phases A–E complete for current hosts with focused local checks. Use the [Phase E coverage](#phase-e-coverage) and [client guide](CLIENT_PARITY.md#owner-commands) for new work.** See [R21](ARCHITECTURE.md#commands-and-projections-r21) for the current contract.

## Phase 0 · Target contract

**Command → projection → offers** is the public interaction loop. Start with an authorized read, including a collection or workspace when there is no individual record yet. Choose an offer, supply the missing inputs and submit the command. The result tells the caller what happened and how to obtain the next authorized state. A projection can also change without a local command.

### Keep the contract small

Use concrete projections like [TaskProjection](../core/src/offers.rs). A task carries its disposition and typed offers, a conflict carries the current facts and recovery offers, and an empty collection can offer creation. Use ordinary queries for ordinary reads. Offer contextual reads when discovery matters, such as a deletion preview or an authorized destination.

[Outcome](../core/src/interactive.rs) implements the application boundary. Task writes can include the next projection. Other clients can refresh the affected scope.

```text
Outcome<P> = { operation_id, admission, projection: optional P, changes }
```

- **Admission** uses [existing outcomes](../core/src/interactive.rs). Preserve [write evidence](../core/src/task_write.rs) and later command status separately. A refusal can carry a typed conflict projection. Operational errors and uncertain delivery stay distinct from business refusals.
- **Projection** answers what the caller can see and do now. Include a small updated detail for creation or edits when useful. An append can return the new note and identify its parent. Deletion, batches and maintenance usually need only affected records. The caller owns navigation.
- **Changes** identifies authorized affected or removed records and coarse settings or access changes. Refresh active views and coalesce repeated work. Fall back to a scoped snapshot when uncertain. Reuse [affected records](../core/src/authority.rs) where appropriate. Keep filters and pagination in the host. Avoid a dependency graph of cached queries.
- **No-op** means no domain change. Preserve any required receipt without inventing activity, revisions, notifications or refresh work. An accepted unchanged result can still return current state.

### Rules for every phase

1. One domain owner decides each business rule. Offers and execution share eligibility. Validate supplied input and observed preconditions separately. An offer grants no authority. Recheck access, scope and current facts at execution.
2. Keep **domain state** such as tasks and notes in the shared core. Keep **workflow state** such as pending operations, conflicting drafts and enrollment in shared logic where needed. Keep **presentation state** such as selection, focus and overlays in the host.
3. Load facts under the existing consistency boundary. A pure decision may mutate owned values. Use domain-specific effects for persistence, activity and durable follow-up. Keep SQL constraints, atomic checks and efficient set operations in the executor. Host effects such as scrolling and copying have separate lifetimes.
4. Use stable identity for durable intent. Preserve atomic local admission and independent resolution of queued batch items. Keep existing one-use claims, transfer proofs and restart protocols. Never infer delivery from scheduling.
5. Derive offers from the state the user is acting on, including applicable pending work and conflicts. Distinguish the local preview from confirmed state. Never infer acceptance from a visible row. Recompute time-sensitive actions using supplied time.
6. Queries cause no domain writes. Read related facts in one authorized snapshot. A later projection can be newer than the receipt. Keep their evidence separate. A failed refresh retries the read alone. Discard late replies after access or context changes.
7. Keep existing command names, actor bindings, queued payloads and receipt semantics. Add adapter fields incrementally. Unknown actions stay unavailable and unknown outcomes stay unresolved. Follow [release compatibility](ARCHITECTURE.md#compatibility-across-releases).
8. Leave code alone when it already satisfies the rule. Prefer ordinary Rust functions, enums and module boundaries. No universal projection envelope, mandatory continuation, global reducer or effect framework is required.

### Worked examples

**Rename.** A [rename offer](../core/src/offers.rs) binds task T and the observed title “Draft”. Supply “Send draft” and operation A. A different note revision leaves this comparison valid. Return the accepted receipt, updated task with a new rename offer when useful, and T as changed. If the title already matches, return success without changing it again.

**Offline conflict.** Show the local title as pending. Preserve the proposed title if the authority reports “Revise draft”. Offer supported keep or replace choices. A reviewed replacement is a new intent. If A’s reply was lost, use [owner status](../core/src/store.rs) when authorized. MCP must use its own scoped access. Report uncertainty where lookup is unavailable. Only retry an idempotent operation with its original ID and exact payload.

**Deletion.** Bind confirmation to the task and linked note revisions. A changed note requires a fresh preview. An offline deletion can remain visible pending confirmation. On removal report the affected records and let each host choose its next view. Revocation clears inaccessible state and offers. Neither errors nor change reports may reveal hidden data.

**Implementation order.** Phase A shares decisions. B composes lightweight outcomes and C completes the command → projection → offers loop. D consumes the loop through feature updates and E retires duplicate paths.

## Delivery order

Finish one pattern across current supported workflows before beginning the next pattern. Within a phase, migrate one subsystem at a time from its decision owner through affected callers. Keep each change independently usable. For each coverage row below, record the affected paths and one result or a justified exception before closing the phase. Existing implementations that already meet the rule count. Future product features inherit completed phases when built.

| Phase | Application-wide result | What remains in place during migration |
| --- | --- | --- |
| A · Functional core | Authoritative decisions and explicit effects | Existing entry points, projections and UI |
| B · CQRS | Clear read and write paths, outcomes and affected reads | Existing offers and refresh fallbacks |
| C · Hypermedia | Complete discovery, submission and recovery loop | Existing host event handling |
| D · Elm / Redux | Deterministic feature updates and explicit host effects | Platform-specific presentation and lifecycle |
| E · Enforcement | Narrow boundaries and retired duplicates | Supported compatibility paths |

### A · Functional core

- [x] **A1 · Map decision ownership and share offer eligibility.** [Edit eligibility](../core/src/edit.rs) drives [task offers](../core/src/offers.rs), scoped agent permission and execution. Desktop and MCP submit the displayed title comparison. [SQLite](../core/src/edit.rs) and [project previews](../core/src/sync.rs) use the same decision. Whole-library previews use the SQLite executor. Task view and stale rename checks passed.
- [x] **A2 · Everyday work.** [Drop history](../core/src/edit_effects.rs) and [deletion preconditions](../core/src/deletion.rs) now agree between authority and replica. [Review](../core/src/rediscover.rs) decides the effect before recording the receipt and selects a window from supplied draws. Existing capture, ordering, filing, assignment and note owners are listed below. Task, organization, management, attention, deletion, retention and Review cases passed.
- [x] **A3 · Time and external effects.** [Native observations](../core/src/reminders.rs) decide which withdrawals are evidenced before applying SQL. [Retention](../core/src/retention.rs) selects the reviewed scope and [inactivity](../core/src/inactivity.rs) decides policy changes separately from persistence. Supplied-time, no-op, stale preview, restart and simulated delivery checks passed.
- [x] **A4 · Privileged and interrupted work.** [Approval](../core/src/invitations.rs), [effective access](../core/src/agents.rs), [pairing](../sync/src/pair.rs), [conflict resolution](../core/src/conflicts.rs) and [handoff](../core/src/transfer.rs) separate decisions from execution. Atomic claim, permission checks and signed checkpoints remain enforced at their storage boundaries. Local refusal, restart, access and handoff cases passed.

**Phase A coverage.** Decisions operate on supplied facts. The adapter loads those facts and executes effects. Keep set operations, compare-and-set updates, uniqueness checks and transaction ordering at the storage boundary.

| Workflow | Decision owner and evidence |
| --- | --- |
| Capture and workspace | [CaptureDefaults and CaptureDraft](../core/src/capture_draft.rs) already bind context and retry identity. Interactive checks covered defaults, refusal, restart and a lost reply. |
| Tasks and selection | [TaskView](../core/src/task_view/actions.rs) derives selection actions from task actions. [Ordering](../core/src/order.rs) already plans visible slots. Checked mixed selection, offline reorder, rollback, dropped reminder restoration and desktop undo. |
| Projects, areas and people | [Location and management](../core/src/organization.rs) own filing and atomic comparisons. [Participants](../core/src/participants.rs) resolve assignment. Checks covered closed destinations, inherited assignment and a move out of scope. |
| Notes and activity | [Note decisions](../core/src/edit_effects.rs) already validate append and correction for both execution paths. [Activity](../core/src/activity.rs) keeps acknowledgment atomic. Checks covered unchanged corrections, scoped deletion and reads leaving attention unchanged. |
| Review and navigation | [Review](../core/src/rediscover.rs) resolves a command against the supplied window, including undo and return. Tested stale picks and restart in core and Rune. Search and focus stay host-owned until D. |
| Settings and maintenance | [Inactivity](../core/src/inactivity.rs) uses the same elapsed-time rule on selection and recheck. [Retention](../core/src/retention.rs) uses one preview for review and confirmation. Checked stale scope and supplied deadlines. |
| Reminders | [Delivery](../core/src/reminders.rs) uses observed IDs and requested withdrawals. Tested the exact due instant, unknown delivery and restart with simulated host evidence. |
| Agents | [Registry](../core/src/agents.rs) resolves identity, role and scope under the existing lock. Checked owner consent, whole-library refusal, concurrent MCP identities, usage attribution, pause and stale offer recovery. |
| Replication | [Conflict planning](../core/src/conflicts.rs) checks the confirmed title and operation identity before marking a dispute reviewed. Tested both grant scopes after restart. [Outbox](../core/src/outbox.rs) remains the retry owner. |
| Devices and authority | [Pairing](../sync/src/pair.rs) checks peer, library, scope and expiry before granting. [Transfer](../core/src/transfer.rs) shares source matching across preparation and release following. Checked local pairing, revocation and interruptions on both sides of release. |

**Limits.** Tests used isolated libraries, headless Rune and local loopback. No physical-device, live deployment or latency claims. Existing direct agent updates retain their established permissions. Scoped tools enforce the narrower agent offer policy.

### B · CQRS

- [x] **B1 · Separate reads.** [Registry::directory](../core/src/invitations.rs) filters by supplied time in a read transaction. Manage::List delegates. Successful management writes record expiry and remove old invitations. Claim and approval still enforce expiry independently. Checked [expiry and scope](../core/tests/agents.rs), inspected task snapshots, Review, deletion and retention previews. Registry initialization and agent usage accounting are host operations.
- [x] **B2 · Route commands.** Owner edits use [Interactive](../core/src/interactive.rs), including the sync CLI. The desktop agent CLI and MCP use AgentCommands bound to the session or requested project. TaskWrite rechecks scope in the transaction. Kept explicit owner administration, draft storage, per-device sorting and native effects outside replicated writes. Checked CLI project isolation and MCP offline replay.
- [x] **B3 · Compose outcomes.** [Outcome](../core/src/interactive.rs) carries admission, operation ID and authorized refresh hints. Optional follow-up reads preserve admission on failure. Individual task and note targets, unchanged edits and snapshot fallback share one transaction path with legacy receipts. [Interactive checks](../core/tests/interactive.rs) cover failed reads, no-op rename, pending work, replay and uncertainty.
- [x] **B4 · Integrate every caller.** [Desktop](../desktop/src/main.rs) consumes outcomes and retries reads through its background poll. The [iOS Rust trial](../core/examples/ios_engine.rs) composes a detail read after capture. [Agent CLI](../desktop/src/bin/agent.rs) retains authority output and reports pending saves. [MCP](../server/src/tools.rs) adds changes alongside existing fields. Checked headless desktop, client parity, CLI and all seven stdio cases. Compiled the iOS Rust example and sync binaries.

**Evidence.** Directory reads at and before expiry left the pending row intact. After an accepted rename a simulated read failure preserved its operation ID and revision. An independent read confirmed the title. Offline captures reported pending with the target ID on both replica scopes.

#### Phase B coverage

| Workflow | Boundary and evidence |
| --- | --- |
| Capture and workspace | [Capture](../core/src/capture_draft.rs) checkpoints locally before submitting the prepared command. Checked contextual capture, retry and draft recovery. |
| Tasks and selection | Single and batch outcomes retain operation order. Checked unchanged rename, atomic failure, bulk undo and a pending deletion. |
| Projects, areas and people | Organization writes request a snapshot. Checked offline area creation. Participant administration retains its explicit owner operation. |
| Notes and activity | Append identifies the task and note. Corrections and note deletions identify the note. Checked offline note replay and scoped mention acknowledgment. |
| Review, search and navigation | Review writes request a snapshot. Search and navigation stay independent. Checked Review undo after restart and external changes during editing. |
| Settings and maintenance | [Policy reads](../desktop/src/preferences.rs) share one snapshot. Preview and save are separate. Checked stale retention and policy-triggered maintenance. |
| Reminders | Scheduling uses owner task outcomes. Checked the reminder editor. Native delivery and observation remain explicit host operations. |
| Agents | Directory queries omit secrets from earlier actions. Checked expiry, invitation consent, CLI cross-project refusal and stale MCP rename. |
| Replication | Status and reconciliation remain separate from admission. Checked offline replay, uncertainty, and confirmation waiting for a projection. |
| Devices and authority | Pairing, revocation and transfer retain their existing privileged protocols and durable evidence. No transition or wire changes here. |

**Limits.** Affected IDs are refresh hints. Replays and queued operations can name their targets again. Broad operations request a scoped snapshot. The failed read was injected at the outcome boundary. No physical-device, live deployment or stress checks.

### C · Hypermedia

- [x] **C1 · Complete the reference exchange.** [AgentCommands](../core/src/interactive.rs) reads through the original scope after admission. [MCP](../server/src/tools.rs) returns a task with offers and a next read. The CLI adds offers, rename and assign. Verified fresh rename offers against independent reads on both. Desktop title drafts use the same comparison builder and retain their existing snapshot refresh.
- [x] **C2 · Cover action surfaces.** [Selection offers](../core/src/task_view/actions.rs) share bound targets, revisions, location and drop IDs. [Bulk controls](../desktop/src/views/bulk.rs) consume them. Added collection capture, task completion, delete previews, Review, organization, policy, agent and device operations. Checked exact selection membership, bulk undo, area removal, project closure, reminders, Review restart and invitation consent.
- [x] **C3 · Make recovery discoverable.** [Conflict offers](../core/src/conflicts.rs) bind the disputed operation and confirmed title. Desktop and sync CLI consume them. A missing or noneditable task has no replacement offer. Preserve explicit draft retry, cancellation, stale deletion and retention re-preview. Verified both replica scopes across restart and headless conflict, stale preview and selection recovery.
- [x] **C4 · Close the loop across hosts.** Shared Rust builders drive the headless client, desktop, agent CLI and MCP. The [MCP guide](../server/src/discovery.rs) covers bound arguments, inputs and safe reads. [Event hints](../server/src/events.rs) retain ID-only payloads. Checked seven stdio cases, concurrent gateway access and attribution, event visibility, CLI compatibility and client parity.

**Evidence.** The rename returned by MCP matched a separate scoped get_task including offers. Stale input provided a reread without reporting changes. A direct submission after access was paused exposed no task. Reader collections and rows had no write offers.

#### Phase C coverage

| Workflow | Implementation and focused evidence |
| --- | --- |
| Capture and workspace | [Collection capture](../core/src/offers.rs) binds the project even without rows. Owner Quick and contextual capture retain CaptureDefaults and the local draft. Checked empty project discovery and capture parity. |
| Tasks and selection | [TaskView](../core/src/task_view/actions.rs) supplies completion, restore, bulk edits, moves and area choices. Checked changed selection rejection, bulk assign, move, shelving, undo and stale deletion. |
| Projects, areas and people | Project closure checks open work, reopening binds the completion ID and area deletion binds reviewed members. Existing participant editing retains handle and owner access. Checked closure, direct and inherited area edits and defaults. |
| Notes and activity | Scoped append returns its task. Notes bind revision for deletion. Activity binds event or through-sequence. Search and mentions expose next reads separately. Checked scoped acknowledgment and activity search. |
| Review, search and navigation | [ReviewWindow](../core/src/rediscover.rs) binds decisions, return and undo to the displayed window. Checked restart and disappearing task menu. Navigation remains local. |
| Settings and maintenance | Policy save binds revision and confirmation retains the reviewed preview. Checked stale retention and policy recovery. Automatic maintenance remains a host job. |
| Reminders | Shared schedule, settle and completion offers drive desktop controls. Checked timeline editing and completion. Delivery and withdrawal remain host effects. |
| Agents | [Directory](../core/src/invitations.rs) binds project or entire-library consent, expiry and revocation revision. Checked claimed code, consent, paused writes and separate gateway identities. |
| Replication | Conflict offers retain operation identity and title preconditions. Checked restart in both scopes, desktop merge and pending MCP replay. Owner CLI adds command-status. |
| Devices and authority | [Devices](../sync/src/pair.rs) supplies approval, cancellation and peer removal from the owner projection. Verified compilation. Existing transfer and pairing proofs remain authoritative. |

**Limits.** Local isolated checks and headless Rune only. The iOS Rust trial and sync binaries compiled. No device pairing run, live event stream, deployment, physical-device test or performance measurement in this phase.

### D · Elm / Redux updates

- [x] **D1 · Establish the feature update shape.** Use model + message → updated model + requested effects. Separate domain effects from host effects such as clipboard, scrolling and focus. Carry request identity through replies. Use [search](../desktop/src/search.rs) as a starting point for nested presentation state.
- [x] **D2 · Migrate desktop features.** Reduce [Home](../desktop/src/main.rs) to feature composition. Move workspace, navigation, capture, task inspector, selection, notes, Review, settings and administration into focused updates. Preserve simultaneous drafts, picker nesting and focus restoration. Views render state and emit messages.
- [x] **D3 · Handle asynchronous work.** Route save replies, refresh failures, sync changes, timers, retries and lifecycle events through the owning feature. Ignore stale replies while preserving durable outcomes. Model mutually exclusive verification and revocation flows in [Preferences](../desktop/src/preferences.rs).
- [x] **D4 · Apply to other hosts.** Use shared transitions in [native iOS](IOS_PLAN.md) as its screens ship. Keep touch and lifecycle callbacks native. Use explicit transitions for stateful CLI, event and sync sessions. Stateless request handlers can stay direct.

**Exit.** Inspect one representative feature update with a late result. Exercise one real interaction per changed host where available. Record simulator and physical-device evidence separately.

#### Phase D coverage

| Workflow | Feature update and focused evidence |
| --- | --- |
| Capture and workspace | [Capture](../desktop/src/capture.rs) matches destination loads to the active picker. [Workspace](../desktop/src/workspace.rs) reconciles the snapshot and preserves the retry on a failed read. Quick capture and cancel/reopen passed. |
| Tasks and selection | [Navigation and inspector](../desktop/src/home.rs) derive the next list, refresh and rename draft. [Selection](../desktop/src/bulk.rs) handles range, toggle and single selection. Modified clicks, rename recovery and an external change with an open draft passed. |
| Projects, areas and people | Existing [management](../desktop/src/manage.rs) and [organization](../desktop/src/organization.rs) own dialog, picker and save transitions. Workspace refresh checks the reviewed location again. Project capture, regrouping and offline moves passed. |
| Notes and activity | [Journal](../desktop/src/journal.rs) matches a reply by operation, including a failed append. Verified obsolete replies, later typing and retry with the same write. |
| Review, search and navigation | [Search](../desktop/src/search.rs) emits a read and a presentation effect. A superseded or closed query emits neither. Checked rapid typing, dismissal, pagination and [Review](../desktop/src/review.rs) resume and undo. |
| Settings and maintenance | [Preferences](../desktop/src/preferences.rs) owns day entry, preview invalidation and access confirmation. Checked stale preview and the existing [sweep](../desktop/src/inactivity.rs) retry after editing. |
| Reminders | Workspace clock updates refresh the selection. [Reminder](../desktop/src/reminders.rs) editing and Quick Entry picker reset passed. The startup snapshot supplies the first clock. Replacing a redundant immediate tick fixed a race in the timeline check, which now drives the clock transition directly. |
| Agents | [Onboarding](../desktop/src/preferences.rs) has one verification or revocation at a time. A dismissed write can finish, but reopening requests a fresh directory and never copies the old ticket. Checked a late reply, invitation cancellation and reader reconnect. [MCP events](../server/src/events.rs) advance after delivery. The [local transport check](../server/linux/events_test.py) passed for HTTP, stdio, heartbeats, cancellation and revocation. |
| Replication | [Watch](../sync/src/worker.rs) owns retry and change hint fallback for CLI and desktop. Checked delay reset and fallback with supplied time. [Desktop sync](../desktop/src/sync.rs) publishes connection state and requests refreshed rows. Checked the active indicator and offline settings refresh. |
| Devices and authority | The sync panel handles device replies and clears completed join state. Existing pairing and transfer decisions remain in shared Rust. No fresh pairing or transfer trial. |

**Scope and limits.** Rune checks ran headlessly on isolated libraries. Simple widget state and text bindings stay local. Stateless CLI and MCP handlers remain direct. The [iOS shell](../ios/App.swift) guards lifecycle completions by request and retains native notification handling. Swift type-checked against the simulator SDK and the [Rust trial](../core/examples/ios_engine.rs) compiled. Shared capture, retry and rename cases passed. Native task screens remain future work. No simulator launch, physical device, deployed service or sustained sync run.

### E · Enforcement and cleanup

- [x] **E1 · Narrow boundaries.** Prefer Rust visibility, narrow capabilities, exhaustive matches and typed constructors. Prevent read handlers from receiving write access. Keep the domain independent of Rune and transport dependencies.
- [x] **E2 · Remove duplicates.** Retire replaced branches, flags, manual command assembly and redundant refreshes once their consumers migrate. Retain compatibility for stored commands, supported clients and offline replicas.
- [x] **E3 · Document the default.** Update [architecture](ARCHITECTURE.md), [client parity](CLIENT_PARITY.md) and repository guidance with verified paths, exceptions and one small worked example. Add a mechanical check only where the compiler leaves a recurring gap.

**Exit.** Review remaining direct writes and client-side business checks. Document the reason for each intentional exception. Confirm a new feature can follow the contract using the existing toolchain.

#### Phase E coverage

[The application boundary](ARCHITECTURE.md#commands-and-projections-r21) records the direct-write exceptions. The [rename example](../core/src/interactive.rs) compiled as a Rust documentation test. The compiler checks capabilities and offer types. No separate lint or dependency was added.

| Workflow | Cleanup and evidence |
| --- | --- |
| Capture and workspace | [Snapshots](../core/src/application.rs) supply read-only callbacks. [Workspace](../desktop/src/workspace.rs) shares external refresh and post-write handling across commands and batches. Checked concurrent reads, interrupted Quick Entry and recovery after a failed projection. |
| Tasks and selection | Removed `TaskActions` and `SelectionActions`. Use [typed offers](../core/src/task_view/actions.rs) for commands and view methods for selection and dragging. Checked rendered controls, keyboard actions and empty, duplicate and changed selections. |
| Projects, areas and people | Area changes reuse the published workspace for the capture label. Project creation and edits share owner submission. Checked area defaults, inherited areas, project completion and offline creation. |
| Notes and activity | Append and conversion use the shared refresh decision. Checked delayed saves, conversion and marking seen. Mention reads use a query snapshot and acknowledgment uses the bound agent. |
| Review, search and navigation | [Search](../desktop/src/search.rs) receives queries only. Review uses the owner submission path. Rapid typing, resume and undo passed. |
| Settings and maintenance | Sweeps use the same failed-read retry as local saves. Checked startup policy and delayed maintenance. Sort and participant operations retain explicit host access. |
| Reminders | The inspector and keyboard use the displayed offers. Delivery jobs take host commands and withdrawal reads take queries. Checked reminder editing and timeline selection. |
| Agents | [CLI](../desktop/src/bin/agent.rs) reads use snapshots. All seven [MCP stdio cases](../server/tests/stdio.rs) and [local HTTP and stdio event checks](../server/linux/events_test.py) passed, including revocation, stale input and offline replay. |
| Replication | [Owner CLI](../sync/src/main.rs) uses offer builders and interactive conflict resolution. In a temporary library, capture, rename and append succeeded. A stale rename failed and a fresh list retained the revised title and one note. Both replica scopes passed keep and replacement cases. |
| Devices and authority | Device administration remains behind the existing consent, grant and transfer protocols. No wire, migration, stored command or handoff changes. Sync compiled and the desktop conflict editor passed. |

**Limits.** Isolated local libraries, headless Rune and loopback transports. The Rust iOS trial compiled. No fresh pairing, transfer, simulator, device, deployment, benchmark or stress run. Rust callers of the removed action helpers must migrate to offers and import `Snapshots` for concrete snapshot reads. Existing CLI and MCP formats remain supported.

## Coverage map

Work down this table once per pattern. The last column identifies useful failure boundaries to reuse when touched. It is not a suite to repeat every phase.

| Workflow | Decisions and projections to carry across the phases | Focused evidence |
| --- | --- | --- |
| Capture and workspace | Empty-state offers, unfiled Quick entry, contextual defaults, destination and [draft identity](../core/src/capture_draft.rs) | Reopen after the destination closes. Never silently retarget. |
| Tasks and selection | Next, Maybe later, assignment, completion, restore, undo, preview, deletion, filtered reorder and exact bulk scope | Reject an obsolete drop ID or a changed selection. |
| Projects, areas and people | [Organization](../core/src/organization.rs), [participants](../core/src/participants.rs), filing, closure and inherited defaults | A move out of scope removes the old detail and offers. |
| Notes and activity | [Note](../core/src/notes.rs) append, correction, sources, deletion, mention and acknowledgment | Preserve stale text. A read leaves attention unchanged. |
| Review, search and navigation | [Review](../core/src/rediscover.rs) decisions, return, undo, authorized search targets and local overlays | Resume with undo or dismiss a picker with the draft intact. |
| Settings and maintenance | [Retention](../core/src/retention.rs), [deletion](../core/src/deletion.rs), inactivity and preview confirmation | An added note invalidates the reviewed consequences. |
| Reminders | [Occurrence](../core/src/reminders.rs), scheduling, observation, withdrawal and acknowledgment | Unknown delivery never auto-reposts. |
| Agents | [Directory](../core/src/invitations.rs), scoped issue, claim, explicit approval, cancellation, expiry, revocation and [onboarding](ROADMAP.md#agent-onboarding) | Refuse expired approval. Keep one-time secrets out of reusable projections. |
| Replication | [Pass status](../core/src/pass.rs), pending edits, conflict choices, restart, convergence and revocation | Recover a lost reply or suppress stale work after revocation. |
| Devices and authority | [Pairing](../sync/src/pair.rs), selection, grant and [transfer](../core/src/transfer.rs) recovery | Check interruption on both sides of release only when changing that boundary. |

**Current clients.** [Agent onboarding](ROADMAP.md#agent-onboarding) and [Notes](NOTES_PLAN.md) use the shared contracts. Verify the current grant and offered operations on each request.

## Verification and completion

Use the existing [shared laws](ARCHITECTURE.md#shared-behavioral-laws) and [client parity vectors](CLIENT_PARITY.md#behavior-vectors). Record the shortest evidence beside each completed item. Keep an item open if a required host or recovery path remains unverified.

- For a decision, check an allowed case and the one precondition most likely to fail. For a read, check the relevant offer or its absence.
- For a changed write boundary, submit through the public path and independently read the result. Exercise the affected replica scope. Reuse existing restart cases when identity, durability or reconciliation changes.
- For client-only changes, follow one representative interaction, including focus or draft preservation where relevant. Run the affected package checks at integration milestones. Avoid a new test matrix, stress suite or benchmark project.
- Preserve the old entry point during migration. If an adapter regresses, switch back to its existing refresh path without reverting committed operations or rewriting queued work.

**Complete when** each supported workflow has an authoritative decision owner, an authorized discovery path, explicit outcomes and a safe next step. A new client should be able to discover, submit and recover a supported action from the shared contract without consulting desktop code or duplicating business rules.
