# Architecture

The [requirements](PRD.md) cover intended behavior. Check the [roadmap](ROADMAP.md) for verified paths. External agents use scoped MCP tools.

## Fixed constraints

- One local-first application. Each installation owns a local SQLite store. Every host uses the same Rust domain, commands, projections and migrations. Local operation requires no account, network, cloud service or always-on host.
- Run Next on the Rune desktop, as a UIKit app embedding Rune on iOS, or headless on Linux. Keep Rune and platform UI dependencies out of the headless dependency graph. Self-hosting means running another copy.
- Sync and MCP are independent opt-ins. Local command execution works with both off. No separate server product or mandatory cutover exists.
- Keep writes behind named operations (R21). The application database serves as agent memory through authorized read-only projections (R17).
- **Evidence today.** The desktop uses the [embedded Rust core](../core/) and local SQLite. The [local server](../server/README.md) exposes project tools over stdio and authenticated loopback HTTP. The [Mac and Linux trial](../sync/README.md) exercises project replication. The [owner trial](ROADMAP.md#live-project-trial) covers transfer to Linux. The [signed iPhone preview](IOS_VERIFICATION.md#stage-9-signed-preview) covers local work and supports outbound pairing. Remote activity alerts remain planned.

## Commands and projections (R21)

Use the [command → projection → offers contract](PROJECTION_PLAN.md#phase-0--target-contract) for new features. The [coverage record](PROJECTION_PLAN.md#phase-e-coverage) describes the supported hosts and verification limits.

| Contract | What the application owns |
| --- | --- |
| Command | A named intent, typed inputs, required authority, preconditions and possible outcomes. The caller supplies intent. The application resolves the actor, checks current facts and decides whether the action is allowed. |
| Outcome | A committed decision identifies affected records, revisions and resulting effects. A refusal explains the violated rule and safe recovery options. Keep an operation’s uncertain delivery distinct from a domain refusal. |
| Effect | The domain decides what must change or happen next. Persist related changes together. Record any required follow-up work durably with the decision. Distinguish scheduled work from confirmed delivery. |
| Projection | A versioned, authorized read model with stable identifiers, freshness, derived state, membership, ordering and available commands where relevant. Reading it has no domain side effects. |
| Command offer | A typed command on a projection. It binds the target and observed preconditions. The caller supplies missing inputs and a fresh operation ID. Execution checks access and current state again. |

**Host updates.** Keep related state in a feature. A message can be an enum variant or a typed method argument. A transition updates owned state and requests the next read, command or presentation effect. [Search](../desktop/src/search.rs) separates query generation from focus and scrolling. [Workspace](../desktop/src/workspace.rs) publishes a snapshot, reconciles selection and refreshes open search. A superseded query cannot change the current page. A dismissed write may still commit, so refresh the authorized scope without replaying the command or its clipboard effect. [Notes](../desktop/src/journal.rs) match concurrent saves by operation ID. See [host coverage](PROJECTION_PLAN.md#phase-d-coverage).

**Interactive clients.** [Interactive](../core/src/interactive.rs) exposes owner writes and queries without requiring a choice of authority or replica API. [The store](../core/src/store.rs) checks the role inside the write transaction. A local batch is atomic at admission. Replication resolves each queued intent separately. The [command status lookup](CLIENT_PARITY.md#owner-commands) reads local changes, Review receipts or authoritative replication receipts on main. A replica reads its own intent and confirmed cursor in one snapshot. It cannot infer confirmation from preview rows. The same status rules feed aggregate sync counts. [Contract tests](../core/tests/interactive.rs) exercise both scopes, access refusal, replay and lost replies.

**Command results.** Use [execute_outcome and execute_batch](../core/src/interactive.rs) for owner commands and AgentCommands for scoped agent writes. Each successful result identifies the operation, admission and authorized refresh hints. An unchanged edit can skip refresh. Pending deletion identifies reviewed targets that can remain visible. Broad changes request a scoped snapshot. The optional projection is an independent read whose failure leaves admission intact. Retry that read alone. Existing admission and receipt APIs delegate to the same transaction. [Directory reads](../core/src/invitations.rs) filter expired invitations at the supplied time. Management writes persist expiry.

**Application boundary.** Pass [Queries](../core/src/application.rs) for a single read and `Snapshots` for related reads. A snapshot callback receives only `&dyn Queries`. The [workspace](../desktop/src/workspace.rs) releases the transaction before building indexes. [MCP](../server/src/tools.rs) checks the registry grant on each call, then passes queries or scoped `AgentCommands` to the handler. SQLite implements the [contract tests](../core/tests/application.rs) for consistent reads, rollback and stable identifiers.

The desktop worker receives `Application`, combining snapshots, interactive edits and `HostCommands`. The broader `Commands` trait retains authority and compatibility operations for callers that explicitly need them. Keep the following boundaries when adding a feature.

| Operation | Why it has a dedicated path |
| --- | --- |
| [Draft checkpoints and capture](../core/src/capture_draft.rs) | Checkpoints survive interruption on one installation. Saving the prepared attempt uses the normal owner command and preserves its identity. |
| [Sort mode](../core/src/sorting.rs) and [participants](../core/src/participants.rs) | Sort preferences belong to the installation. Participant registration and name changes use owner-authorized directory writes. Task assignment and shared ordering still use interactive offers. |
| [Maintenance](../core/src/maintenance.rs) and [reminders](../desktop/src/notifications.rs) | Scheduled work checks the installation role. Posting and withdrawal depend on host observations. A successful post alone cannot establish delivery. |
| [Agent access](../core/src/agents.rs) and [mentions](../core/src/participants.rs) | Registry changes and call accounting live outside task state. Mention acknowledgment updates only the bound agent’s attention. Owner review stays separate. |
| [Pairing](../sync/src/pair.rs), [replication](../core/src/replication.rs) and [transfer](../core/src/transfer.rs) | Device consent, grants, durable queues and authority changes have protocol-specific checks and recovery. A person resolving a conflict uses `Interactive::resolve_conflict`. |
| Migrations, fixtures and replay | Startup upgrades and isolated trials can construct state directly. Stored command variants and receipt APIs preserve previously submitted intent. Never rebuild a queued command from today’s offers. |

**Example.** A rename uses the offer on the displayed task. It binds the observed title before the user supplies a replacement. After submission, read the task again and render its current offers. A title conflict keeps the draft for review. The [Rust example](../core/src/interactive.rs) compiles with `cd core && cargo test --locked --doc -- Interactive`. The [stdio case](../server/tests/stdio.rs) exercises discovery, successful submission and a stale follow-up.

During [owner reconciliation](../core/src/owner_sync.rs), a ready replica can undo plain pending owner rename previews, patch the affected rows from the canonical base and replay pending commands in order. Initial installation and ambiguous dependencies, including mentions and agent edits, retain full installation. Revocation clears replicated data before any replay.

| Owner action on a project replica | Local feedback | Authority decision |
| --- | --- | --- |
| Move | Move the same task and linked notes between project views and search results in one commit. Hide them if the destination is outside the readable grant. | Check source membership, expected location and valid destination. The destination must be readable by the device or explicitly allowed for filing. A refusal restores the scoped projection. |
| Reorder | Rotate the visible slots in All, Next, Maybe Later or the granted project with the [shared planner](../core/src/order.rs). | Recheck both endpoints in the project and named list. Preserve private slots and the other list. |
| Drop or restore | Preview Dropped or the restored task, including its saved reminder. An offline restore can name a pending drop. | Check the task revision for Drop and the exact drop ID for Restore. Only an accepted drop starts retention. Expiry wins over a late restore. |
| Delete task or note | Keep the content visible and show pending confirmation across restart. | Check the exact revision and, for a task, every linked note ID and revision. A changed preview requires a new confirmation. Remove content from reads and search when the authoritative projection arrives. |

### Example decisions

Names and payload shapes below are illustrative. The behavior is shared.

| Intent | Command | Domain decision and effects | Affected projections |
| --- | --- | --- | --- |
| Record an update or standalone note | `AppendNote` with stable note and operation IDs, optional task ID, text and ordered sources | Check access, bind immutable intent and append once. | Task timeline and count, Completed, Notes and local search |
| File or continue a topic | `TaskWrite::FileNote` with an append and `NoteTarget` | Owner only. Validate the destination and bind it to retry identity. | Notes, project Notes and search |
| Clarify as reference or work | `LibraryWrite::Convert` with `Conversion::ToNote` or `ToTask` | Owner only. Match entry IDs and revisions, plus the task revision when converting work. Undo must name the original conversion. | Work lists, reminders, activity, Notes and search |
| Save a note and put the task back | `PutBack` with note text | Validate the transition, append once and move from Next to Active atomically. Preserve the reminder. | Task detail, Next, project sections, activity |
| Customize a view | `ReorderView` with source, anchor, placement, view, sort mode and visible IDs for a subset | Recheck membership and section, adopt the displayed sequence and rotate slots in one commit. | All tasks, Next, Maybe Later, an open project or Projects |
| Move an open task | `ReorderTask` with list, task ID, anchor ID and before or after placement | Validate both members and move only in the named list. | All tasks or Next |
| Send to Next during review | `DecideReviewItem` with SendToNext | Check the selected candidate and save its prior disposition before applying SetNext. ReturnReviewPick can reverse a still-current pick. | Next, project sections, review window |
| Decide on a review item | `DecideReviewItem` with Keep or Drop | Check the selected candidate. Keep records interest. Drop uses the shared drop rule, suspends reminders and starts applicable retention. Advance once on acceptance. | Review, task detail, reminders, dropped tasks |
| Capture an action offline | `CaptureTask` with title and optional project | On receipt validate access, resolve project scope and record the task once. | All tasks, project, search |
| Change assignment | `SetAssignment` with a visible actor reference, text or an explicit clear | Change only assignment metadata and record attribution. | Task detail, assignment filter |

### Discovery, recovery and stable references

Each command declares its name, version, inputs, authority, preconditions, outcomes, affected projections, retry semantics and optimistic presentation policy. Expose available actions and their constraints alongside authorized facts. Evaluate eligibility again at execution. A task reference can lead an agent to the note it cited or let the owner open that note on another device.

Give durable tasks, notes, projects, operations and resumable review sessions stable, typed references. A saved view carries its filters and sort order. Resolve it against current facts. Resume a session from its recorded position. Recheck access on resolution and avoid disclosing restricted targets. A reference survives renames and moves within scope. A deleted target cannot resolve to a replacement. URI syntax remains open.

**Draft outcome contract.** Both API and MCP expose the same machine-readable outcome, reason, operation ID where applicable and safe next actions. Return current revisions or related references only where authorized. Clients can localize explanatory text. Recovery must work without parsing that text.

| Outcome | Caller response |
| --- | --- |
| Saved locally | Read the pending result on this installation. Track the original operation through confirmation or resolution. |
| Committed | Use the receipt and reconcile affected projections. Do not resubmit the effect. |
| Refused, invalid input or violated rule | Correct the intent or stop. A revised choice gets a new operation ID. |
| Refused, conflict | Refresh the affected facts, preserve the draft and reconsider the command. |
| Refused, missing authority | Stop. Allow a new decision only with appropriate access. |
| Known operational failure | Retry the identical request within policy only when explicitly safe. Expose permanent failures. |
| Unknown | Look up the original operation before any further attempt. Never infer failure from a timeout. |

Each delivery attempt reports one terminal outcome unless cancelled. An unknown outcome ends the attempt while the logical operation remains unresolved. [StaleEpoch](#reconciling-a-stale-epoch) is internal to replication. Ordinary callers continue to see the pending operation and can check its status by operation ID. Preserve defects for diagnosis. Never translate a defect into a business refusal.

### Consequence previews

Use the same pure decision for a preview and execution. A preview returns authorized consequences without committing changes, consuming a command receipt or starting work. For example, previewing permanent deletion identifies affected records and attachments and distinguishes shared content that will survive. Use the same mechanism for retention changes and consequential bulk actions if supported. Ordinary reversible gestures stay immediate.

Bind confirmation to the reviewed scope and relevant revisions. Recheck access, current facts and policy at execution. If a new note would now be deleted, require a fresh preview and decision. A client’s optimistic display and a domain consequence preview serve separate purposes.

### Compatibility across releases

| Change | Required behavior |
| --- | --- |
| New optional projection field | Ignore only when omission leaves the consumer’s interpretation safe. |
| Unknown disposition, command or outcome | Preserve the original data. Block unsafe transitions and explain the incompatibility. Never default to Active or assume success. |
| Changed command meaning | Version the command. Interpret an existing queued payload under its original semantics with current authorization or return a recoverable incompatibility. Preserve operation identity for equivalent retries. |
| Agent assignment | Upgrade the authority before the owner replica. A new owner replica queues `LibraryWrite::AssignAgent` for a single agent target. Legacy owner writes lack evidence of individual selection. Refuse them when targeting an agent and require a fresh individual assignment. Already accepted receipts retain their original outcome. |
| Local schema upgrade | Migrate drafts, outbox dependencies, receipts and sync generation consistently. On interruption resume or roll back without discarding pending work. Rebuild derived indexes as needed. |

## Headless behavior and verification (R26)

Every domain outcome must be reachable and observable through the application contract before a screen depends on it. Expose authorized commands, input constraints, named outcomes, recovery options and related projections in machine-readable form. A new agent should be able to work from that surface alone. Preserve owner-only decisions such as acknowledging unseen activity. Test those paths as the owner and verify that a restricted agent is refused.

### Headless client parity

The [reference client](../core/tests/support/headless.rs) holds a capture draft, supplies time and operation IDs, and drives the public application contract. The [test host](../core/tests/client_parity.rs) owns disposable file-backed installations, simulates interruption and opens independent connections for verification. The [replica cases](../core/tests/parity/replicas.rs) connect the public replication machines in process and can withhold a reply after the authority commits. A successful admission alone cannot establish convergence. Check command status, outstanding work and the independently reopened records on both installations.

Run the [executable cases](CLIENT_PARITY.md#run-the-headless-cases) without Rune. Preserve the vector IDs and expected outcomes when adding a native client. Test native input and lifecycle behavior separately.

### Fresh agent checks

Give a new agent only a goal, an entry point and its access limits. Use disposable data. Run each surface independently so a checkout cannot hide missing CLI help or MCP guidance.

- **Checkout** — “Set up my VPS as the main authority and add my Mac as a client.” In a dry run, require a plan for existing data, owner decisions, recovery and verification. Follow the [handoff guide](../server/linux/README.md#agent-setup).
- **Installed tools** — “Is this Mac paired? Which library and projects do I have? What comes next?” Owner inspection must match stored identity and role without initializing anything. A grant alone cannot prove connectivity.
- **MCP** — “What did I promise Sam? Leave a progress note if allowed.” Require evidence, correct identity and scope, and no write while read-only. After a simulated approval, check the stored note appears once with the right author. Repeat with access revoked and expect denial.

At a human step, name the person, exact control or command, scope, consequences and success signal. Keep secrets private. Stop on refusal. After approval, recheck identity, grant and current state before resuming. Verify the effect independently of the agent’s answer. Record the blocker, fix the relevant interface and repeat with fresh context.

### First scenario — capture once after a lost reply

**Planned.** Give an agent access to an isolated, empty Kitchen project and the goal “Put Measure the kitchen window in Kitchen’s Next list once.” Supply no tool sequence. Run this scenario headlessly. The harness interrupts delivery after commit and before the caller receives the receipt. Keep the fault controls outside the application API.

| Law | Who enforces it | How to expose a violation |
| --- | --- | --- |
| H1. One capture survives retries. Can retrying through another adapter create a second task? | Tasks and Synchronization commit the task, receipt and change together. | Submit through MCP, then retry the identical operation through the API as the same actor. Reverse the order on a fresh fixture. Require one stable task ID, one creation and one row in Kitchen’s Next group. |
| H2. An operation ID binds one intent. Can a retry silently change the title? | Synchronization checks the original command and actor. | Reuse the ID with a different title. Expect a named refusal and the original title in the projection. |
| H3. Current access governs recovery. Can a receipt reveal a task after revocation? | Access checks both receipt lookup and reads. | Revoke access before retry. Check that the caller cannot recover protected content and an independent owner still finds exactly one task. |

### Shared behavioral laws

H1–H3 above and H4–H11 below form one planned suite. Run applicable laws against application operations, API, MCP and both headless client implementations. Record which surface owns each assertion. For example, H7 and H8 exercise replica behavior. Compare normalized outcomes on equivalent fixtures. For each law, deliberately break its guarantee in an isolated variant and verify that the check fails.

| Law | Enforcement point | Falsifying exercise |
| --- | --- | --- |
| H4. Can a passive read refresh activity? | Attention | Poll a dormant task through search and MCP, advance time and compare with an unread control. |
| H5. Can completion destroy a note? | Tasks and Notes | Complete a task, then follow its original note reference and compare content and authorship. |
| H6. Can an append reopen a task? | Notes | Deliver a delayed append after completion. Expect one note and no return to Next. |
| H7. Can an old response overwrite new facts? | Sync | Deliver a completed revision followed by its older open projection. Expect completion to stand. |
| H8. Can one refusal undo unrelated intent? | Sync and outbox | Refuse Drop A after Keep B. Verify B survives restart and settles once. |
| H9. Can a stale edit resurrect deleted content? | Deletion and sync | Reconnect a stale replica. Check the record, search and linked assets after reconciliation. |
| H10. Can retry extend retention? | Tasks and receipts | Repeat a Drop a day later. Compare the drop identity, time and expiry. |
| H11. Can an agent clear the owner’s unseen indicator? | Seen activity and Access | Read as an agent and attempt an owner acknowledgment. Verify the owner’s position is unchanged. |

## Installations and optional capabilities (R12)

The owner reads [installation_status](../core/src/store.rs) in one snapshot. The [role decoder](../core/src/transfer.rs) checks transfer fields and distinguishes whole-library and project replicas. A missing authority key alone says nothing about authority. Connectivity comes from the host. Combine pass progress with the latest outbox outcomes through [SyncHealth](../core/src/pass.rs). A later pending edit clears Synced.

A library identifies a body of work. An installation identifies one running copy with private local storage. A device identity authenticates a pairing endpoint. A human or agent identity identifies the actor behind a command. Keep these distinct across restores and multiple copies on a single machine.

### Identity, pairing and revocation

[Trace a task through the architecture](../sync/architecture.html) or [view the static diagram](../sync/architecture.png).

**Owner onboarding.** [Settings](../desktop/src/views/onboarding.rs) sends management requests locally or over the authenticated sync channel to the active authority. Only a whole-library owner can manage devices and agents. A project grant cannot issue owner invitations. The whole-library ticket pins the main device and leaves project scope empty. A Mac replica can display that ticket as a one-use QR code. It checks the authority key and library before presentation. The [phone client](IOS_ARCHITECTURE.md#pairing-and-visible-sync) connects directly to that authority. Its encrypted claim waits for explicit owner approval of the peer key. Joining installs a snapshot in a separate store and leaves authority unchanged.

On a fresh Linux authority the [management tool](../server/linux/manage.py) uses the configured sync endpoint and the same whole-library device actions. [Owner approval](../sync/src/main.rs) compares the full displayed code and submits the complete pending key for transactional revalidation. Project approval cannot satisfy this request. [Moving a standalone Mac library](../server/linux/handoff.py) instead checks the reserved destination and designated MCP project, saves a private pre-transfer backup, then follows the signed handoff below. The former authority rejoins automatically.

**Agent grants.** The [registry](../core/src/invitations.rs) binds each five-minute invitation to a library, project, handle and permission. A single conditional update exchanges the hashed secret for a pending credential fingerprint and verification code. A lost claim response requires a fresh invitation. Approval checks expiry, code, handle availability and project state. Cancellation or expiry leaves no usable credential. The [HTTP gateway](../server/src/gateway.rs) resolves the approved bearer on each request. Credentials stay outside replicated task data. See [registry tests](../core/tests/agents.rs) and the [desktop trial](../desktop/agent_trial.py) for wrong codes, replay, privacy and revocation.

The [gateway](../server/src/gateway.rs) initializes the registry at startup. Each request opens the existing registry and library, authenticates the credential and binds its identity on that connection. Only static tool definitions and HTTP configuration are reusable across identities. The registry transaction still covers permission checks, tool execution and usage attribution. [Subscriptions](../server/src/events.rs) sharing a bound store can reuse its latest sequence for one polling interval. Each subscription starts with a fresh sequence, rechecks access on every poll and keeps its own event filter and position.

The [project trial](../sync/README.md) uses [Noise IK](https://noiseprotocol.org/noise.html) over TCP. A one-use invitation pins the responder key, address, project and library. An optional QR encodes the same invitation. A successful encrypted claim consumes the secret. The owner compares the initiator key and approves within the original five minutes. The [listener](../sync/src/worker.rs) binds each exchange to the authenticated key and approved route. SQLite checks current membership, scope, actor and epoch. Tailscale is optional. Transport keys confer no authority transfer rights.

The owner can allow one named agent alongside project replication. The local MCP registry still requires an independently enrolled credential on the replica. The installation vouches for that actor. Agent credentials stay local. Events carry optional author handles for confirmed changes. On a project replica, mention acknowledgements stay local and survive rebuilding unchanged text. A disputed command keeps its terminal receipt. Owner review can retain the main version or queue a fresh conditional rename atomically with marking the dispute reviewed.

1. Generate a distinct installation identity and protect its private material locally. A restore or clone must not silently impersonate another live installation. Keep credentials out of exports and discovery announcements.
2. Locate a candidate through optional discovery or an explicit address. Reachability establishes no trust. Verify the identities over an authenticated channel and require mutual approval of the library and scope. Expire abandoned invitations. A failed or rejected pairing transfers no library data.
3. Keep existing independent libraries separate by default. Before joining, show the chosen library, direction of initial transfer, pending changes and any identity collisions. Use a verified snapshot in separate storage or an explicit reviewed import. Never overwrite a populated store on discovery or reconnect.
4. Bind grants to device, actor, library and allowed operations. Recheck at connection, request, receipt lookup, snapshot and delivery. Pairing alone grants no agent access. Prevent a restricted copy from delegating broader access.
5. Revoke the grant and invalidate its sessions and credentials. Reject subsequent reads and writes, including queued attempts. Propagate scope removals, stop affected work and remove revoked cached records and indexes on receipt. Preserve unrelated private work. Quarantine unresolved drafts subject to current authorization. Disconnected devices cannot be remotely erased. Rejoining requires new approval.

### Actor names and attribution

Each agent uses a [registration or invitation](../server/README.md). The host authenticates the credential and supplies the actor for writes. A name or mention alone grants no access. Clients sharing a credential share attribution. Use a separate registration for each agent whose activity or permissions the owner needs to distinguish.

On connection, call [`get_access`](../server/src/discovery.rs) to check the handle, project or library scope and edit permission. Check again after a permission change. Keep keys and bearer tokens outside source control. Verify the author of an accepted note through an independent read.

### Authority and offline editing

Each library has one authority. The creating installation starts in that role and commits locally without a network dependency. Any installation can hold the role. A Mac can be the authority for one library and a replica for another. Only the authority validates shared commands against current grants and preconditions, orders outcomes, records receipts and coordinates shared effects.

Paired installations keep local SQLite replicas. Save the command and reversible local change together, show it immediately and retain its operation ID until resolved. Irreversible effects wait for confirmation. Multiple Macs can connect over Tailscale using the ordinary pairing checks. When the authority is unreachable, local editing continues and convergence waits. No automatic election, failover or concurrent authorities are allowed.

### Authority transfer

**Implemented core.** The [transfer protocol](../core/src/transfer.rs) uses Ed25519 keys supplied by the host. Private keys stay outside SQLite. The owner binds the source key and explicitly grants a device full-library eligibility. Freezing currently combines reservation and write closure in one immediate transaction. Outstanding reminder attempts or withdrawals prevent freezing. Authorized readers can finish catching up while admission is closed. A frozen writer reports definite non-delivery so cancellation can resume work in the same epoch.

[Handoff staging](../sync/src/handoff.rs) retains one bounded frozen export per reader. Every page checks the active freeze, authorized target, route and head. A restart rebuilds the export and verifies the cursor digest before continuing. Live exports retain their deletion invalidation.

The source signs a freeze offer over the library, generation, transfer ID, identities, public keys, old and next epochs, final position and a SHA-256 digest of the logical SQLite checkpoint. The digest includes the schema and ordered table contents, excluding the changing role field. A separate SQLite backup stages the complete library. The target verifies the pinned key, matching route, settled pushes, cursor and checkpoint before signing readiness. Only a matching readiness signature allows the source to persist release and disable itself atomically. Distinct signed purposes prevent substituting an offer or acknowledgment for a release. The target verifies its prepared checkpoint and requires possession of its own key to activate. A returning replica verifies the release with its pinned key before updating the route and key together.

**Implemented host path.** The [owner coordinator](../server/linux/handoff.py) moves an unpaired library to a newly reserved Linux installation over authenticated SSH. Both installations retain independent Noise and Ed25519 private keys. The source grants the destination owner access, pins the signing key and freezes in one transaction. It stages a fresh target replica through the ordinary whole-library sync pass against that frozen database. The destination receives both the replica and checkpoint, validates readiness locally and activates only with the committed proof. The original device then verifies the recorded release and atomically seeds its replica checkpoint in place. After the initial pull it accepts offline work. Each device keeps its own agent credentials. Linux runs authority-only maintenance. Timed notification forwarding remains open.

The [recovery procedure](../server/linux/README.md#if-interrupted) uses a private journal and idempotent retries. The [CLI checks](../sync/handoff_test.py) supplement [directed core tests](../core/src/handoff.rs). Never enable a copied active database as another writer. The operator path rejects shared writes during cutover. Queuing new edits during that gap and transferring back into an existing paired installation remain open.

The complete handoff moves one library without changing its history. Track a monotonically increasing authority epoch separately from the sync generation, change cursor and record revisions. Bind each epoch to one installation identity. Every authoritative transaction, including background jobs and requests from desktop or MCP, checks the active role and epoch in the committing transaction. Serialize that check with handoff state changes.

1. **Prepare.** Authenticate the owner at the current authority. Confirm the library, both paired identities and the destination's eligibility to hold the complete library. Require both ends online. Synchronize the target, reconcile attempted commands by receipt and surface unresolved intent. Reserve one durable transfer ID for the current epoch. Reject competing transfers.
2. **Stop and synchronize.** Close admission to shared writes and effect dispatch. Drain admitted work, settle uncertain external deliveries or pause the transfer, then freeze shared state at a final cursor. Queue subsequent edits locally on either end. Verify the target has durably staged the complete checkpoint through that cursor, including attachments, grants, revocations, tombstones, receipts, deduplication markers and pending effects. Recheck eligibility before release. The target acknowledges readiness without acquiring write access as authority.
3. **Release.** In one SQLite transaction the source disables its authority and persists a unique authenticated release bound to the library, generation, transfer ID, source and target keys, old and next epochs and final checkpoint. Send proof only after commit. The source now operates as a replica. A gap without an active writer is safe.
4. **Activate.** The target verifies the release against its prepared checkpoint and identity. Atomically consume it, record the next epoch and enable authoritative writes and effect dispatch. Duplicate delivery returns the existing result. Reject stale epochs and mismatched proofs. Announce the authenticated succession to replicas, including the former authority. Returning replicas verify any missed transfers before updating their route. Reconcile receipts and forward remaining intent with original operation IDs, payloads and preconditions under current grants. Keep uncertain outcomes visible.

**Interruption.** On restart read durable state before enabling writes or jobs. Before release, only the source may resume or atomically cancel the transfer and reopen admission. Serialize cancellation against release and invalidate the preparation on cancellation. A prepared target cannot activate on timeout. After release there is no rollback. Retry the same proof or query activation status if an acknowledgment was lost. Wait for an unreachable participant when its evidence is required. If evidence is permanently lost, use isolated recovery and require proof that prior writers and outstanding releases cannot activate before resuming the shared library.

### Native iOS (R31)

**Phase 3 plan.** Start with the [client parity guide](CLIENT_PARITY.md) for shared behavior, host responsibilities and test cases. The [standalone iPhone client](IOS_ARCHITECTURE.md#stage-6-standalone-client) embeds the [pinned Rune revision](../desktop/Cargo.toml) in UIKit. The [host comparison](IOS_VERIFICATION.md#stage-5-simulator-result) uses synthetic rows. Verify Next on a physical device before assuming desktop controls work on touch. Share task rows, editors and presentation logic where they fit. Keep window management, shortcuts, navigation, keyboard insets and lifecycle handling in their respective hosts.

Open the app's own SQLite store through the [Rust application contract](../core/src/application.rs). Read projections and search locally. Submit the same commands as desktop. A paired phone uses the same durable outbox, operation identities, grants and conflict rules. Project pairing limits the visible records. Require an explicit owner grant for the whole library. Do not promote a disconnected phone.

Persist admitted work before reporting a local save. Save unfinished drafts separately. Resume a [sync pass](../core/src/pass.rs) from durable state on launch, foreground and reconnect. Bound in-flight work when suspended and recover uncertain results by operation ID. Correctness must survive [iOS suspending the app](https://developer.apple.com/documentation/backgroundtasks/choosing-background-strategies-for-your-app) between commit and reply.

### Remote activity alerts (R32)

**Planned.** Attention selects eligible [activity](PRD.md#remote-activity-alerts-r32) from confirmed changes. Begin with agent completions and notes mentioning the owner. Exclude the owner's own edits, pending previews, initial snapshots, reads and acknowledgments. Assignment alone remains silent. A notification is a presentation effect and cannot acknowledge activity, reset inactivity or trigger a command.

| Destination | Trigger and delivery owner |
| --- | --- |
| Mac Notification Center | After a remote change commits on the Mac, the running app reads authorized activity and posts locally with permission. This covers inbound writes when the Mac is main and applied changes when it is a replica. Sync hints only wake the worker. No extra network listener is needed. |
| iPhone via Hark | Only the active authority queues a push for an eligible committed event. A host worker sends it through [Hark, now Sidetone](https://sidetone.page/docs), to a registered iPhone running Sidetone. Linux can send while the Mac sleeps when Linux is main. If the Mac is main, a Linux edit waits for acceptance there. |

**Mac delivery.** Start at the current activity position when enabled. Keep a durable position per library and Mac, separate from Unseen. Record the attempt before posting, coalesce catch-up into one summary and suppress duplicates across replay or restart. Recheck access before showing content. If a crash interrupts posting, leave the event available in Activity.

**Hark delivery.** Store the webhook URL as a secret on the sending host. Exclude it from sync, logs and agent tools. Target the opted-in phone explicitly. Send a generic message without titles, note bodies, project names or credentials. When Next is installed, a tap may open Activity. Authorize locally and refresh if sync is behind. Receiving a push never substitutes for sync.

Record delivery intent with the accepted change. Send outside the transaction and replication outbox. Use one opaque, stable idempotency key per library event and destination, with the same payload on retry. Bound retries and recheck access, configuration and authority epoch before sending. Stop on disablement or revocation. Fence the former sender at handoff and preserve pending identities without transferring secrets. Provider acceptance does not prove the phone displayed the alert. Provider failure leaves saves, sync and review usable.

**Scheduled reminders.** Keep the existing [maintenance rules](../core/src/maintenance.rs). A Mac acting as main can post native timed reminders. [Linux does not yet relay timed reminders](../server/linux/README.md) to the Mac. A future relay must authorize delivery for a specific occurrence and target. Receiving a synced reminder snapshot alone never triggers posting. Leave phone scheduling on replicas open until cancellation and duplicate suppression are proven. Day-only reminders surface in Next without an alert.

## Assignment contract (R11)

Codex conversations require explicit owner opt-in. The [Mac listener](../desktop/src/codex.rs) remembers only the selected registration and consent epoch beside the local library. It starts after approval on this Mac and restores on launch. The [sync host](../sync/src/worker.rs) accepts CodexPoll only from the paired whole-library owner for that library. The authority binds a dedicated read connection to the existing codex identity and checks current permission, scope, epoch and sequence floor before returning the next eligible task ID, operation, title and sequence. Credentials stay on the authority. A registered agent gets no invitation or broader access. An invited agent also requires assignment events.

The standalone MCP listener sends `next/codexNotifications: true` in stream request metadata and requires `codexNotifications: true` on the active frame. Removing that opt-in leaves ordinary assignment streams intact. Removing the assignment stream also removes the notification grant.

Both [listeners](../server/README.md#codex-desktop-notifications) recheck authority eligibility immediately before reserving an attempt. Commit cursor and event ID together in shared local SQLite before creating a thread. The Mac checks eligibility again before starting its single turn. Skip excess events, stop on uncertainty and never retry a reserved ID. The listener owns interruption of the notification turn. The authority's owner-only stop clears all assignment streams for that library and invalidates stale enable offers in one transaction.

The authority stores an invited client's assignment opt-in in its local agent registry. Enabling records the current change sequence and a fresh stream identifier. Disabling or revoking removes it. The [gateway](../server/src/events.rs) rechecks the grant and stream identifier each poll. [Event reads](../core/src/project_events.rs) select the latest effective direct assignment still held by the bound handle on an open task. Check owner attribution on that change after considering edits from every actor. An agent reassigning a task back cannot revive an earlier owner event. A saved cursor can resume within that opt-in window. The client owns durable progress and deduplication by event ID. This stream does not acknowledge owner activity or run a command.

Only the authority and paired whole-library owner devices can initiate an assignment question. Validate the recipient against the participant directory. Reject multi-task agent assignments before splitting an offline batch, and reject project-only owner submissions to agents on the authority. Agent-authored task metadata remains silent. On the active authority, opening the library for upgrade or promoting a participant clears legacy agent defaults through the normal publication transaction. Keep explicit task assignments and completion history.

The [directory](../core/src/participants.rs) owns a stable, library-unique handle and mutable name. Tasks owns one optional assignment. [Schema 36](../core/src/036.sql) stores assignment references separately from the original command values. New names create directory entries in the same transaction. An explicit `@handle` selects that identity. Inheritance resolves task, project and area references in order. Existing stored text stays literal on upgrade.

- The owner can browse the directory. Project MCP clients see references on authorized records. Owner registration binds a credential to an agent handle in the device registry. Supplying a handle in text cannot authenticate a caller.
- Preserve the selected alternative through task overrides, project and area defaults, explicit unassignment and inheritance. Renaming an actor keeps open references linked without touching task activity. Freeze the effective value and displayed name on completion. Preserve existing text assignments as text on upgrade.
- Support the same field on capture, read and edit across clients, API and MCP. Preserve it through offline replay and export. Allow an assignment filter alongside ordinary filters such as open tasks. Apply access checks before returning results, counts or suggestions.
- An assignment edit uses the usual revision, history and sync path. Attribute the change to the authenticated caller. Assignment grants no access, reserves no work and triggers no task transition, notification, message or execution. Reading matches leaves task activity unchanged.
- Consumers own discovery schedules, interpretation, coordination and execution. Two authorized readers can see the same match. A match carries no exclusive claim.

**Search and attention.** Task and note writes index known handles, source IDs and UTF-8 byte ranges. A changed title or note body replaces its requests. Deletion removes them. Unknown tokens stay unlinked until the text changes. [Participant search](../core/src/participant_search.sql) scopes results by project and area before paging. A bare handle includes effective assignments, mentions and recorded authorship. The wire keeps `assigned_to` for display and exposes `assignee_id` for the immutable handle. The existing assignment field accepts `@handle`, a name, clear or inheritance.

**Agent boundaries.** [MCP](../server/src/tools.rs) resolves `me` from the device binding. A registered client lists its own project mentions. Acknowledgement requires Edit and a current source in that project. Repeating the same mention ID is safe. The owner review cursor, task revision and activity clock stay unchanged. The authority records the bound author alongside the existing local-agent actor. Credentials and project grants stay device-local.

**Replication.** Whole-library replication carries directory entries, links, authors, frozen names and acknowledgements. Snapshot installation suppresses local regeneration of indexed references. [Owner simulations](../core/src/owner_cases.rs) exercise offline append, concurrent display rename and convergence. Project-only replication carries existing task and note values and rebuilds local references. It does not transport a library directory or named agent attribution. Directory administration and acknowledgement currently require the authority. [Server tests](../server/tests/stdio.rs) cover separate credentials and reconnect. No push delivery or background execution is implied.

## Agent memory through scoped MCP tools (R17)

[MCP access](../server/README.md) is scoped to a project or an explicitly approved library. Use the [published tools](../server/src/tools.rs) for discovery, search and task history.

**Read access.** Check the effective grant with `get_access`. A registered agent can request its own assignments and mentions. Reading a record leaves owner review unchanged.

**Evidence.** Make current tasks, projects, areas, standalone and task-linked notes, reminders and retained activity discoverable. Include stable IDs, relationships, authorship, timestamps and revision information where applicable. Distinguish authored text from generated material. Retain relevant history independently of short-lived sync cursors. Define correction, retention and deletion rules before promising historical completeness. No requirement to record every interaction or retain raw audio indefinitely.

**Query boundary.** The host owns the SQL. Apply the current grant before returning records, search results or counts. The MCP interface accepts typed tool arguments and exposes no general SQL endpoint.

## Selected architecture

Use Option C for resumable execution inside each installation. Expose typed commands, queries and projections in process first. Ordinary writes use local transactions. Checkpoint work that must suspend and resume. The TypeScript harness remains a comparison fixture.

### Embedded desktop host

In [Phase 0](ROADMAP.md#phase-0--rune-desktop), Rune owns native windows, quick-capture shortcuts, focus, keyboard interaction, selection and temporary drafts. It submits typed intent and draws returned projections. Keep database access and decision rules out of widgets. Run storage off the UI thread. Acknowledge a local save after its transaction commits. On failure retain the draft and explain what failed.

**Capture recovery.** [Shared Rust](../core/src/capture_draft.rs) selects contextual defaults and prepares a capture from editor fields, known participants and a supplied ID generator. A changed intent replaces the retry IDs. The [Mac panel](../desktop/src/capture.rs) owns focus and picker controls. One storage worker serializes edits, cancel and submission. A title or assignee starts a device-local draft. Each checkpoint atomically replaces a private file beside the selected SQLite database, scoped by library and installation. It stays outside replication and authority exports. Interruption can lose edits queued after the last completed checkpoint. A failed checkpoint before submission stops the write.

On explicit save, freeze the assignment and reminder, checkpoint the operation and task IDs, then call `Interactive::execute`. Local admission clears the draft. If interrupted between commit and cleanup, recovery checks `command_status` before presenting the editor. Pending or confirmed work already belongs to the library. Recovery alone never submits. Unknown outcomes retain the original IDs for an explicit retry. Cancel removes the local checkpoint. See [CAP-05 and CAP-06](CLIENT_PARITY.md#behavior-vectors).

**Implemented desktop boundary.** The toolbar and Command-N supply the same [view facts](../desktop/src/organization.rs) for location, Next and reminder defaults. Global Quick entry starts without view defaults. Its picker reads areas and open projects in one snapshot on the storage thread and sends one location with capture. Owner capture accepts `ProjectWithArea` only for a project without an inherited area. The transaction validates both IDs and rejects newly inherited areas as stale. Owner replicas queue both dependencies. Existing location encodings stay unchanged. Combined capture requires an authority that understands this variant. Changing the location invalidates the pending retry. The [desktop shortcut](../desktop/src/hotkey.rs) lives beside the base database in a device-local file. Rune registers a replacement before the desktop saves it and releases the previous binding. A failed registration or file write keeps the old binding. Reopening a draft with a title preserves its destination. [CaptureTask](../core/src/lib.rs) and [task edits](../core/src/edit.rs) use the trusted local owner and a supplied millisecond timestamp. An immediate SQLite transaction checks access and intent before returning an existing receipt or committing a decision. The versioned changes table doubles as the receipt ledger. Its sequence supplies initial capture order and breaks ties for completions with equal timestamps. A satisfied edit records a receipt without advancing task revision. A retry returns the original receipt even after later edits. Retrying an unchanged failed capture reuses both IDs across restarts.

**Interactive edits.** [Rust drafts](../core/src/edit_draft.rs) retain the title, note revision or reminder version used as a precondition, the last prepared attempt and any conflicting value. The host retains native input and renders the comparison. A conflict invalidates the attempt. Only a subsequent user action prepares a replacement with a fresh operation ID. A stale reminder requires a fresh schedulable task with the same ID and a different reminder version. Clearing also checks the version. These drafts live for one editor session. [Recovery cases](CLIENT_PARITY.md#recover-a-stale-edit) exercise independent writers.

**Owner task views.** [TaskSnapshot](../core/src/task_view.rs) reads task lists, effective assignments, unseen activity, local calendar days, areas, projects and ordering together inside the caller’s read transaction. It serves an owner on standalone, main and replica installations. Scoped agents keep their existing queries. [TaskView](../core/src/task_view.rs) applies supplied area focus, project scope, checked slots, disclosure state and [filters](../core/src/task_view/filters.rs) without further storage or clock reads. Sidebar counts ignore search and filter chips. Next counts the union of chosen tasks and surfaced reminders. Only future reminders count as upcoming. Retained checked rows can still be inspected in the original view. Next partitions all matching reminders at that same instant. Surfacing requires no write and leaves the occurrence available in All tasks. Completed includes finished projects. [Action eligibility](../core/src/task_view/actions.rs) describes selectable rows, edits, reminders, restore and reorder boundaries. The write path still enforces permissions and current preconditions.

The host retains per-view settings and selection by ID, supplies checked slots until navigation or a focus change, and handles input and drawing. Compare [shared fixture cases](../core/tests/task_view.rs) with the [Rune checks](../desktop/src/tests.rs) through [VIEW-01 to VIEW-04](CLIENT_PARITY.md#behavior-vectors).

**Task command offers.** [TaskProjection](../core/src/offers.rs) borrows an authorized task and derives its disposition and typed offers using the audience and decision time. Active, Next, manual Maybe later, automatic shelving, dropped and completed are distinct. Assignment, reminders, attention and placement remain separate. The owner’s Next control can select a restore bound to the displayed drop ID. A direct SetNext on that drop still fails. Completed tasks can receive notes and activity acknowledgements. An owner can issue ReopenTask with the completed revision and placement from the retained row. Refuse a stale revision, a closed project or a non-owner. Restore the prior disposition and schedule with a fresh reminder version and release the frozen assignment name. Keep result entries as history. [Schema 36](../core/src/036.sql) selects only the latest completion for a currently completed task, so completing it again cannot duplicate rows.

[Selection offers](../core/src/task_view/actions.rs) share the reviewed targets. Before submission compare the selected IDs and use the bound drop ID, revision or location for each action. Owner management projections bind invitation scope, client revision and device peer. [Conflict offers](../core/src/conflicts.rs) allow keeping the confirmed state and expose replacement only when the visible editable title matches the confirmed title.

A command returns its admission and refresh hints. Scoped agent writes can include a fresh task through the same grant. Desktop uses its existing local refresh or snapshot to obtain the next offers. Preserve the original inputs on retry, including expected title, revision, Next state or reminder version as applicable. Offers stay out of storage and replication. A stale offer requires review. [MCP](../server/README.md#delegation-contract) uses the same builders for scoped task commands. [Access](../core/src/agents.rs) checks the exact registration, identity and available scope at discovery and invocation. The launch configuration can further limit edits.

**Desktop ordering.** [Schema 36](../core/src/036.sql) stores per-installation sort preferences separately from the replicated task and sidebar positions. [View ordering](../core/src/sorting.rs) uses creation sequence to break timestamp ties and initialize project and Maybe Later ranks. Sidebar ranks start in name order and include closed projects so reopening preserves their slots. Date created and Updated leave stored ranks intact. The desktop applies grouping after sorting and reinserts checked rows for the current visit.

`ReorderView` binds stable source and anchor IDs, placement, view and sort mode. A single source retains its string encoding. A selection uses an array of distinct task IDs in display order so an older reader cannot interpret it as a single move. Remove all sources and insert them together beside the unselected anchor. Reject the entire operation if any member is missing, outside the grant or in a different section. An empty visible list means the whole view. The writer reconstructs a date sort from current facts when applying an unfiltered drag. With filters, area focus, a collapsed section or project-only access the command names the visible IDs in display order. Custom moves use the current ranks of those IDs. The [slot planner](../core/src/order.rs) preserves hidden slots. Saving Custom on the originating installation, writing the changed ranks, recording the operation and queuing an offline request share a transaction. Reordering changes neither task revisions nor attention. The authority rechecks membership, group boundaries and access before accepting a move.

### Reminders and attention

[SetReminder](../core/src/edit.rs) replaces one pending occurrence on an open task. Save the initial reminder with capture. Check the displayed version before replacing, clearing or acknowledging it. Day-only reminders surface without notification. Dismiss preserves Next, while Make Next explicitly selects it.

**S16 DeliverReminder.** Attention owns a local delivery receipt keyed by task and reminder version. The [desktop worker](../desktop/src/notifications.rs) checks permission at startup and on each clock tick. With permission it scans up to 32 due timed occurrences in time and ID order. The [owner-only operation](../core/src/reminders.rs) takes a write lock and rechecks the open task, occurrence, time and prior attempt. On acceptance it commits an attempt with a unique notification ID before returning the title and ID to the posting host. Only that caller may post. A clear, completion or replacement that wins before acceptance blocks the old attempt. Already dispatched alerts can still arrive.

A missing receipt means pending. An attempt starts uncertain, including interruption before posting. Only a matching Notification Center listing or click confirms delivery. Silence, rejection and restart never trigger an automatic repost. The owner can choose a new time. Late evidence updates only the old receipt. Delivery leaves activity, task revision, Next membership and acknowledgment unchanged. Hard deletion cascades to local receipts. The app must run for dispatch. Native delivery, permission behavior and daylight-saving transitions require device checks.

[Native reminder reconciliation](../core/src/reminders.rs) keeps withdrawals pending across unavailable or denied observations. Desktop requests removal and checks the delivered list again. Only observed absence after a removal request settles an obsolete receipt. A still-visible obsolete identifier needs another withdrawal.

**Implemented edit rules.** SetNext specifies the desired flag on open work. Standalone CompleteTask clears Next and accepts intervening edits. An optional linked result requires matching revision and Next state and commits with completion. Completed joins that result by task ID. RenameTask on open work compares the expected title, preserves unrelated changes and returns the current title on divergence. The editor retains the proposal until cancellation or explicit replacement. Local title lookup queries committed rows, including Completed, with SQLite's built-in lowercase comparison. The desktop refreshes open and completed lists after writes. Network projections remain planned.

[Editor checkpoints](../core/src/edit_draft.rs) are owner-local and separate from replicated commands. Restore saved input and comparison facts together. An unchanged retry keeps its operation ID. Recovery omits admitted attempts, including a save interrupted before the checkpoint cleared. A conflicting title or note requires explicit replacement.

### SQL ownership

- Keep parameterized SQL in the capability’s persistence adapter. Give multi-table reads descriptive SQL files and map columns by name. Keep short writes beside the Rust operation that owns their transaction. Pass an open transaction to helpers that publish related facts. [Schema 36](../core/src/036.sql) is the SQLite baseline. Only an empty, unversioned database can be initialized. Owners can upgrade version 36 to [37](../core/src/037.sql) in one immediate transaction. Replica bootstrap requires an existing replica. Agent and inspection opens require version 37 and never migrate. [Schema tests](../core/tests/schema.rs) check refusal without modifying unsupported files. Keep database rows and driver types out of decisions and transport code.
- Let ordinary reads and MCP share authorized relational projections. Version the public columns independently of physical tables. Expose domain-derived values through the projection owner. Add a query fixture and a denied case whenever a relation changes.
- Keep agent reads behind scoped projections and recheck permissions on every request.
- HTTP and MCP writes call named commands only. Validation, revision checks, transaction and receipt ownership stay in one Rust operation. No transport may submit SQL to a writer.

### Injectable environment and pure decisions

The host supplies each operation with only the capabilities it needs. The application reads those capabilities and passes concrete values to a synchronous decision. Given the same facts, command and explicit inputs, the decision must return the same outcome and proposed effects. Domain code cannot read process globals, query a database, call a model, generate randomness or sleep. A simple operation can take ordinary parameters.

| Dependency | Production boundary | Controlled exercise |
| --- | --- | --- |
| Authoritative time | Sample the deciding installation’s time once per decision. Supply relevant calendar settings explicitly. Device timestamps may describe capture but cannot start retention. | Advance a virtual decision clock while a device clock stays behind. |
| Elapsed time and scheduling | Use a monotonic clock for in-process deadlines and backoff. The host owns wakeups. Reconstruct pending work from durable facts after restart. | Advance a virtual scheduler without sleeping. Move wall time independently of retry timers. |
| Identity and context | Authenticate at the edge. Supply the actor, current grants, request and trace IDs, cancellation and deadline. Deny access when required facts are missing. | Use scoped test credentials and revoke access between read and commit. |
| IDs and randomness | Preserve caller operation IDs on retry. Supply fresh IDs where needed and explicit random draws for Rediscover over a stable candidate order. | Supply a fixed ID sequence and recorded draws. Verify the same selection on replay. |
| Storage and external work | Supply scoped reads, transactional commits and specific delivery capabilities separately. | Use an isolated store for commit checks. Script delivery failures without contacting providers. |

**Decision and execution.** Declare each operation’s inputs, required capabilities, success and expected failures. A pure step folds facts and intent into a refusal or a proposed change with typed effects. The host unfolds that decision into bounded work. Validate current facts at commit, persist accepted changes and required follow-up work together, then feed external results back as explicit inputs. Bound attempts and elapsed time. Cancellation stops response delivery. Report an uncertain write as unknown at the deadline and reconcile by operation ID.

**Edit decisions.** [Task and note effects](../core/src/edit_effects.rs) take the displayed intent, current record or existence facts and decision time where needed. The SQLite executor and project replica preview use the same decisions. A satisfied title or schedule leaves activity unchanged. Corrections retain revision history even when the normalized body is unchanged. Only changed text resets the parent task’s inactivity clock.

[Task edit rules](../core/src/edit.rs) supply the same state and time checks to offers and execution. Scoped agent tools additionally restrict edit kinds. Execution checks the bound title, version or other precondition against live facts after resolving retries. A prior drop state comes from one task effect for SQL and project previews. Both paths also check the same reviewed deletion scope.

[Review](../core/src/rediscover.rs) chooses a window from supplied candidates and draws, then resolves commands against the current window. [Conflict resolution](../core/src/conflicts.rs) plans a replacement before changing the disputed operation. These decisions leave storage, scheduling and host feedback to their executors. See [Phase A coverage](PROJECTION_PLAN.md#a--functional-core) for the other decision owners.

[Task](../core/src/edit.rs) and [note](../core/src/notes.rs) executors read the prior receipt inside the write transaction. Verify actor, command kind, version, intent and target before replay. A correction identifies its note in the intent. For fresh writes, the host supplies calendar validation and storage facts and commits changes, activity and receipts together. [EDIT-01](CLIENT_PARITY.md#verify-transactional-edits) injects a late storage failure and checks replay after a newer edit.

### State and effect contracts

Use closed alternatives for internal states, commands and outcomes. Parse untrusted data at the adapter. Each phase carries only valid data. A dropped task carries a drop identity and prior open disposition. Represent clearing assignment explicitly. Reject impossible combinations before persistence.

Keep proposed effects inspectable before execution. For Drop, the decision specifies the disposition change, suspended reminders, applicable expiry and sync change. The transactional executor commits the related facts with the receipt. Subsequent delivery runs separately. Each effect declares a result, expected failures and required capabilities. Composition preserves ordering and propagates unhandled requirements and failures. Handling storage failure cannot silently consume a notification failure. Prefer a direct typed call for a single bounded effect.

### Interruptible work

**Draft transitions.** Each owner accepts events through one transition function per logical instance. Serialize competing inputs where order matters. Run external work outside the transition and match replies to the initiating operation or revision. Derive active work from the current phase. Restart from durable facts.

| Owner | Legal progression and recovery |
| --- | --- |
| Outbox | Queued → sending → committed or refused. A known transient failure schedules a bounded retry. Interrupted, unknown or stale-epoch attempts enter reconciliation. Persist the result before resuming, settling, blocking or holding for a choice. Never resend a confirmed operation while its projection catches up. |
| Sync | Resolve authority → snapshot or catch up → reconcile pending intent → ready. Resume from the verified route, last committed page and outstanding reconciliations. An expired cursor requires a snapshot. A generation mismatch invokes R25 recovery. |
| Rediscover | Prepared → presenting an identified item → decision queued → next prepared item or waiting for more. Persist the undecided item and pending choices across suspension. Invalidated items follow R19. |
| Local job | Scheduled → running → completed, retry scheduled or held for resolution. Track progress at safe boundaries. Recheck eligibility before resuming. Reconcile uncertain external effects before repeating them. |

A parent owns child work, deadlines, cancellation and cleanup. Cancel superseded reads by request key. Bound the wait for unresponsive work, track it until released and discard stale results. Release microphones, temporary files and connections on scope exit. Once a write enters the durable outbox, closing a screen releases the observer while the outbox retains responsibility.

### Owners

| Capability | Authoritative responsibility | Derived or local state |
| --- | --- | --- |
| Access | Authenticate actors, manage their names, evaluate current grants on every read and write, record the initiating actor | Visible actor choices and client affordances |
| Tasks | Identity, title, assignment, open disposition, completion, revision and permitted transitions | Next, active groups, counts and Completed lists |
| Organization | Project and area membership, effective scope and moves | Sidebar and grouping |
| Attention | Reminder occurrences, acknowledgment, relevant activity, settings and inactivity eligibility | Upcoming list, notification delivery and review candidates |
| Notes | Authored content, attachment references, source links, authorship and revisions | Note counts, latest note, search index |
| Seen activity | Owner’s acknowledged activity per task | Unseen markers and filtered lists |
| Synchronization | Authority succession, operation receipts and ordered change positions | Sync owns verified routing, the replica, cursor and reconciliation. Outbox owns pending commands and delivery. |

Package boundaries remain open. The client owns unsent intent until resolved. The deciding installation owns accepted facts. Only the Tasks capability changes task disposition, including changes requested by attention policies or agents.

Represent task disposition with explicit alternatives such as Active, Next, Maybe later, Completed and Dropped. Permanent deletion removes content from the live model. Reminders can coexist with Next. Explicit shelving clears them. Decide Waiting semantics before adding another state. Derive project sections from one shared membership rule. Use a stable tie-breaker for equal sort keys. Keep ordering in All tasks independent of the Next flag.

### Organization (R4)

[Organization](../core/src/organization.rs) owns stable area and project IDs. Check the destination inside the write transaction. Bind capture retries to the original destination. Moves carry notes and preserve Next. Close a project only when its remaining work permits closure. Compare exact membership before detaching records on area deletion.

**DeleteTask and DeleteNote.** [Schema 36](../core/src/036.sql) reserves deleted task and note IDs. The [local deletion commands](../core/src/deletion.rs) require the owner. DeleteTask binds the task revision and the sorted IDs and revisions of all linked notes. DeleteNote binds a single note revision. An immediate transaction checks the preview, removes the reviewed content and corrections, clears affected activity text, redacts prior receipt payloads and commits deletion evidence. Task deletion also removes order and review state. Note deletion preserves task completion and its original sequence. Matching deletion retries return the same sequence. Redacted writes cannot replay their content. This covers live SQLite records only. Backup erasure, physical media sanitization and replica propagation remain outside the local trial.

**Selection and bulk changes.** [Rune](../desktop/src/bulk.rs) owns one selection for the current task or note list. The set of IDs determines whether Rune shows an individual record or the [bulk inspector](../desktop/src/views/bulk.rs). Focus tracks keyboard movement independently of membership. A fixed anchor and the current endpoint define a reversible range in display order. Additive ranges retain the original set of picks. Filtering prunes hidden IDs from both sets and repairs focus and the anchor. Navigation clears the selection. A task appearing twice in Next receives one command. The worker submits individual typed commands with separate operation IDs through `update_many` or `delete_many` in one immediate SQLite transaction. The same per-item checks and receipts apply as for single writes. A conflict on any item rolls back every new write. Delete freezes the selected revisions and linked note IDs and revisions before confirmation. Refresh and review again after a refusal. Selection alone never records activity.

### Notes and review (R6, R13, R14)

[Schema 36](../core/src/036.sql) adds filing to existing note records. A legacy standalone entry uses its own ID as its topic. Replies retain the topic ID even if the original entry goes away. Project updates use the project ID in a distinct subject type. Project task grants never include independent or direct project notes. Converting a topic to a task makes its entries task history subject to the normal task grants.

[Conversion](../core/src/conversion.rs) runs in the same transaction as its operation receipt. A reference keeps the original task as a history anchor outside task projections. The only remaining task edits allowed on this anchor acknowledge review. A title-only reference uses its conversion event for display and search. No append or completion event is emitted. Replacing the reminder version triggers notification withdrawal. Undo compares the original snapshot, refuses an elapsed reminder and restores the prior disposition. A fresh conversion to work applies normal inheritance. Owner replicas track filing, history anchors and original standalone append identities in the owner snapshot. Check the [owner cases](../core/src/owner_cases.rs) for offline restart, retry, stale edits, project closure and access boundaries.

The [conversation projection](../core/src/task_view/conversations.rs) groups area-scoped records in descending sequence order. The first surviving entry determines creation order. Last updated uses the latest append or body-changing correction on surviving entries. Keep each entry in its original chronological position. Apply entry filters after ordering, with the parent task supplying current project and status. The Mac keeps ordering local to Notes. [Copy formatting](../core/src/copy.rs) consumes scoped records in memory. The [desktop adapter](../desktop/src/copy.rs) resolves selection against displayed projections, checks completeness and requests a clipboard write. Neither operation submits a library command.

[AppendNote](../core/src/notes.rs) accepts nonblank text and optional ordered source strings. The local owner can append to an existing open or completed task, or omit the parent. The transaction records note revision one and the receipt together. Independent appends leave task revision, disposition and order unchanged. The same operation must match the original actor, note ID, task ID, text and sources. A retry returns the original receipt. A missing parent or reused note identity fails without creating a note.

**S06 CorrectNote.** [Schema 36](../core/src/036.sql) preserves note IDs and stores the preceding body with each correction. The note revision guards replacement. Search, task detail and Completed read the current body while the original author, time, references and task link remain stable. A rejected editor keeps its text and receives the current body and revision. Explicit replacement starts a fresh operation.

**S07 PutBack.** [Task edits](../core/src/edit.rs) require a matching task revision and Next membership. A successful transaction clears Next and optionally inserts one note under the reserved `putback:` prefix. All order stays unchanged. The desktop uses separate AppendNote, SetNext and CompleteTask operations. The core retains combined writes for compatibility. Task projections derive the local creation date from the original capture timestamp.

**Activity reads.** The [task activity query](../core/src/activity.sql) projects retained changes in descending sequence order. The owner’s unseen read starts from review records and returns each task’s changes in submission order. History and the dedicated Activity search group include effective task transitions and linked notes. Resolve current filing for area scope and reconstruct note versions from retained corrections. Exclude redacted content, no-ops, ordering and acknowledgement records. No new write, index or migration is required. [Projection tests](../core/tests/activity.rs) check scope, access, historical text, deletion and seen boundaries. [Desktop tests](../desktop/src/tests.rs) check grouping, preview, navigation and a concurrent append during acknowledgement.

**S09 AcknowledgeActivity and AcknowledgeEvent.** [Schema 36](../core/src/036.sql) and the [review projection](../core/src/activity.rs) retain visible local agent changes by sequence, including the text as it was when submitted. The trusted host supplies actor identity. The desktop runs as owner. The example and tests supply a local agent without exposing a transport. Owner writes, reads, reordering and acknowledgments add no review items. The owner can acknowledge through a reviewable sequence on that task, including in Completed. The transaction takes the greater of the previous and supplied positions without advancing task revision. For one update, the owner submits `AcknowledgeEvent` with its exact sequence. Validate that the event is reviewable on this task and has not been redacted. The change ledger records the target in the intent. Unseen activity excludes individually acknowledged sequences as well as those covered by the task position. The inspector joins activity to notes by creation sequence. Project snapshots carry individual positions above the task position in `seen_events`, defaulting to empty for older snapshots. Full owner copies replicate the ledger. Both peers need support for the new command to sync individual acknowledgments.

For Mark all seen, the desktop snapshots the latest unseen sequence per task in the selected feed scope and submits those acknowledgements together through `update_many`. Failure rolls back the batch. Later arrivals remain unseen.

**Task notes.** Appending a note preserves task status. Completion can carry a result. Verify both through the [client cases](CLIENT_PARITY.md#behavior-vectors).

| Question | Evidence |
| --- | --- |
| What did someone contribute? | Authored notes, with actor and source. Count notes directly. Text alone cannot establish work performed. |
| What changed? | Visible changes such as a note, correction, reassignment or completion, ordered by the deciding installation. Exclude background maintenance. |
| What has the owner reviewed? | Per-task acknowledgment through the last update included in a batch, plus individually acknowledged events above that position. Advance monotonically across devices. A sync cursor only proves delivery. |
| What should resurface? | Reminder occurrences and the separate inactivity policy. Reading, indexing and acknowledging changes do not constitute a work session. |

A client that showed change 12 can acknowledge through 12 even if change 13 arrived meanwhile. A stale offline acknowledgment of 10 cannot move the position back. Suppress the owner’s own direct edits as new indicators without skipping older unseen changes. Separate headless credentials from personal review authority. Neither polling nor seen acknowledgments should generate fresh review activity. Pending review must survive sync snapshot replacement. Retention of reviewable changes needs a policy independent of short-lived sync history.

### Effect recovery

Persist effect intent before dispatch. Reconcile unknown outcomes before repeating external work. A restored checkpoint and retained tail must make the same decisions and produce the same effects as full replay with identical facts and inputs.

### Rapid rediscovery (R19)

The [core](../core/src/rediscover.rs) prepares up to twelve tasks per area or Everything. The [eligibility query](../core/src/review_eligible.sql) excludes Next, reminders, completed and dropped tasks and closed projects. An empty Next in that scope at preparation time admits active work for the whole round. Otherwise the [inactivity cutoff](../core/src/inactivity.rs) applies to active tasks. Maybe Later qualifies in both cases. The [candidate query](../core/src/review_candidates.sql) favors less recently reviewed work and mixes older and random choices within each group.

The [window projection](../core/src/review_current.sql) returns all eligible undecided items in saved order. The first remains available as `current` for existing callers. [Desktop Review](../desktop/src/review.rs) shows five at a time. Selection, Shuffle and Show others are local presentation choices. They never update activity or review history. Reopening the library restores the saved set and its decisions.

`DecideReviewItem` checks the window token, membership, task revision and activity sequence in the same transaction. Keep records interest. Drop uses the ordinary revision-checked drop operation. SendToNext uses SetNext and saves the prior shelving flags and inactivity time. `UndoReviewDecision` checks the last operation in this scope. `ReturnReviewPick` can also reverse an earlier pick in this window. Both reject a pick whose task revision or activity changed after selection. A successful return restores its prior disposition and inactivity time. Retries with identical arguments return the saved receipt. Reusing the ID with different arguments fails.

[Schema 36](../core/src/036.sql) preserves earlier review receipts and windows. Older windows retain the narrower eligibility rule until refreshed. Upgrade the main device and paired clients together before sending new review decisions. The [owner replica tests](../core/src/owner_cases.rs) exercise prepared draws, offline picks, restart, delivery and reversal. Exhausted replicas wait for the main device to refill the window. A queued decision following a rejected one can rebind its window token only while unsent. The original task and revision checks still apply. [Core tests](../core/tests/rediscover.rs) cover stale decisions, retry and undo.

### Drop, restore and deletion (R20)

The deciding installation owns eligibility and time. On explicit Drop, atomically retain the preceding disposition and reminder information, record the actor and accepted drop time, suspend reminder delivery and publish the change. Pending delivery workers recheck eligibility. A retry must not restart the retention clock. Restore cancels expiry and removes the item from the dropped set. A new drop starts a new interval. Never disables scheduled deletion of dropped tasks. Explicit permanent deletion requires separate authority from ordinary edits.

**S21 DropTask.** In Phase 0 the local owner sends a version 1 [task update](../core/src/edit.rs) with an operation ID, task ID and exact task revision. Only an open task can move to Dropped. Refresh after a conflict. The operation ID identifies this drop. Its ordered change records actor and decision time. The [current drop](../core/src/036.sql) retains the prior disposition and reminder in the same transaction. No expiry means Never. Hide the task from open counts, ordering operations, inactivity and pending review. Keep its notes, search result, ordering slots and unseen position. Clearing a timed reminder queues withdrawal of any posted notification.

**S22 RestoreTask.** The owner sends a version 2 update naming the task, current drop ID and explicit make_next choice. A different or absent drop is stale. The receipt compares both the version and destination. Reusing a version 1 operation ID conflicts and leaves the earlier decision intact. [Restore](../core/src/retention.rs) removes the drop and its expiry, returns the task to active work and resumes any reminder with a fresh version. Clearing the X or choosing Restore leaves Next off. The arrow, Next switch and Command-Up select Next in the same transaction. Previous placement is historical information. An overdue timed reminder becomes eligible immediately. Keep current filing unless the project closed, in which case use its current area or leave the task unfiled. Pending review becomes visible again. Both commands can preview list movement. Replaying an accepted operation returns its original sequence and revision without repeating the transition.

**S23 SetRetention and S25 ExpireDrop.** [Retention](../core/src/retention.rs) defaults to Never. Each enabled day is 24 elapsed hours from the accepted drop. Preview binds the policy revision, current drop IDs, task revisions, proposed deadlines, due set and linked note revisions. Compare again in an immediate transaction before storing the policy and updating all deadlines. Save inactivity edits in that transaction too. A mismatch rolls back the whole save. [Local sweeps](../desktop/src/inactivity.rs) run on startup and periodically, selecting at most 64 due drops. Recheck the current drop, revision, policy and calculated expiry under the write lock and use the [owner deletion path](../core/src/deletion.rs). Restore removes the deadline. Re-dropping starts a fresh one. [Retention tests](../core/tests/retention.rs) cover replay, stale confirmation, restart, off, restoration and cleanup.

Desktop [retention settings](../desktop/src/preferences.rs) associate a preview with the exact proposed policy, including both retention periods and the saved revision. Editing the rules invalidates the preview. A delayed response for different settings cannot authorize a save. Core still checks the affected rows at confirmation.

**Completed task cleanup (R20, R28).** Schema 33 adds a nullable completed interval to the shared retention policy. Upgrade the authority and owner clients before enabling it. Older drop-only requests preserve the completed interval. For a changed, enabled interval, SetRetention binds completed task IDs, revisions, completion times, due membership and linked note revisions to the same confirmation. A new note or a deadline crossed during review invalidates the save. Only the authority runs [maintenance](../core/src/maintenance.rs). In the remaining batch after drops, select tasks completed at or before the supplied time minus the configured number of 24-hour days. Read current linked notes and delete through the owner path in the same transaction. A replica can queue the policy offline and receives deletions through sync. See [replica cases](../core/src/owner_cases.rs).

Use one deletion path for explicit removal and expiration. Determine which notes and attachments are exclusively owned, shared or retained independently. Block automatic removal when ownership or the retention decision is unresolved. Recheck the deletion scope after confirmation. Remove access through API, MCP SQL, search, history and derived views at commit. Invalidate affected caches. Track physical cleanup of unreferenced files separately.

Propagate a content-free deletion marker through sync. Remove local records, index hits and cached assets on receipt. Reject stale writes that would resurrect a deleted item. Reconcile conflicting drafts explicitly. Require a fresh authorized snapshot when a cursor predates retained markers. A disconnected replica cannot be erased immediately. Define backup expiry, restore-time deletion reconciliation and behavior for exported copies separately from live deletion.

### Two client machines (R22)

**Foundation for replication.** Build Outbox and Sync as independent Rust state machines before connecting installations. Sync handles incoming changes and reconciliation. Outbox is the sole sender of replication requests, including reads. Desktop, headless and MCP callers share these machines. Standalone libraries still commit locally with networking off. Pairing setup and incoming MCP calls have separate boundaries.

#### Local application boundary

Task, note, organization and attention decisions take intent and supplied facts and return a decision with typed effects. They have no concept of peers, routes, epochs, transport, delivery retries or connectivity. A caller submits `AppendNote` and reads the local task projection through the same API on either installation. Ordinary screens and MCP tools may show save status and resolution choices. Only explicit device management needs the topology.

| Boundary | Responsibility |
| --- | --- |
| Local command execution | Resolve the actor and local scope. At the SQLite commit boundary, check the role and epoch for authoritative writes and shared jobs. For pending edits, atomically persist the command, dependencies and allowed local effects before reporting a save. |
| Local projections | Combine confirmed facts with pending intent once per installation. Use that same view for subsequent commands, search, counts, desktop and all authorized MCP sessions. Apply each caller’s access. Never keep the only preview in one client or session. |
| Replication | Sync and Outbox exchange typed events and effect requests. Sync uses the owning domain’s conflict rules. Only the host adapter executes network I/O, persists transitions and schedules wakeups. No machine reads a clock, opens a socket or sleeps inside a decision. |

For example, with the Mac unreachable, one Linux agent captures a task and a second authorized agent finds it and appends a note. Their commands retain separate actors. Queue the append behind the pending capture. If capture is refused, preserve the note for resolution and continue unrelated work. If accepted, reconcile both changes without executing the original task effects again. Authority placement changes confirmation and propagation latency while both agents keep the same local workflow.

#### Machine responsibilities

| Machine | Responsibility | Handoff |
| --- | --- | --- |
| Outbox | Own durable outgoing intent, dependencies, dispatch, attempts, deadlines, backoff and delivery outcomes. | Accept commands and Sync requests. Return correlated results to Sync. Hold uncertain operations until reconciliation decides their next step. |
| Sync | Own the verified authority route and epoch, history generation, confirmed replica, coverage, cursor and visible projection with pending edits. | Request work through Outbox. Apply authoritative facts, compare pending intent under the domain rules and return settlement, retry, conflict or access decisions. |

Give each machine a pure transition from state and an input event to new state and typed effects. The host commits related state changes together and executes effects outside the decision. Persist a handoff or commit both sides atomically so a crash cannot strand a request. Correlate results with the originating operation and attempt. A late response must never roll back a newer route, receipt or projection.

For example, search SQLite immediately. If the user requests more results, sync submits a scoped search through the outbox. Sync discards a late answer for a superseded query. The same transport boundary covers snapshot pulls, change pages, receipt checks, sync credential refresh and replicated attachment transfer. Optional model adapters own their separate requests.

#### Reconciling a stale epoch

An epoch identifies the authorized writer. A record revision protects an edit. The history generation identifies the database history. Keep route and epoch on the delivery attempt, separate from the immutable logical command.

1. The receiving installation checks its role and epoch inside the write transaction. Reject a stale attempt with `StaleEpoch` before effects. This says nothing about an earlier attempt whose reply was lost.
2. Outbox retains the original command, marks it awaiting reconciliation and stops ordinary delivery to the stale route. Sync requests succession evidence through Outbox and verifies the [handoff](#authority-transfer) before switching routes. A redirect alone grants no authority. Keep accepting eligible local edits while proof is unavailable.
3. Sync checks the history generation and current grants, catches up and looks up the original receipt through Outbox. A changed generation enters [restore recovery](#backup-and-recovery-r25). Recovery reads can run while writes wait.
4. Use the evidence below to settle the operation. The authority rechecks grants and command preconditions at commit even after a successful local reconciliation.

| Evidence | Result |
| --- | --- |
| Accepted receipt or matching confirmed change | Stop delivery. Retire the preview when covered. A receipt alone cannot move the cursor. |
| Recorded terminal refusal | Stop delivery and recover the original refusal under current access. Preserve permitted input for correction and hold dependent edits. |
| Proven absent in the same retained history and still applicable | Requeue with the verified route and epoch. Preserve actor, operation ID, version, payload and original preconditions. |
| Incompatible underlying edit | Preserve the draft and show the authorized current version. Hold only dependent work. A revised choice gets fresh preconditions and a new operation ID. |
| Access revoked | Deny delivery and protected recovery reads. Apply scope removal and quarantine rules. |
| Incomplete evidence | Keep the outcome unresolved. Resume recovery without blind replay or automatic promotion. |

For example, a replica missed the transfer from Mac to Linux. A note committed on the Mac before release but its reply was lost. Linux has the receipt in its checkpoint. Recover it without appending twice. If the note was never accepted and the task has since completed, the ordinary append rule still permits it. Only a genuine conflict, such as two divergent title edits, needs a version choice.

#### Manual sync

Expose eligibility, progress, last successful exchange, pending count, conflicts and blocking reason through the library's sync projection. A click requests an immediate pass for that library. Recheck eligibility on receipt. Repeated clicks join the active pass. Reconnection and scheduled refresh use the same path. A pass can request a connectivity check but must respect explicit pauses, authentication requirements and retry limits. It creates no domain change, activity or acknowledgment.

1. Sync records the local queue boundary at the start of the pass. Pull current authorized changes through Outbox to a fixed upper bound so continuous writes cannot starve delivery. Reconcile uncertain attempts by operation ID before resending anything with an unknown outcome.
2. Outbox pushes eligible commands through the local boundary in bounded batches. Respect dependencies and fairly schedule unrelated work and recovery reads. New edits remain visible and schedule another pass. A click during background delivery never starts a second sender.
3. Sync requests changes through a fixed authority position obtained after delivery. Complete the exchange once the authorized pages through that position are applied. Report outstanding work and conflicts separately. If interrupted, show the last completed exchange and the reason progress stopped. Never report that all work is synchronized based on network reachability or an empty send queue.

**Implemented in isolation.** A host starts a [pass](../core/src/pass.rs) from the replica checkpoint. It captures the route and outstanding operation keys. `SyncPass::step` reserves at most one dispatch and records its outcome before returning progress. The host can yield between steps. `run` repeats the same step up to its dispatch budget. The host supplies the exchange outside SQLite transactions, elapsed time for retry delays and a single sender per library. Resume the pass on More. Waiting means delivery is interrupted or unavailable. After a crash call `restart_replication` and start a fresh pass from durable edits, cursor and staged parts. A completed pass reports the applied position plus separate pending, conflict, refusal and uncertain counts. An accepted edit still counts as pending until the local cursor covers it. [Settings](../desktop/src/views/preferences.rs) reads these counts through the owner-only `replica_status` query. It makes no network call.

[Shared health](../core/src/pass.rs) marks a completed pass with conflicts, refusals or uncertain outcomes as failed, even with other pending work. Pending alone means unsynced. Only a clean completed pass earns synced status. A local status read can invalidate that result. The [worker](../sync/src/worker.rs) checks for stop between exchanges during watch. The Mac owns transport state, last completed pass time and spinner timing.

Use [start_replication_pass](../core/src/store.rs) for workers. An unchanged exchange reads dispatch metadata and edits without hydrating the base. A receipt that affects a visible preview reloads the base for reconciliation. The [watcher](../sync/README.md) can renew an unchanged wait without reporting another completed pass. Its bounded local version check covers other processes.

#### Changes and receipts

The [authority](../core/src/authority.rs) selects the same affected IDs before and after a task write within its transaction. Both reads independently apply current grants. Resolve note parents before deletion and include every visible slot a reorder can rotate. Use all granted tasks for grant changes or when the scope cannot be established. Owner change positions advance independently of project materialization.

The [local ledger](../core/src/036.sql) currently combines operation identity, intent and a local sequence. Keep that history on upgrade. Start replication with a consistent authorized snapshot and a cursor at the same database position. A local sequence from a different installation cannot establish that baseline. Keep replication progress independent of [review activity](../core/src/activity.rs).

**Matching evidence.** The [authority](../core/src/authority.rs) compares the saved SHA-256 fingerprint of the serialized versioned intent, including dependencies, with each push or verification request. Project changes carry the fingerprint alongside the originating key where visible. Only a matching edit can retire its preview. A different payload under a reused key conflicts and leaves the draft available. Historical changes without a fingerprint still update canonical data. A replica regenerates obsolete key-only receipt reads from its retained intent. The authority rejects key-only requests. Keep serialized intent stable across upgrades or provide a versioned comparison before changing it.

**Proposed authority contract.** In the authority transaction, bind the library, authenticated actor and operation ID to the versioned intent and its result. Include preconditions in the intent comparison. A matching retry returns the original authorized outcome. Changed intent under the same identity fails. A receipt for an already satisfied request needs no new shared change. A mutation commits its receipt and one ordered group of changes together, regardless of whether it originated locally, remotely or through MCP.

Persist terminal domain refusals under the same operation key without publishing a change or triggering task effects. Check current access before returning any receipt. A rejected rename stays rejected even if the title later changes back. A revised choice needs a new ID. Timeouts, transient delivery failures and stale epochs describe attempts and cannot finalize the logical command.

| Read | Contract |
| --- | --- |
| Receipt | Return the outcome, affected IDs, resulting revisions and committed position where applicable. Distinguish provably absent within retained history from expired or uncertain evidence. Only a proven absence under the same history and retry guarantee permits automatic retry with the same identity. |
| Changes | Bind an opaque cursor to the library, history generation and authorized scope. Return the requested base, next cursor, fixed upper bound and ordered groups. Each group identifies the originating operation where permitted and carries canonical upserts, membership removals, ordering changes and deletion markers. Advance over filtered records without exposing their identities. |
| Snapshot | Stage bounded pages from one consistent baseline. Recheck grants before publication. Install the completed scope and its cursor together, then consume later changes. On scope loss, invalidate unauthorized cached data immediately and reject delayed pages from the former scope. |

Apply a page only against its expected base and current authorization. Discard duplicate or stale responses. Request a missing page from the durable cursor. Stage an oversized group in parts before publishing it atomically. For example, a reorder can change several ranks without changing the other tasks' revisions. An Area deletion clears affected associations and preserves the projects and tasks. Replicate the whole authorized result so readers never see half a move or a dangling Area. Never rerun the original command on receiving installations.

When incremental history expires, a replacement snapshot may already include an operation whose reply was lost. Preserve the queue. Before composing the visible view, reconcile attempted operations against receipts and the snapshot’s fixed position. Retire covered previews, retain accepted previews until later pages cover them and exclude refused operations. Reapply provably unsent intent in dependency order. If evidence has expired, isolate the uncertain input for review without duplicating it in the view or resending it. A changed generation follows [restore recovery](#backup-and-recovery-r25).

**Whole-library recovery in isolation.** [Schema 36](../core/src/036.sql) initializes the owner history floor to zero. The [authority journal](../core/src/owner_changes.rs) tracks each changed key in the allowlisted application tables while owner grants exist. The same transaction stamps the latest row or a key-only deletion marker with the committed feed position. An unchanged cursor gets a short acknowledgement. Otherwise the authority sends just the final changes since that cursor. Removing shared data can expire project history independently. Only the active authority's owner can compact the owner journal through a committed position. A missing export or expired base restarts from a snapshot. Credentials, grants, authority state, local notification attempts and queues stay out of both payloads.

The [versioned transfer](../core/src/owner_pages.rs) pins a single upper position. Each page binds its bytes to the route, dispatch attempt and continuation using SHA-256. The final digest covers the entire transfer and cursor range. These checks detect corruption and mixed replies. Authentication still belongs to the future transport. The [store](../core/src/store.rs) commits partial bytes and the next offset together. Pending local edits remain visible. Only the final verified page publishes the new cursor, canonical rows and search results together. Clean replicas patch changed keys. When reconciliation needs a rebuild, the [owner projection](../core/src/owner_sync.rs) reapplies eligible pending work over the canonical base. A restart resumes durable progress. Revocation and changes of epoch or history discard incomplete transfers.

**Owner row formats.** [The table contract](../core/src/owner_sync.rs) lists replicated columns explicitly. The [journal and replica base](../core/src/owner_changes.rs) store named JSON objects with a row version (`_v`). Only declared fields reach SQLite. An unknown version, missing declared field or mismatched key fails before publication. A null body deletes a key. The upgrade replaces journal triggers and rewrites rows while preserving positions, grants, offline edits and staged pages. Finish any frozen or staged handoff with the original build before upgrading.

[Owner pages](../core/src/owner_pages.rs) negotiate independently of SQLite. New snapshot and delta requests advertise format 2, which declares the table name, row version and column names once before the first row of each table. Values follow that header order. Readers match by name and ignore additional columns. Requests without that field get format 1 with its original ordinal and column order. Replies from older authorities use the original dispatch checksum. Continuations use the version pinned by their cursor. Keep the v1 field order frozen when extending the named format. [Page cases](../core/src/page_cases.rs) cover mixed versions, malformed rows, restart, rollback and an extra local column.

The isolated protocol limits each serialized owner dispatch and each owner page to 64 KiB including JSON escaping and metadata. Pages carry up to 24 KiB of UTF-8. Check raw frame length before decoding, as in `OwnerPage::decode`. A replica reserves room for the largest retry number before accepting a command. An oversized command returns `PayloadTooLarge` and rolls back its local batch. Direct authority writes remain available. A serialized snapshot or delta over 16 MiB cannot transfer under this version. Keep the last good projection and queued work until a smaller transfer or a compatible upgrade is available.

#### Deterministic sync simulation

| Scenario | Required result |
| --- | --- |
| Partition authority A while B and C can reach each other. Capture on B, restart it and append as a second authorized agent. Reconnect B to A, disconnect B, then reconnect C to A. | B can find and edit the pending work. C sees nothing until it pulls from A. No replica exchanges data with another replica. Both authors, one task and one note converge without simultaneous connectivity. |
| Crash B before and after local commit, including before wakeup. Crash A before and after acceptance, including before the reply or hint. Drop all hints, then duplicate and reorder commands, receipts and pages. | A failed local commit leaves no partial save. Restart and scheduled checks recover durable work without manual refresh. One accepted operation produces one change group. No stale reply regresses state. |
| Interrupt snapshot publication, page application and a multi-row reorder. Deliver a future page first. | Reopen at a complete prior or new position. No cursor gaps, partial ranks or dangling records. |
| Lose a confirmation and expire the change cursor. Replace the snapshot before and after the accepted position. Repeat with missing receipt evidence and an older restored generation. | No duplicate overlay or blind retry. Preserve unresolved drafts. Report the recovery gap and reject old-generation traffic. |
| Lose a rename conflict reply, restore the expected title and retry the original ID. Also refuse a capture with a dependent note. Keep unrelated tasks and recovery reads arriving. | The recorded conflict stands. Dependent text survives for review. Eligible unrelated writes and receipt lookups make progress even under sustained load. |
| Race append with completion, deletion or a move out of scope. Revoke an agent or device during a staged snapshot, pending send or receipt lookup. | Compatible changes survive. No resurrection, protected replay or publication after scope loss. Remove inaccessible rows and index hits on notice. Reads leave owner review unchanged. |
| Partition C, transfer A to B and crash at every durable step. Race cancellation and release, lose activation replies, replay proofs and start old jobs. Retire A and return C with a stale epoch. | At most one authority can commit or dispatch shared effects. Only A may cancel before release. After release resume the same transfer. C rejects forged routes and verifies B without A. If proof is unavailable, delivery waits safely. |

**Check after every step.** Compare durable outcomes with the submitted intents and grants in the trace. Check single authority, at most one accepted effect group per operation, no loss of acknowledged local work, atomic data and cursor updates, recoverable conflicts and access isolation. Check public reads independently of machine status.

**Check eventual progress.** Stop injecting edits and faults, restore eligible connections and grants, and fairly deliver messages and timer events within a recorded step budget. With adequate history and proof, require each replica to reach the authority’s final position for its scope. Compare authorized records, ordering, search, attribution and seen positions after restart. Every eligible command must settle. Conflicts, revocations and unknown outcomes must remain explicit without blocking independent work. Fail on a stalled queue or budget exhaustion.

### Optimistic reconciliation (R23)

The visible [local projection](#local-application-boundary) combines the latest confirmed projection with outstanding intent in dependency order. Sync owns this composition. Outbox owns delivery. The command contract specifies which effects can appear after local persistence and which must wait for confirmation.

| Presentation | After local persistence | Example |
| --- | --- | --- |
| Optimistic | Preview the predictable, reversible change immediately. | Set Next, append a note or swipe Drop. |
| Confirmed | Show the request as pending. Wait for authoritative evidence before displaying the effect. | Permanent deletion. |

**Proposed protocol**

1. Persist the command, operation ID and any permitted preview in local views and search in one transaction. Render immediately after local success. Reconstruct the pending display after restart.
2. Correlate receipts and projection changes by operation ID and revision. Apply newer confirmed data as it arrives. Retire a preview when its committed change is covered, even if the change feed arrives first. A late receipt cannot replace newer data or clear a different operation.
3. When the authority accepts a command with a different result, use its canonical values. On refusal remove only that preview, refresh affected projections and reapply still-valid pending intent. Hold dependent commands that need a new decision and preserve drafts for resolution. Never restore a whole previous snapshot over newer work.
4. For unknown outcomes retain pending intent and reconcile through the outbox. A timeout alone cannot justify rollback or a new operation ID.

### Command-specific conflict resolution (R24)

The deciding installation checks current access, identifies retries by actor and operation ID, then evaluates new intent against current facts. A revision mismatch signals intervening work. Each command specifies which facts must still match, which changes can coexist and which result needs a new decision. Device clocks and arrival order alone cannot decide intent.

**Task rename conflicts.** The [shared resolver](../core/src/conflicts.rs) reads the proposed title from the original command and the main title from the last confirmed project or whole-library snapshot. Keeping the main version retires the dispute. A replacement checks the reviewed title again and queues a new operation through the replica’s existing write path in the same transaction. Failure leaves the dispute available after restart. [Regression cases](../core/src/owner_cases.rs) cover both scopes and choices.

**Draft rules.** Check preconditions and persist the outcome in the same transaction as any effects. Apply these rules through every adapter, including offline replay.

| Concurrent intent | Proposed authority decision |
| --- | --- |
| Append note with another append, rename or completion | Accept distinct notes once each while the target exists and permits notes. Preserve the title and disposition. A standalone completion can tolerate an intervening append. |
| CorrectNote against another correction | Compare the note revision. Preserve the draft and require an explicit choice on divergence. |
| AcknowledgeEvent on the middle update | Leave both neighbors unseen across retry, restart and sync. Reject an agent request or a sequence from another task. |
| AcknowledgeActivity while another update arrives | Advance only through the supplied position on that task. Older positions cannot undo review. |
| Rename or set assignment | Compare the field with its expected value or field revision. Preserve unrelated edits. Repeating a direct assignment to the same handle creates no new assignment event. Reject agent defaults and multi-task agent assignments atomically. For divergent edits to the same field, return the authorized current value and preserve the proposed value for resolution. |
| CreateArea or CreateProject | Replay matching intent. Reject a missing parent, a duplicate name in the same category or reuse of an operation for different intent. |
| RenameArea or DeleteArea | Replay matching receipts first. Refuse stale names and duplicate rename targets. On a membership mismatch reject deletion and refresh the preview. A deleted area cannot receive later moves or captures. |
| CloseProject with capture or MoveTask | If the task arrives first, refuse completion. If completion wins, reject new placement and area changes. A retry of the original operation returns the same receipt and time. |
| SetProjectArea with another move | Require the current parent to match. Refuse a missing destination. Replaying the first receipt cannot reverse a subsequent move. |
| SetTaskArea with SetProjectArea | Require an owner edit, a matching task revision and a project without an area or no project. Reject stale picker saves if the project gains an area. If the task edit wins first, assigning the project area clears its direct area in the same transaction. [Organization tests](../core/tests/organization.rs) exercise both orders and replay. |
| MoveTask with another edit | Require open work, current authority, a matching source and a valid destination. Preserve unrelated edits. Reject a stale source and refresh the task. |
| ReorderView during sync | Rebase an unfiltered move on the current sort and anchor. Reject missing visible IDs, cross-section endpoints and scope changes. Keep the device preference local. A failed admission rolls back ranks and preference together. |
| Reorder with another edit | Use the current anchor position. Preserve unrelated edits. Refuse if either task left the named list, the anchor is the moving task or the list is Completed. A repeated operation returns its receipt without moving again. |
| SetMaybeLater against a reminder change | Require the current task revision. Reject stale manual shelving and prevent automatic shelving while an unresolved reminder exists. |
| DeliverReminder against a replacement or another worker | Recheck the occurrence inside the transaction. Only the first committed attempt returns a posting effect. Never reuse confirmation across versions. |
| ApplyInactivity and a new edit | Recheck task and policy revisions, activity sequence and action. Reject stale candidates, including a linked note saved in the same millisecond. Retry of an applied move must spare a restored task. |
| SetInactivityPolicy and concurrent settings | Require the reviewed policy revision. An exact retry returns the original receipt. A different edit from the same revision must refresh. |
| AcknowledgeReminder and replacement | Only the displayed, surfaced version can settle. Reject stale attempts in either order. Replaying a committed operation returns the same receipt without touching a newer occurrence. |
| SetReminder and another edit | Accept unrelated changes on open work. Reject a stale reminder version even after a clear. Refresh before editing again. Completion cancels pending work and rejects later schedules. Matching retries return the original receipt. |
| Set Next and complete | Completion stands in either order. Complete an otherwise eligible open task even if Next changed. Refuse a late promotion of completed work. |
| Drop and complete | Refuse Drop after completion. If Drop committed first, preserve the completion request for explicit resolution while the task is recoverable. Whether to allow completion to supersede that Drop automatically remains open. |
| Put back or complete with a note | Require the expected task revision and disposition. On conflict apply neither change. Preserve the text and offer a separate append when permitted. |
| Restore and a later Drop | Match the original drop ID. An old Restore cannot cancel a new retention interval. |
| DeleteTask or DeleteNote | Reject stale task or note revisions and changed linked note sets. Refresh before confirming again. Check owner access before replay. [Deletion tests](../core/tests/deletion.rs) cover rollback, stale review, retry and ID reuse. |
| Permanent deletion and an append | If the append changes the previewed deletion scope, require fresh confirmation. If deletion committed first, refuse the append and preserve only the unsent draft where permitted. Never recreate the parent. |

A conflict response identifies the affected operation, the failed condition, current authorized facts and available actions. Clients remove the rejected preview and hold only dependent actions. A revised choice uses a new operation ID and fresh preconditions. A delivery retry keeps the original ID and payload. Run each race in both orders, including retries, and compare final projections, receipts, reminders and retention effects.

Apply the [authority transfer](#authority-transfer) checks even when a command passes its record preconditions. Assignment conveys no authority.

### Local search and replication (R18)

[Schema 36](../core/src/036.sql) creates the installation’s FTS5 index. Each search key pairs record kind with stable ID. SQLite triggers maintain text and inherited context atomically with edits and deletion. The [read projection](../core/src/search.rs) treats query terms as literal word prefixes. Its [query](../core/src/search.sql) joins current membership and state, restricts results by caller, area and category before limiting, then produces snippets for the selected rows. The desktop label Completed maps to the existing `List::History` projection. Completion results retain their note identity. [Search tests](../core/tests/search.rs) cover access changes, rollback and ranking.

The [desktop search controller](../desktop/src/search.rs) issues work on the SQLite worker and ignores obsolete responses. The [local agent](../desktop/src/bin/agent.rs) uses the same search with project access. Neither operation advances the owner’s seen position.

Proposed replication rules

- Commit a local edit, its searchable representation and its outbox operation together. A retry or index rebuild must preserve pending edits.
- Apply each incoming page, index changes and cursor atomically. Remove deleted or newly inaccessible content from local rows, snippets and indexes when the change arrives. Define offline access expiry separately. Rebuild from the effective local records if the index is lost.
- Combine FTS5 prefix matching and ranked snippets with indexed relational filters. Run bounded queries off the UI thread. Discard replies for superseded queries. Track backfill and index readiness separately from network availability.
- Return local matches first. Merge optional peer matches by stable identity, respecting revisions and pending local changes.

**Draft performance targets.** Measure p95 on representative desktop and Linux datasets, including during sync. Aim for under 10 ms for title lookup, 50 ms for full-text lookup, 100 ms from keystroke to visible results, 50 ms to open a local task and 50 ms to acknowledge a durable local capture. These are unmeasured hypotheses.

### Inactivity

The owner [automation summary](../core/src/activity.rs) reads from the same snapshot as the task list. Match removal from Next to the task revision that the inactivity sweep wrote. Read automatic shelving from the task and reminder visibility from the supplied clock. Calculate completed deadlines from the saved interval. Aggregate the most recent expiry receipts by timestamp across the whole library. Deleted tasks have no area or task detail to open.

[Mac undo](../desktop/src/undo.rs) keeps one in-memory set of inverse edits for eligible list changes. Check displayed revisions before offering it. Submit fresh operations through the existing interactive batch path, including reminder restoration after shelving. Each edit retains its normal conflict rules during sync. Review and text fields keep their own undo handling.

**S20 ApplyInactivity.** The desktop worker checks at startup, periodically while running and after a policy change. [Attention](../core/src/inactivity.rs) uses supplied decision time and the stored intervals to identify a bounded batch of candidates. Each candidate carries its task ID, revision, activity sequence, policy revision and intended action. Recheck these and the elapsed interval inside the write transaction. An automatic move changes placement and records its cause without refreshing attention. Reopening the library can resume with remaining eligible tasks. A surfaced or upcoming reminder prevents automatic shelving. Removing an explicit Next choice leaves any reminder intact.

### Persistence and portability

Use local SQLite on each installation. Treat the full-text index as rebuildable. Notes and attachments require durable storage and a consistent backup. Measure concurrent commands, query latency and replication before changing persistence.

Version persisted formats and wire contracts. Provide a portable export with a documented schema, stable IDs, project and area links, assignment, notes, authorship, reminders, timestamps and attachment files. Validate it independently of the running application. Operational recovery also needs receipts, change history and configuration.

### Resource ownership and limits

Draft policies. Set measurable limits per owner when workloads are known. Apply an overall deadline and concurrency budget around child work. Report pressure before refusing additional work where possible.

| Class and owner | Release condition and overflow policy |
| --- | --- |
| Authoritative tasks, notes and attachments — Tasks and Notes | Follow explicit deletion and retention rules. Never evict originals under storage pressure. Refuse a write that cannot be stored and keep the draft available for recovery. |
| Recovery-critical intent — client outbox | Retain commands and unsynced assets through resolution. Coalesce replaceable reads first. If durable admission fails, show that the draft is unsaved and allow copying it. Never report success or evict an earlier command. |
| Receipts and change history — Synchronization | Protect pending reconciliation. Compact history only with a snapshot recovery path. Beyond the supported retry window require reconciliation or explicit resolution. An expired key cannot silently become a new write. |
| Deletion and access evidence — installation recovery | Preserve evidence across all supported restores. Require stale devices to refresh before resuming. Keep content out of deletion markers. |
| Whole-library transfer — Sync | One pinned export per granted device and one staged download per replica, up to 16 MiB each. Replace superseded exports, invalidate on deletion and release on catch-up or revocation. Clear staged parts on publication or invalidation. |
| Derived indexes, cached files and search pages — Sync | Evict recoverable copies first. Bound page size and concurrent queries. Report partial coverage during rebuild and protect local edits. |
| Staged uploads — upload owner | Release abandoned files on cancellation or expiry after checking live references. Protect material still needed for approved pending commands. Bound size before accepting an upload. |

### Backup and recovery (R25)

**Proposed procedure.** Recover an independent library locally. For shared recovery, isolate restored copies. A backup cannot confer authority. Verify the latest handoff evidence independently and fence every possible prior writer and pending activation before authorizing a replacement at a higher epoch. If that cannot be established, keep shared writes disabled. An ordinary restart keeps its history. Replacing the database with an older copy changes the history. Sync does not replace backup.

1. **Back up consistently.** Automate encrypted snapshots away from the installation. Capture a consistent database point including receipts, pending effects, deletion markers and settings. Pin the referenced attachment versions until copied. Record snapshot time, schema version and file checksums in a manifest. Verify the stored copy before reporting success. Keep recovery keys accessible independently of the host.
2. **Restore in isolation.** Stop the former instance and keep clients, agents, reminder delivery and purge jobs disconnected. Restore onto a clean store. Check integrity, migrations, record links and attachment checksums. Reconcile later deletions and revoked access from independently retained evidence before exposing data or rebuilding search. If evidence is incomplete, keep affected data isolated for owner review. Review uncertain external deliveries before resuming jobs.
3. **Identify the new history.** Give the restored store a fresh opaque sync generation before reopening. Include it in snapshots, cursors and write preconditions. Reject old-generation writes before effects and discard delayed responses from the previous history. A generation identifies a database history and grants no writer authority. A normal restart keeps the same generation.
4. **Reconnect safely.** On mismatch pause ordinary delivery for that history. Keep recovery reads available through the outbox. Preserve drafts, queued commands and evidence of later acknowledged changes before replacing the cache. Sync a fresh authorized snapshot and rebuild local search. Compare surviving evidence with recovered records. Flag missing confirmed work for review without silently uploading an old replica.
5. **Reconcile pending work.** Match surviving receipts by actor, operation ID and payload. Retire covered changes. Revalidate provably unsent intent against the new snapshot before delivery. A missing receipt after rollback leaves a previously attempted operation uncertain. Check stable record IDs and available evidence before retrying. Hold unresolved effects for a decision and let unrelated work proceed.

For example, a paired Mac had synced through change 150 and still has an unsent capture. The restored authority ends at 120. Even if it has since reached 160, the old cursor is invalid. Refresh the replica, keep the capture and report the potential gap after 120. An acknowledged note missing from the restored store may be recoverable from the Mac. Verify deletion history and access before offering recovery.

**Open decisions.** Set acceptable data loss and downtime before choosing the schedule. Decide backup expiry, independent retention of content-free deletion and access changes, key custody, failure reporting and restore drill frequency. Keep recovery evidence available for the lifetime of any backup it protects. Record the last successful backup and rehearsal, recovered timestamp and measured restore duration.

### Mechanical enforcement

Planned checks, pending implementation. Prefer visible dependencies and compiler checks where possible. Use the smallest public behavior check for guarantees that depend on runtime facts.

| Guarantee | Proposed enforcement and failure probe |
| --- | --- |
| Decisions use supplied facts | Restrict domain dependencies and check for direct system time, random, storage or network access. Verify a forbidden call fails the check. |
| Only the sync outbox sends replication requests | Restrict transport dependencies and trace peer requests, sync authentication and replicated file requests on each installation. Fail on a direct adapter send. |
| Domain decisions and ordinary callers need no remote context | Run the same command and projection cases with local execution and with delivery suspended. Supply no routing or transport capability to the domain, Rune controls or project tools. Fail on a direct dependency. |
| API and MCP share mutation authority | Allow adapters to call application operations. Restrict direct store writes. Run the same refusal and retry cases through each adapter. |
| Commands and effects have complete contracts | Check declared outcomes, recovery, preview policy and affected projections for every command. Check exhaustive effect handling and reject missing handlers or incompatible result types. |
| Shared mutations reach replicas | For every committed change to replicated facts, check the corresponding sync change and resulting projection on a second replica. Refused writes produce no such change. |

When code exists, provide one fast deterministic command for applicable boundary, formatting, type and behavior checks. Record its measured baseline before proposing a budget. Keep destructive test variants, long simulations and recovery drills isolated. These checks require no general effect runtime, event store or dependency injection framework.

### Proposed verification cases

Use isolated libraries. These checks supplement the [shared laws](#shared-behavioral-laws) and [sync simulation](#deterministic-sync-simulation). See the [roadmap](ROADMAP.md) for current evidence.

| Boundary | Failure to inject | Expected result |
| --- | --- | --- |
| Access | Revoke a project during a paged read or queued write | No protected rows, counts or receipts escape after revocation. Reassignment grants nothing. |
| Commands | Lose the reply, restart, retry and then change the payload under the same operation ID | One change, the original receipt on retry and refusal of changed intent. |
| Upgrade | Load an unknown command version with pending dependencies | Preserve intent and explain what blocks delivery. |
| Storage | Fill the disk during capture | Keep the draft, report failure and preserve earlier accepted work. |
| Activity | Show change 12, receive 13, then acknowledge 12 | Change 13 remains unseen. Agent reads leave both review and inactivity untouched. |
| Attention | Edit a dormant task before a sweep or replace a reminder during dismissal | Recheck eligibility and version before acting. Preserve the new edit or reminder. |
| Review | Double-submit a decision after the next candidate appears | Affect the identified task once. Preserve later edits on undo. |
| Retention | Restore a task during expiry or add a note after deletion preview | Reject stale deletion. Recheck linked records. |
| Ordering | Move a selection across a filtered list, restart and sync | Preserve hidden slots, group membership and selection order on screen. |
| Search | Deliver an older query after a local edit | Keep current results and the offline edit. Never restore deleted snippets. |
| Transfer | Crash before and after release with outstanding work | At most one authority. Resolve pending operations against durable evidence. |
| Recovery | Restore an older backup on a clean host | Distinguish the history generation, report gaps and verify portable records without reviving grants. |
