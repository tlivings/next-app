# Using Next on macOS

[Build and run Next](../README.md#run-on-macos) · [Pair devices](../sync/README.md) · [Connect agents](../server/README.md)

Start with **⌘N**. Enter a task and press **⌘Return** to put it in Next. Select the task, add a note and press Return. Search with **⇧⌘F** to find the note again.

![Next on Mac with a task selected and two notes](../docs/workspace.png)

[Reminders](#reminders) · [Projects](#areas-and-projects) · [Notes](#notes) · [Review](#review-and-rediscovery) · [Sync](#sync-status) · [Deletion](#permanent-deletion)

## Capture and task shortcuts

| Action | Shortcut |
| --- | --- |
| Quick entry from any app, optionally filed with **Area…** or **Project…** | ⌃⌥⌘N by default. Record or reset in **Settings → This device → Quick entry**. |
| New task in the current project, area, Next or Reminders | ⌘N or **+** |
| Save a capture directly to Next | ⌘Return |
| Rename the selected task | Return, then Return to save or Escape to cancel |
| Toggle Next | ⌘↑ or the row arrow |
| Complete a selected task | ⌘Return or the circle |
| Settings | ⌘, |

If Next quits while you’re entering a task, open Quick entry or press ⌘N in the same library to resume your last locally saved draft. Check the destination before saving. Escape from the editor discards the draft. Unsubmitted drafts stay on this Mac.

Checked rows stay until you leave the view or change area. Find them again in **More → Completed**.

## Notifications on this Mac

In **Settings → This device → Identity**, enter your mention handle and press Return. Under **Notifications**, switch on any combination of agent completions, mentions and timed reminders. The handle matches whole @mentions without regard to case. It grants no access. Each device has its own preferences.

Allow notifications in macOS System Settings and keep Next running. A whole-library replica uses the latest synced data. An alert leaves Activity and reminder acknowledgements unchanged. These switches are independent of Codex assignment prompts.

## Codex notifications

Off by default. Open **Settings → Agents → @codex** on the Mac where you want the questions. For an invited client, enable assignment events first. Choose **Turn on Codex notifications** to start listening in Next. The choice survives restarting Next on this Mac. No Terminal command is required.

Assigning an individual task opens a question in Codex when the assignment is eligible. Codex waits for your reply. Check the listener status under Agents. If delivery is uncertain, check Recents before choosing **Reviewed · skip this question and resume**. Turn notifications off to stop and discard the subscription. See [limits and setup](../server/README.md#codex-desktop-notifications).

## Reminders

**Reminders** keeps Today visible above the upcoming tasks. Click a dotted gap to show up to 31 empty days at a time. Click again to collapse it. When a reminder surfaces, look for it in **Next**. Expand **Upcoming reminders** there to see what’s ahead. Blue dates under task titles in **All tasks** and **Next** show when you asked to be reminded.

Use the bell during capture or in task details. A day brings the task into Next silently. Add a time for a notification. Keep Next running and allow notifications in System Settings. On a whole-library replica, the Mac uses the last synced reminder time.

Click the date to reschedule or turn off the bell to clear it. Once surfaced, choose **Dismiss reminder** to preserve the current Next choice, **Make Next** to select it or **Remind later** to pick another day.

## Areas and projects

Use **+ New area** above the sidebar to separate Home and Work. Choose **Everything** to see both. Use **+** beside Projects to create a project with or without an area. Drag a task or project to an area to move it.

Click the project title or the inspector button to open project notes with **Details** collapsed. Choose **Settings** to open the same inspector with **Details** expanded. Click the name to rename the project. Use **Details** to change its area or default assignee, or complete it once its remaining tasks are finished or moved. Reopen it from Completed to restore the sidebar entry. Finished tasks stay completed.

Selecting a task shows its details in place of the project. Click the selected task again or press Escape to restore the previous inspector state. Unsent notes stay with their own conversation. Use **… → Browse all project notes** in the project inspector to include task conversations and separate topics.

Hover over a sidebar list, toolbar icon or task arrow for help. After changing Next, shelving or dropping a task, use **Undo** at the bottom of the list or press ⌘Z. Undo can restore a reminder cleared by shelving. The offer ends when you navigate away or the affected task changes. Review and text editing have their own undo behavior.

Open **Activity** with ⇧⌘A. A clock and purple text distinguish inactivity changes. Open the task to restore it or add it back to Next. When a task appears in Next because its reminder is due, the inspector explains why. Check **All activity** in Everything for the most recent automatic cleanup time and counts.

**More → Maybe Later** holds shelved work. Shelving manually clears Next and any reminder. Choose Restore for All tasks or click the arrow for Next.

In **Settings → Library**, adjust or disable each inactivity interval. By default, tasks leave Next after 3 days without attention and move to Maybe Later after 14 days. Both count from your last change. Renaming, moving, scheduling a reminder and adding a note all count. Opening a task leaves its clock alone. A pending reminder protects it from automatic shelving.

## Delegation

Type a name in **Assigned to** during capture or in task details. Choose **Default assignee** in project settings or in an area’s menu. A task follows its project, then its area, unless you assign someone directly or choose **Leave unassigned**. Choose **Use project or area default** to resume inheritance. Completed tasks keep the assignee they had at completion.

Use **Assigned to** to filter tasks. Type `@` in a task note to mention a registered agent. Click a mention to search for it. Assignment and mentions neither start an agent nor grant access.

## Search the library

Press ⇧⌘F to search across projects, tasks, notes and completed work. Tab changes categories. Use the arrows to select, Space to preview and Return to open. Press ⌘F to search just the current view.

## View controls

Open **Date created** (or **Sort** in a narrow window) above All tasks, Next, Maybe Later or an open project. **Date created** shows new tasks first. **Updated** brings recent activity, including new notes, to the top. **Custom** restores the order you set by dragging. Each view remembers its choice on this device. Custom orders sync across owner installations.

Drag a task or sidebar project vertically to reorder it. Nearby rows move aside to show the landing spot. You can release between projects. Drag sideways to reveal area destinations. Press Escape to cancel.

⌘-click to select individual rows or Shift-click for a range. Drag a selected title or grip within the group to move the selection in display order. Drop at the blue line. ⌥↑ and ⌥↓ move one task. Moving switches the view to Custom.

## Notes

To leave yourself a place to pick up later, add a note about what you tried and what happened. Click the row arrow to take the task out of Next. It stays open with its notes intact. Set a reminder if you know when you want to revisit it.

Open **Notes** to see one conversation per task, ordered by the most recent matching note. Search by note text or task title. Select a conversation to read its history by day. **Unseen** filters the list to conversations with updates waiting for review. Blue counts include other task changes shown in the thread. Standalone notes open directly in the reader.

Select a message to copy, edit or delete it. The reader shows individual notes for selection. **Open task** takes you to task details. Both views share the same draft and review state. A green **Completion result** badge marks the outcome beside the author and time.

Click **Add a note…** at the bottom of a conversation or task details, even after completion. Press Return or click the arrow to add the note and keep typing. Shift+Return adds a line. Escape leaves the field. Switching tasks keeps each unfinished note until you quit Next.

Open a three-line preview to read the full note. Choose **Edit** to change it or **Notes → New note** to write a standalone note. In these editors, Return adds a line, ⌘Return saves and Escape discards the draft.

## Catch up on activity

Click the waveform beside **+** or press **⇧⌘A**. A blue dot flags unseen changes in the current area. Activity always opens on **Unseen**, even when you’re caught up. This tab groups local agent updates by task. **All activity** lists individual task changes, including your edits and automatic moves. Tab switches between them. Use ↑ and ↓ to navigate, Space to preview and Return to open the task. Escape backs out.

In the inspector, click the new count above the note field to jump to the first highlighted update. **Mark seen** clears just that highlight. **Mark all as seen** covers the updates shown for this task. When catching up from Unseen, **Seen & next** also opens the next task. Opening a task, replying or acknowledging a mention leaves owner review unchanged.

## Review and rediscovery

Open **Review** to scan up to five tasks in the current area or Everything. If Next is empty when a set starts, you’ll see active tasks alongside Maybe Later. Otherwise Review focuses on Maybe Later and tasks close to moving there automatically. The set stays available after you make a pick.

Select a title for context, or use any row’s arrow to send that task directly to Next. **Shuffle** rearranges the set. **Show others** brings more candidates into view. Neither changes your tasks.

| Key | Action on the expanded task |
| --- | --- |
| ← | Drop the task. It remains recoverable in Dropped until deleted. |
| → | Keep it where it is without resetting its inactivity clock. |
| ↑ | Send it to Next and advance. |
| ⌘Z | Undo the latest decision if it’s still safe. |

Next appears alongside Review. In a narrow window use **Next** and **Review** to switch. Click **×** beside an unchanged pick from this set to put it back, even after picking another task. **Open Next** takes you to your working list. Use the sidebar to leave Review or press Escape to return to All tasks. Reopen Review to resume the set. Search opens library search and the filter button changes the area. Undo appears beside Shuffle after a decision. **Browse again** prepares another set when this one ends.

## Sync status

On a paired device, the dot beside Settings is green when connected and gray otherwise. The icon on the right shows the state of this device’s changes.

![Sidebar examples in order from left to right showing syncing, synced, not synced and failed](../planning/mockups/desktop/sync-states.svg)

| Icon | Meaning |
| --- | --- |
| Blue rotating arrows | Sync is running. Brief checks can finish before the arrows appear. |
| Green check | The last pass finished with no pending or unresolved edits. |
| Amber clock | The device is offline, waiting for its first sync or has edits waiting to sync. |
| Red exclamation | Sync stopped or a change is in conflict, was refused or has an uncertain outcome. |

The last completed pass time can advance while edits are still pending. Click the status beside Settings to request a sync. It highlights on hover. If sync has stopped, the status stays visible without a retry button. Open **Settings → Sync** to inspect the problem.

## Reading notes

Select a preview in **Notes** to read the full note. Use **Copy** for the complete text, **Edit** to make a correction or the trash button to review deletion. The linked task shows its status, location, assignee and reminder when available. Choose **Open task** or select another note from the same task.

## Completed tasks

**Settings → Library → Auto-delete completed tasks** starts off. Turn it on to choose an interval (initially 365 days). Click the number to type another value. Save to review existing tasks and linked notes, including which tasks are already due. Confirming allows permanent deletion on the next eligible check. The clock starts at completion. Adding a note does not restart it. Copy anything worth keeping to a standalone note before confirming. Turn the switch off and save to stop future cleanup.

For synced libraries, update the authority and owner clients before enabling this feature. Only the authority runs automatic deletion.

## Dropped tasks

In **Settings → Library**, turn on **Auto-delete dropped tasks** to set an interval with − and +. The switch starts off. Enabling it suggests 90 days. Save to review the number of existing drops and linked notes, including the names of tasks already due. Confirm to apply the interval from each original drop date. The Dropped list and inspector show local deletion times. Restore a task or turn the switch off and save to cancel pending deletion. Next checks on startup and periodically while running. Expired tasks and their linked notes are permanently removed.

## Permanent deletion

Choose **Delete…** from the task’s **…** menu or use the trash button in the note inspector. You can also right-click a task in a list, including Completed. Confirming task deletion permanently removes the task and all linked notes, including completion results and corrections. Deleting an individual note leaves its task intact. If the reviewed content changes, review it again before deleting. There is no undo. The first launch upgrades the library schema. Older builds cannot open the upgraded library.
