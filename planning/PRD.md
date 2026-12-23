# Product requirements

## Purpose

[The philosophy of Next](../PHILOSOPHY.md) explains the choices behind these requirements.

Make it easy to capture a thought, clarify what needs doing and choose work as you go. A task can stay open for years and hold the history you need to pick it up again. A Mac or [iPhone](../ios/README.md) must work offline without an account. See the [roadmap](ROADMAP.md) for what runs today. These requirements include planned behavior.

**External agents.** People can ask their own agent about overlooked commitments or unclear tasks through [MCP](../server/README.md). The app provides the records and enforces permissions. The agent interprets them.

An agent with Edit for the entire library can create, rename, move between existing areas, close and reopen projects. Project-scoped agents and read-only agents cannot manage projects. Only the owner manages access.

## Requirements

**Mac appearance.** Settings → This device → Appearance defaults to System and follows OS changes. Light and Dark override the system across Tasks, Quick Entry and Settings until changed. Remember the choice locally across launches.

| ID | Outcome | How to recognize it |
| --- | --- | --- |
| R1 | Capture with minimal interruption | Save a thought without organizing, dating or ranking it. One action can mark or unmark Next. |
| R2 | Choose work by judgment | Scan a stable list and change your mind without inventing deadlines, priority scores or daily plans. |
| R3 | Remember at the right time | Next surfaces reminders. A date asks for attention. Passing it creates no overdue state. |
| R4 | Keep organization shallow | Separate Work and Home when useful. A project may have an area or stand alone. Opening it puts Next before the other active tasks. |
| R5 | Let stale intentions fall away | A setting controls inactivity. The user wants a substantially shorter interval than 30 days. Dormant work remains recoverable. |
| R6 | Preserve useful results | A searchable note can preserve a bookmark, observation or long-form result before, during or after completion. A person or authorized agent can retrieve it after the project ends. |
| R7 | Work across installations and agents | Pair and revoke installations by consent. Each library has one authority. Its owner can transfer that role to a synchronized installation. An authorized agent can work through MCP on one installation while another is closed. |
| R8 | Keep the application utilitarian | Dense, readable lists, predictable controls and restrained visual hierarchy. |
| R11 | Assign and mention participants | Remember people and agents. Set, change, clear and filter assignments. Find @mentions in tasks and notes. Neither relationship grants access. |
| R12 | Run independently | Use the native Rune desktop or build and run the same application headlessly on Linux without UI dependencies. Enable sync and MCP independently. Each can remain off. |
| R13 | Record work without finishing | Record a thought or progress update as a note. Leave the task open, put it back into circulation or complete it. No subtask or classification required. |
| R14 | Notice changes without more sections | A subtle row indicator shows recent activity and distinguishes unseen updates. A person can see what changed and who made the change. |
| R17 | Use task history as agent memory | An authorized agent can search its scope through MCP, read notes and follow stable task references across sessions. |
| R18 | Search the local library | Search local SQLite records as you type, including offline edits. Use a local FTS5 index per installation. Indicate incomplete coverage. |
| R19 | Reconsider older work quickly | Scan up to five tasks at a time. Drop, Keep or Send to Next acts on one identified task. Browsing makes no decision. |
| R20 | Let go and control retention | Recover dropped tasks during a configurable retention period. Offer separate, opt-in cleanup for completed tasks. Allow explicit permanent deletion. Inactivity alone never makes a task eligible for deletion. |
| R21 | Act consistently across every experience | Desktop, iOS, headless and MCP callers use the same domain commands and projections. Given the same authority, facts and intent, the API makes the same decision and reports the same effects. |
| R22 | Keep working offline | Apply local edits immediately and durably queue replica commands across restarts. The authority resolves and orders them on reconnect. |
| R23 | Keep interacting while commands are in flight | Preview predictable, reversible changes as soon as they are saved locally, online or offline. Show requests for irreversible or authority-dependent outcomes as pending until confirmed. Reconcile with the shared library without losing later actions, duplicating work or resetting the user’s place. |
| R24 | Preserve intent across concurrent edits | Resolve compatible changes quietly. When two decisions conflict, preserve recoverable input and show what changed before asking for a choice. Use the same rules for devices and authorized agents. |
| R25 | Recover from loss of an installation | Automate encrypted off-machine backups, verify restores periodically and provide a portable export. Preserve pending device work through recovery and disclose any gap in recovered history. |
| R26 | An agent can work from a request alone | Given a goal and an entry point, a fresh agent can discover what it can do, act within its grant, recover and verify the outcome without prior chat or a running UI. When a human must act, it explains who, where, what will change and how to confirm it. It waits, rechecks access and resumes once. Test each capability independently of the UI. |
| R27 | Return to the same information | Follow an authorized citation to the original task or note after a rename. Resume a prepared review on the same undecided item while it remains eligible. |
| R28 | Understand consequential changes | See what permanent deletion or a shorter retention period would affect before committing. Ask again if the affected scope changes. |
| R29 | Keep pending work safe through upgrades and storage pressure | Preserve accepted local work. Explain when a new capture cannot be saved or an old request needs resolution. Never silently change queued intent. |
| R31 | Use Next on iPhone | Open a native Rune app, capture, browse, search and edit against local SQLite with the network off. Resume after suspension and reconcile paired changes on reconnect. |
| R32 | Notice remote activity | Opt into independent Mac alerts and native iPhone pushes for agent completions, mentions and timed reminders. Keep review explicit. |

Reminders bring work back to your attention. Leave urgency and priority to your judgment when you review the work. Next has no due dates or priority rankings. Recurring tasks are outside the current scope. You can revisit the same open task and add to its history each time.

Keep filing optional. Leave fixed commitments to a calendar. Exclude nested project trees, tags, a separate Forecast view and a general-purpose document workspace. No task operation requires chat.

### Capture and choose

A global desktop shortcut and inline capture accept a title. Save returns immediately to the previous context. A second save action captures directly into Next. On iPhone, offer the same choice beside quick capture. Command-N does the same thing as the view’s New task button. Show the destination in the dialog. Inherit the current project, project filter or focused area. In Next or with the In Next filter, a normal save marks the task Next. In Reminders, open the date picker. Global Quick entry starts unfiled with no view defaults. Allow an area, an open project or both to be chosen before saving. When a project supplies an area, show it read-only. The global shortcut defaults to ⌃⌥⌘N and can be recorded or reset in Settings → This device.

Keep one unfinished capture on this device for the selected library. Once a title or assignee has been entered, reopening capture resumes the last locally saved draft with its original destination, Next choice, assignment and reminder. Never submit on launch. Cancel discards the draft. If the task was already saved or queued offline, show it in the library and leave the editor clear.

**Desktop ordering.** All tasks, Next, Maybe Later and each open project have separate orders. The header offers Date created (default, newest first), Updated (latest deliberate activity first) and Custom. Each installation remembers the choice for each view. Dragging a title or using Option-Up or Option-Down switches that view to Custom. Start with the displayed order and move only the chosen row. Switching to a date sort preserves the custom order. New captures start at the top of their custom section. Toggling Next retains its previous slot. Reordering leaves activity times alone.

Projects start alphabetically. Drag a sidebar project and drop it on another project to place it before or after that row. After customization, append new projects below the ranked projects. Grouped All tasks follows sidebar order. Sort tasks within each group or project section. A reorder leaves filing, Next membership and hidden slots intact. Custom orders sync between owner installations. A project-only copy follows the shared sidebar and can reorder tasks within a granted project. Completed, Dropped, Reminders and Activity keep their chronological order.

When a person completes a task, keep the row checked in its current position until they change view or focus. Open counts update immediately. The checked row still opens details and accepts notes. Unchecking it in place restores its prior list and reminder, preserving any new notes. Completed groups tasks and projects newest first by local Today, Yesterday, Earlier this week, Last week, Earlier this month and older months. Weeks begin Monday. Omit empty groups and keep dates visible within multi-day groups.

### Everyday views

On desktop, keep the area selector, library views and projects in a collapsible sidebar. Selecting a task opens an inspector alongside the list. Closing the inspector gives that space back to the list. The window owns area focus. Each view owns its compact controls, search text, applicable filters and primary action. Apply area focus before view filters. Keep applied filters visible and separately removable. Remember them per view and project while the app runs. Expand search from the toolbar magnifier or Command-F in each view, including Notes. Project views omit the project selector. Completed offers completion dates. **No project** includes tasks directly assigned to an area. No filing step is required.

| View | Behavior |
| --- | --- |
| Next | Show surfaced reminders, chosen actions and a collapsed list of upcoming reminders without a count. Count chosen actions and surfaced reminders once per task. Future reminders alone do not add to the Next count. Hide empty sections. |
| Reminders | Show and count only upcoming reminders. Group them by local day in chronological order. Show a time only when one was set. At the scheduled instant the reminder leaves this view and surfaces in Next. Respect area focus and allow opening the task inspector directly. |
| All tasks | Scan tasks receiving attention, including Next. Exclude shelved tasks from rows, counts and search. Opening details preserves list context. |
| Notes | Browse independent topics, direct project updates and task conversations, including completion results. Select entries for deletion without deleting their tasks. |
| Completed | Find completed work and read its notes. Find retained dropped tasks separately from accomplishments. Keep view search scoped. Library search crosses views within the caller’s access. |

On desktop, keep Today highlighted above the scrolling Reminders list, even when it is empty. Show the weekday and day number once per day. Show up to three consecutive empty days as compact rows. Collapse longer gaps into an expandable dotted line with the number of days. In All tasks and Next, show reminder dates in blue under the task title, including after they surface. Use Today, Tomorrow and Yesterday when applicable. Include a bell in All tasks.

In quick capture and task details, turn on the bell to choose Today, Tomorrow or a calendar day. Time is optional and starts off. A day alone surfaces the task in Next on that local date and never sends a system alert. Turn on Time to choose an hour and minute. Saving a new task also saves its reminder. Select a saved date to change it or turn off the bell to clear it. Completing the task cancels pending delivery.

If a reminder changes elsewhere while its editor is open, keep the proposed date and time visible alongside the newly saved schedule or Off. Let the owner cancel or explicitly replace it. Never clear a newer reminder from a stale view.

Timed reminders surface in Next even without notification access. A running Mac acting as main can post the task title and track its delivery receipt. A whole-library Mac replica can alert locally from its latest synced snapshot. Day-only reminders are silent. Opening an alert does not acknowledge the reminder.

### Projects and areas

A task can stand alone, belong directly to an area or inherit an area from its project. Apply the window’s area before view filters. Everything removes that focus. A project shows Next first, then its other active tasks. Close projects explicitly after finishing or moving remaining work. Reopening preserves completed tasks.

Project and area defaults and bulk assignment are for people only. Assign an agent to one task at a time. An explicit assignment or explicit unassignment overrides project and area defaults. Project defaults take precedence over area defaults. Preserve the assignee at completion. Assignment and mentions confer no permissions.

In Settings → Agents the owner can copy a secret-free connectivity check, then a guided invitation or just its data. Approval grants only the selected scope and permission. Assignment events are off by default. The owner can enable or stop them separately for each invited agent. Only an explicit owner assignment on one task can prompt a question. Agent writes, mentions, imports and inherited values never count as consent.

The [Codex listener](../server/README.md#codex-desktop-notifications) is off by default. Turning notifications on in Settings → Agents starts listening on this Mac while Next runs and restores that choice after restart. Show connection status and a stop control. Respect the existing Codex grant. Invited clients also require assignment events. Name the conversation after the task and ask once whether to start. Wait for the owner's reply before analysis, edits or delegation. Limit notifications and skip excess assignments. Stopping assignment events clears notification consent and preserves ordinary agent access.

### Inactivity

In Library settings, click any enabled inactivity or retention interval to select its number. Type a positive whole number or use the stepper. Return or loss of focus restores the unit (“1 day” or “60 days”). Empty or invalid input restores the previous interval. Save applies the draft.

**Maybe Later** holds work set aside deliberately or through inactivity. Preserve the reason. Avoid a nagging badge or a second inbox to clear.

| Starting point | Default behavior | Recovery |
| --- | --- | --- |
| Next | Remove the Next selection after 3 days without attention | Select Next again |
| Active | Move to Maybe Later after 14 days without attention | Restore or make Next |
| Any open task | Explicitly choosing Maybe Later also clears its reminder | Restore or make Next |
| Completed or already shelved | Leave it where it is | No automatic action |

Both intervals run from the last deliberate change to the task. A day is 24 elapsed hours. Change or turn off either interval in Settings → Library. Turning off removal from Next preserves explicit selections. If both thresholds have passed, move eligible tasks directly to Maybe Later. Never shelve a task with an unresolved reminder, even if the reminder has already surfaced. Removing a Next selection leaves the reminder intact.

Authored changes by people and agents count as attention, including linked note changes. Reads, review acknowledgements, list reordering, automatic moves and retries leave the clock alone.

Show why an automatic move occurred where the owner can act on it. Distinguish inactivity in Activity and keep unseen indicators for changes awaiting review. Show scheduled deletion on the task and its linked notes. After automatic deletion, show the last cleanup time and counts without preserving deleted content.

Offer immediate undo for Next changes, shelving and dropping. Restore previous placement and reminders when reversing these actions. Withdraw the offer when the affected task changes. Permanent deletion has no undo.

### Notes and activity

In Mac Notes, sort conversations by last update, creation, title or project in either direction. Search and filter by type, project, author, mention, task status and local date. Keep the conversation's order independent of which entries match. Keep history chronological. Offer Jump to newest at the top of scrollable task and Notes histories, even when all entries are seen.

Quick entry starts in Task mode. Switch to Note to keep the text, optionally add a title and choose where to file it. Save with ⌘Return. In Notes, ⌘N starts a topic. ⇧⌘N opens a note from a task list. Add update writes to the shared project timeline. New note starts a separate topic. Neither creates work or blocks closing the project.

Open a project title to see its timeline and composer with Details collapsed. Project settings opens the same inspector with Details expanded. On Mac the inspector can close. Selecting a task temporarily replaces the project inspector and deselecting restores its previous state. On iPhone the project and task details each return to the task list. Keep the composer visible while scrolling either history.

Convert to Note keeps an open or Maybe Later task’s title and entries as reference material. Remove the work from lists, clear its assignment and cancel reminders. Undo restores the prior state if the history and schedule are still valid. Convert to Task starts open without a reminder or Next flag and uses normal assignment inheritance. Direct project updates stay with their project.

Copy selected tasks, entries or conversations as plain text or Markdown. Make including task history explicit. In a filtered conversation, distinguish copying matches from copying the full thread. Project Markdown includes its task checklist and direct updates. Keep drafts and review state unchanged. See the [Notes plan](NOTES_PLAN.md).

On Mac, use the same conversation and inline input for task notes, project updates and independent topics. Keep the field below the scrolling history. Return or the arrow adds one entry and leaves the field ready for the next thought. Shift+Return inserts a line break. Keep unfinished text with its conversation across navigation and restart. Add update opens the project's conversation and focuses the input, even before the first entry. Show the newest note at the bottom and identify each author. A note alone never starts an agent.

An entry belongs to one task, project timeline or independent topic. Task notes follow moves, shelving and completion. Preserve authorship, sources and corrections. Open previews read-only and require Edit to change text. Let readers copy the full note, see its task status and location, open the task and browse related notes without leaving Notes. In Mac Notes, show one searchable row per conversation. Group messages by day and show author initials, latest message previews and unseen counts. Share each task’s session draft and manual review state with task details.

Group unseen updates by task. On Mac, open toolbar Activity on Unseen each time, even when empty. Keep View all activity in task details scoped to that task’s full history. Show new notes once in the task thread, highlighted alongside other unseen changes. Opening, scrolling and replying leave review unchanged. Let the owner mark one update seen in any order or mark all updates shown for that task as seen. Keep later arrivals unseen.

### Review

Use the same five-task layout in every desktop review. When Next is empty in the selected area or Everything at preparation time, include active tasks alongside Maybe Later. Keep this wider set available after a pick. Otherwise show tasks already in Maybe Later and active tasks within 24 hours of automatic shelving, including those awaiting a sweep. With a one-day interval, use the final 12 hours. With shelving disabled and Next populated, show only Maybe Later. Exclude Next, unresolved reminders, completed and dropped tasks. Recheck eligibility when resuming and before a decision. An empty review is valid.

Use Completed for retrospectives and Unseen for catching up on edits. Reviewing a task leaves its inactivity clock alone.

### Library search

Command-Shift-F opens a temporary panel above the current workspace. Keep Command-F scoped to the current view. Carry a local query into the panel, start in the current area and allow widening to Everything without changing the workspace until a result opens. Match titles, projects, areas, note contents, linked tasks and authors. Show matching snippets. Group completed tasks and projects in Completed, preserve result notes as individually searchable notes and label dropped or shelved tasks separately. Search and preview leave activity and review state untouched. Escape restores the previous workspace.

### Rapid browsing in Review

Show up to five candidates with one expanded for context. Select a title to read the latest note. Each collapsed row has a direct Send to Next arrow. Show Next alongside the candidates or behind a switch in a narrow window. Shuffle and Show others change which tasks are visible without making a decision. Keep fuller context a tap away. Each decision advances immediately, with stable controls and an accessible button for every gesture. No confirmation between reversible decisions. Closing Rediscover pauses it. Resume the saved set when you reopen it. There is no quota or backlog. Installed copies can work through locally prepared items offline. If coverage is partial, explain when more need sync. Resume without inventing a decision.

| Decision | Intended effect | Swipe or arrow key |
| --- | --- | --- |
| Drop | Abandon the intention, stop reminders and retain it for recovery. | Left |
| Keep | Reaffirm interest and revisit later. | Right |
| Send to Next | Move the task to Next and advance. Allow an unchanged pick to return to the current set with its previous disposition. | Up |

Choosing Next records a separate decision from Keep and Drop. Vertical movement remains available for reading. Undo requests reversal of the previous decision (tap Undo or press ⌘Z). Return to that item when safe. Explain if a later change prevents reversal.

### Dropped tasks and deletion

Drop stops reminders and starts retention only if enabled. Restore to All tasks or directly to Next, resuming reminders. If the project closed, use its area or leave the task unfiled. Auto-delete starts off. Preview existing drops and notes using original drop times before applying a policy. Recheck the scope before permanent deletion.

Completed tasks stay indefinitely by default. An independent Library switch suggests 365 days and accepts a positive whole number of days. Count from completion even if someone adds a note later. Review affected tasks, linked notes and results before enabling cleanup. Expiry permanently removes the task and its linked notes and results. Keep standalone notes and open tasks.

### One authority per library

Each installation can work independently. Require mutual consent to pair and explicit, revocable access to a project or library. Save reversible edits locally and preserve pending commands across restarts. Only the owner can transfer authority to a synchronized installation. [Transfer and interruption rules](ARCHITECTURE.md#authority-transfer) apply even when the main device is unreachable.

### Recovering the personal library (R25)

Verify [recovery](ARCHITECTURE.md#backup-and-recovery-r25) on a clean installation before relying on backups. Preserve pending work and disclose missing history.

### Native iOS (R31)

Check offline capture, search and editing on a physical phone. The [signed preview results](IOS_VERIFICATION.md#physical-results) record the tested subset. Test suspension, relaunch and reconnection separately. Use the [client parity guide](CLIENT_PARITY.md) to check equivalent outcomes across native clients. Controls and navigation can differ by platform.

### Remote activity alerts (R32)

Offer independent opt-ins for Mac alerts after sync and iPhone pushes from the authority. Suppress duplicates and summarize backlogs. An alert leaves Unseen intact. Keep scheduled reminders separate. See [delivery rules](ARCHITECTURE.md#remote-activity-alerts-r32).
