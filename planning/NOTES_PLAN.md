# Notes, clarification and copying

**Implemented workflows.** Capture a thought once. During clarification, keep it as reference material without leaving a task behind. Find it again in one Notes view and copy exactly the material selected.

[Mac guide](../desktop/README.md#notes) · [iPhone guide](../ios/README.md#read-and-organize-notes) · [Interaction checks](CLIENT_PARITY.md#behavior-vectors)

## Implementation status

The Mac implementation now includes Quick entry notes, project updates, independent topics and replies, conversion and Undo, project-scoped browsing, combined filters and date ranges, sorting, Jump to newest and clipboard actions. Select switches the list to conversation copying. Individual entries retain their own selection and deletion controls.

The desktop uses Add update and a separate New note action. Project Markdown includes direct updates and the checklist. Existing project task grants stay scoped to tasks.

## Checks for changes

- Save an independent note, a project update and a task reply. Reopen the library and check the conversation, author and order of each entry.
- Convert a task with a reminder. Confirm its history remains available and the reminder clears. Verify Undo on Mac.
- Filter by project and author. Check the order after sorting, open a matching entry and return to the filtered list.
- Check copied text for a single entry and a selected conversation. Verify the pasted result on each platform separately.
- Exercise a concurrent edit with two isolated replicas. Verify that both versions are available for review and a retry does not duplicate the entry.
