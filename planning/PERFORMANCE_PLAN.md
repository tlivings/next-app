# Next performance and state management plan

**Phases A–E complete with focused local checks.** Continue the [shared client foundation](ROADMAP.md#phase-25--shared-client-foundation) and the [iPhone plan](IOS_PLAN.md) independently. The ordering reflects how often a path runs, how much work the code does and the consequences of getting it wrong. We have no measured ranking of latency or battery use.

## Execution order

All six Phase E items are resolved. Revisit SQLite settings or release options only when a specific workload or target shows a problem.

| Order | Replication and storage | Desktop and shared clients | Authority and agents |
| --- | --- | --- | --- |
| A · Remove repeated work | A1 Idle ticks | A2 Row lookup and rendering | A3 Shared project reads |
| B · Reduce routine work | B1 Pass state, B2 wakeups | B3 Queries, B4 refresh | B5 Publication |
| C · Share decisions | C1 Installation status | C2 Typed task offers | C3 Access, C4 MCP recovery |
| D · Protect interrupted work | D1 Transfer, D2 replay | D3 Drafts, D4 reminders | D5 Pairing and enrollment |
| E · Simplify remaining paths | E1 Transport, E2 SQLite | E3 Workspace, E4 smaller workflows | E5 Gateway and events, E6 builds |

The letters set priority. Only the dependencies called out below constrain scheduling. Keep existing command names, operation identity, durable receipts, owner approval and offline edits intact. Route owner writes through [Interactive](../core/src/interactive.rs). Keep platform controls in their hosts.

## A · Remove repeated work

- [x] **A1 · Make idle timers cheap.** [Timer probes](../core/src/store.rs) read queue status inside the command transaction. Idle ticks skip base loading and checkpoint writes. The [isolated test](../core/src/owner_cases.rs) passed with an unreadable base, zero idle writes, a late reply after timeout and restart recovery.
- [x] **A2 · Resolve visible rows once.** [Snapshot indexes](../desktop/src/home.rs) resolve task, note, project and area IDs. [Desktop rendering](../desktop/src/views.rs) shares active list matches with the inspector and computes counts and unseen flags together. Eleven Rune headless checks passed, including filtered dragging, scrolling, independent ordering and note navigation. Native frame timing remains unmeasured.
- [x] **A3 · Remove per-task reads from [authority writes](../core/src/authority.rs).** Authority reads skip project materialization without grants and use three scoped child queries per nonempty snapshot. [Focused tests](../core/src/owner_cases.rs) passed for owner-only publication, task history, acknowledgements and private-project exclusion. B5 narrows the set of tasks read.

## B · Reduce routine work

- [x] **B1 · Separate pass metadata from replicated rows.** [Pass startup](../core/src/pass.rs), route and status reads, dispatch, timers, partial owner pages and unchanged responses use [metadata](../core/src/store.rs). Real merges and decisions that can change previews keep full reconciliation. The unreadable-base case completed a pass. Crash, paging, outbox and interactive cases passed. Dispatch still commits its checkpoint atomically.
- [x] **B2 · Let idle workers sleep.** [Watcher and listener](../sync/src/worker.rs) use socket readiness and local wake signals with a 250 ms cross-process check. Quiet waits skip passes. Unsupported waits fall back to timed polling. An isolated [loopback case](../desktop/src/tests/pairing.rs) covered a quiet interval, remote and local commits, stopping, pause and revocation.
- [x] **B3 · Trim [task](../core/src/lib.rs), [note](../core/src/notes.rs) and [activity](../core/src/activity.rs) queries.** [Schema 36](../core/src/036.sql) includes partial acknowledgement and inactivity indexes plus correction lookup. An isolated 33→34 migration and query plans confirmed all three. Only History needs the extra completion join for tie ordering. [Notes](../core/src/notes.rs) use direct area resolution and skip decoding nonmatching records without sources. Token-prefix FTS cannot preserve arbitrary substring and URL matching. [Activity](../core/src/activity.rs) batches location names and formats reminder times in the query. Activity, note, search, migration and task view tests passed.
- [x] **B4 · Refresh only affected projections.** [Desktop refresh](../desktop/src/main.rs) reuses notes, closed rows, places and participants after successful Next or attention edits when the external data version matches. Attention edits reuse open rows too. Search alone no longer drains notifications. Startup, timer retries, relevant writes and external refreshes do. Nine focused Rune headless cases passed.
- [x] **B5 · Bound publication to affected records.** [Publication](../core/src/authority.rs) uses the same task IDs before and after local and replicated commands. It resolves note parents before deletion and includes visible reorder slots. Grant changes, unbounded reorders and unknown scopes retain broad reconciliation. A deliberately unreadable unrelated note proved isolation. Move, deletion, ordering, grant and upgrade cases passed.

## C · Share decisions across clients

**Typed command offers on task projections are the client contract.** Read the authorized projection, choose an offer, fill its missing inputs, submit and refresh. The command handler checks the original preconditions against current facts. See [R21](ARCHITECTURE.md#commands-and-projections-r21).

- [x] **C1 · Give installations one status projection.** [Installation status](../core/src/store.rs) validates role, transfer fields and replica scope. Sorting, desktop and CLI share it. Local handoff, CLI and both SYNC-03 cases passed. A later save clears Synced. The iOS contract is shared Rust only.
- [x] **C2 · Derive task disposition in core.** [Typed task projections](../core/src/offers.rs) bind commands to the observed target, title, revision, Next state, drop ID or reminder version. The desktop menu and Next controls consume offers. [Task view](../core/tests/task_view.rs) and retention checks passed locally, including stale rename and restore.
- [x] **C3 · Project effective agent capabilities.** [Effective access](../core/src/agents.rs) combines the exact grant, bound identity and open project. Discovery, events and invocation recheck access. The launch mode and registered routes also limit offered writes. MCP checks covered pause, reader and approved editor sessions.
- [x] **C4 · Make MCP recovery actionable.** [MCP](../server/src/tools.rs) adds state, allowed actions and typed offers to task reads, plus structured recovery on refusals. [Stdio checks](../server/tests/stdio.rs) used a discovered rename, rejected stale input and independently read the stored title.

## D · Protect interrupted work

- [x] **D1 · Build each frozen export once.** [Frozen staging](../sync/src/handoff.rs) holds one bounded export per reader and validates the grant, freeze, route, head and cursor. Dropping the reader releases it. The multipart test resumed on the same bytes and rejected reads after cancellation. Live deletion invalidation stays in place.
- [x] **D2 · Reconcile pending edits incrementally.** [Owner reconciliation](../core/src/owner_sync.rs) patches authoritative rows and resets plain pending owner renames before ordered replay. Initial sync, mentions, agent and other ambiguous previews keep the full rebuild. [Parity comparisons](../core/src/owner_cases.rs) checked unrelated and overlapping edits, search and pending status. Five rename cases passed.
- [x] **D3 · Preserve drafts across retry and conflict.** [Drafts](../core/src/edit_draft.rs) share retry identity and the local atomic checkpoint path with capture. Desktop saves title, note, thread and reminder drafts separately from replicated state. Recovery skips admitted attempts. Editor parity, delayed note and desktop draft checks passed. Conflicting text requires the Replace control.
- [x] **D4 · Reconcile reminders with each host.** [Native observations](../core/src/reminders.rs) reconcile delivery IDs with reminder versions and withdrawals. Desktop waits for observed absence after requesting removal. Unknown outcomes never auto-repost. Eight core cases and the desktop delivery check passed with simulated host evidence. No new alert host was enabled.
- [x] **D5 · Make pairing and enrollment recoverable.** [Pairing](../sync/src/pair.rs) and [agent enrollment](../core/src/invitations.rs) expose separate invitation outcomes with supplied expiry times. A saved host allows catch-up after a lost claim response. Desktop validates a ready replica before atomically selecting it. Local expiry, approval, interrupted selection and revocation checks passed.

## E · Simplify remaining paths

- [x] **E1 · Reduce transport overhead.** [Channels](../sync/src/wire.rs) reuse message and frame buffers and send each length prefix with its frame. The loopback join, sync and revocation case passed. Grants still refresh across processes. Framing and page sizes are unchanged.
- [x] **E2 · Decide SQLite settings separately.** Keep SQLite defaults, including the driver’s five-second busy timeout. No demonstrated contention warrants switching to WAL or changing durability and backup handling. Revisit with a specific blocked operation and check replacement and restore before adopting WAL.
- [x] **E3 · Narrow desktop presentation state.** [Search](../desktop/src/search.rs) owns one overlay state for closed, query, unseen, all activity or one task. Switching modes keeps the original focus target. Area picker and preview remain nested. Eight Rune search and feed cases passed, including Escape, filters and unsaved drafts.
- [x] **E4 · Localize smaller workflows.** [Rediscover](../core/src/rediscover.rs) decides when to prepare a window and preserves undo. [Retention previews](../desktop/src/preferences.rs) are tied to the draft and discarded on edits. [Maintenance](../desktop/src/inactivity.rs) uses due, deferred and retry states. Focused Rune checks passed for relaunch, stale plans and delayed sweeps.
- [x] **E5 · Reduce MCP request setup.** The [gateway](../server/src/gateway.rs) initializes the registry and HTTP configuration at startup and reuses static tool definitions. Each request opens existing stores and authenticates independently. [Event streams](../server/src/events.rs) on the same bound store can share a head sample for one polling interval. Concurrent reader and writer identities, usage attribution, pause, HTTP and stdio delivery, cancellation and revocation passed locally.
- [x] **E6 · Decide release settings last.** Keep release defaults. No target has an identified startup or binary size problem that warrants an LTO or code generation comparison. No release build or benchmark was needed for this decision.

## How much verification is enough?

Use the smallest check that could expose the likely mistake. Record the outcome beside the item when it ships. For conditional items, document a decision to keep the current implementation and why.

| Change | Sufficient evidence |
| --- | --- |
| Obvious repeated work | Inspect the resulting call path and run the closest existing case. A query plan or temporary counter can settle an unclear cost. |
| Visible interaction | Try the affected flow once in the running host with a representative isolated library. Include the relevant filtered, offline or draft state. |
| Shared command or permission | Exercise the public operation and one relevant refusal. Independently read the result. Reuse [client parity cases](CLIENT_PARITY.md) where available. |
| Persistence, replication or transfer | Target the failure boundary touched. Reopen after interruption or compare against existing replay. For authority release, cover interruption on both sides. |

No benchmark framework, synthetic size ladder, soak run or broad stress suite is scheduled. Use existing package checks at integration milestones. If a user-visible delay remains or two approaches have a real tradeoff, measure that operation directly before adding complexity.
