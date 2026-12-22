use super::{Home, Request, id};
use gtd_core::{Error, List, NoteRecord, NoteSubject, NoteTarget, edit_draft::NoteDraft};
use rune::{TextEdit, Tx};

pub struct Journal {
    pub undo: Option<gtd_core::Conversion>,
    pub conversion_preview: Option<String>,
    pub outside_results: Option<NoteSubject>,
    pub pick_anchor: Option<NoteSubject>,
    pub picked: Option<std::collections::HashSet<gtd_core::NoteSubject>>,
    pub project: Option<String>,
    pub topic: Option<gtd_core::NoteSubject>,
    pub title: TextEdit,
    pub browsing: bool,
    pub conversation: Option<String>,
    pub unseen_only: bool,
    pub conversation_open: bool,
    pub above: bool,
    pub below: bool,
    pub selected: Option<String>,
    pub records: Vec<NoteRecord>,
    pub composer: Option<Composer>,
    drafts: std::collections::HashMap<NoteSubject, Vec<Composer>>,
    sending: std::collections::VecDeque<Composer>,
}

impl Journal {
    pub fn new() -> Self {
        Self {
            undo: None,
            conversion_preview: None,
            outside_results: None,
            pick_anchor: None,
            picked: None,
            project: None,
            topic: None,
            title: TextEdit::new(""),
            browsing: false,
            conversation: None,
            unseen_only: false,
            conversation_open: false,
            above: false,
            below: false,
            selected: None,
            records: vec![],
            composer: None,
            drafts: Default::default(),
            sending: Default::default(),
        }
    }

    pub fn task_draft(&self, task: &str) -> Option<&Composer> {
        self.thread_draft(&NoteSubject::Task(task.into()))
    }

    pub fn thread_draft(&self, subject: &NoteSubject) -> Option<&Composer> {
        self.drafts.get(subject)?.last()
    }

    pub fn sending(&self) -> bool {
        !self.sending.is_empty()
    }

    fn move_thread(&mut self, from: NoteSubject, to: NoteSubject) -> bool {
        let Some(mut drafts) = self.drafts.remove(&from) else {
            return false;
        };
        for draft in &mut drafts {
            draft.edit = Composer::thread(&to).edit;
        }
        self.drafts.entry(to).or_default().append(&mut drafts);
        true
    }
}

pub struct Composer {
    pub edit: NoteDraft,
    pub body: TextEdit,
    pub error: Option<&'static str>,
}

impl Composer {
    fn thread(subject: &NoteSubject) -> Self {
        let mut draft = Self::new(None);
        match subject {
            NoteSubject::Task(id) => draft.edit.task_id = Some(id.clone()),
            NoteSubject::Independent(id) => draft.edit.target = Some(NoteTarget::Reply(id.clone())),
            NoteSubject::Project(id) => draft.edit.target = Some(NoteTarget::Project(id.clone())),
        }
        draft
    }

    fn subject(edit: &NoteDraft) -> Option<NoteSubject> {
        match &edit.target {
            Some(NoteTarget::Reply(id)) => Some(NoteSubject::Independent(id.clone())),
            Some(NoteTarget::Project(id)) => Some(NoteSubject::Project(id.clone())),
            _ => edit.task_id.clone().map(NoteSubject::Task),
        }
    }
    fn new(task_id: Option<String>) -> Self {
        Self {
            edit: NoteDraft::new(task_id),
            body: TextEdit::new(""),
            error: None,
        }
    }
}

impl Home {
    pub fn convert(&mut self, command: gtd_core::Conversion) {
        if self.pending || self.editing() {
            return;
        }
        self.dismiss_task_action();
        let next = match &command {
            gtd_core::Conversion::ToNote { task_id, .. } => self
                .visible()
                .skip_while(|t| &t.id != task_id)
                .nth(1)
                .map(|t| t.id.clone()),
            gtd_core::Conversion::ToTask { subject, .. } => self
                .journal
                .records
                .iter()
                .find(
                    |n| matches!(&n.subject,gtd_core::NoteSubject::Independent(id) if id==subject),
                )
                .and_then(|n| n.review_task_id.clone()),
        };
        self.pending = self.worker.send(Request::Convert(command, next)).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Try again.")
        }
    }

    pub fn converted(
        &mut self,
        command: gtd_core::Conversion,
        next: Option<String>,
        result: Result<super::Admission, Error>,
        tx: &mut Tx,
    ) {
        self.pending = false;
        if result.is_err() {
            self.status = Some(
                "Couldn’t convert. Review the latest entries and reminder before trying again.",
            );
            return;
        }
        self.close();
        self.undo = None;
        self.journal.undo = command.undo(id());
        let next = next.or_else(|| {
            let gtd_core::Conversion::ToTask { entries, .. } = &command else {
                return None;
            };
            entries.iter().find_map(|(id, _)| {
                self.journal
                    .records
                    .iter()
                    .find(|n| n.id == *id)?
                    .task_id
                    .clone()
            })
        });
        // Retarget unsent text only after the conversion has been accepted locally.
        let moved = match (&command, &self.journal.undo) {
            (
                gtd_core::Conversion::ToNote { task_id, .. },
                Some(gtd_core::Conversion::ToTask { subject, .. }),
            ) => self.journal.move_thread(
                NoteSubject::Task(task_id.clone()),
                NoteSubject::Independent(subject.clone()),
            ),
            (gtd_core::Conversion::ToTask { subject, .. }, _) => next.as_ref().is_some_and(|id| {
                self.journal.move_thread(
                    NoteSubject::Independent(subject.clone()),
                    NoteSubject::Task(id.clone()),
                )
            }),
            _ => false,
        };
        if moved {
            self.checkpoint_editors();
        }
        if self.review.active {
            self.review.expanded = false;
            if let Some(task) = next
                && matches!(command, gtd_core::Conversion::ToTask { .. })
            {
                self.focus_review(task);
            }
            tx.scroll_to_y("review-body", 0.);
            return;
        }
        if let gtd_core::Conversion::ToTask { .. } = command {
            if let Some(task) = next
                && self.task_by_id(&task).is_some()
            {
                self.open_parent(&task, tx)
            }
        } else if self.journal.browsing {
            self.open_converted(tx)
        } else if let Some(key) = next
            && self.task_by_id(&key).is_some()
        {
            self.select(key, tx)
        }
    }

    pub fn open_converted(&mut self, tx: &mut Tx) {
        if let Some(gtd_core::Conversion::ToTask { subject, .. }) = self.journal.undo.clone() {
            self.browse(tx);
            self.open_conversation(&NoteSubject::Independent(subject), tx);
        }
    }

    pub fn undo_conversion(&mut self) {
        if let Some(c) = self.journal.undo.clone() {
            self.convert(c)
        }
    }
    pub fn checkpoint_editors(&mut self) {
        use gtd_core::edit_draft::EditorDraft::*;
        let mut drafts = Vec::new();
        for d in self
            .journal
            .drafts
            .values()
            .flatten()
            .chain(&self.journal.sending)
        {
            if !d.body.text.is_empty() {
                drafts.push(Thread(d.edit.clone(), d.body.text.clone()));
            }
        }
        if let Some(d) = &self.journal.composer {
            drafts.push(Note(d.edit.clone(), d.body.text.clone()))
        }
        if let Some(d) = &self.draft {
            drafts.push(Title(d.edit.clone(), d.text.text.clone()))
        }
        if let Some(d) = &self.reminder {
            let value = d.picker.value();
            let incomplete = value.is_err();
            drafts.push(Reminder(
                d.edit.clone(),
                value.unwrap_or_else(|_| d.picker.day.to_string()),
                incomplete,
            ));
        }
        if self.worker.send(Request::Editors(drafts)).is_err() {
            self.status = Some("Couldn’t save local edits for restart.");
        }
    }

    pub fn restore_editors(&mut self, drafts: Vec<gtd_core::edit_draft::EditorDraft>, tx: &mut Tx) {
        use gtd_core::edit_draft::EditorDraft::*;
        for draft in drafts {
            match draft {
                Title(edit, text) => {
                    self.selection.replace(edit.task_id.clone());
                    self.draft = Some(super::home::Draft {
                        edit,
                        text: TextEdit::new(&text),
                    });
                    tx.focus_when_shown("edit", false);
                }
                Note(edit, body) => {
                    self.journal.browsing = true;
                    if let Some(gtd_core::NoteTarget::Independent {
                        title: Some(title), ..
                    }) = &edit.target
                    {
                        self.journal.title = TextEdit::new(title);
                    }
                    self.journal.selected = edit.correction.as_ref().map(|v| v.0.clone());
                    self.journal.composer = Some(Composer {
                        edit,
                        body: TextEdit::new(&body),
                        error: None,
                    });
                    tx.focus_when_shown("note-body", false);
                }
                Thread(edit, body) => {
                    if let Some(id) = Composer::subject(&edit) {
                        self.journal.drafts.entry(id).or_default().push(Composer {
                            edit,
                            body: TextEdit::new(&body),
                            error: None,
                        });
                    }
                }
                Reminder(edit, value, incomplete) => {
                    if self.task_by_id(&edit.task_id).is_none() {
                        self.status = Some("The task for your reminder draft is unavailable.");
                        continue;
                    }
                    if value
                        .split_whitespace()
                        .next()
                        .and_then(rune_headless::DateValue::parse)
                        .is_none()
                    {
                        self.status = Some("Couldn’t restore the reminder date.");
                        continue;
                    }
                    let Some(today) = rune_headless::DateValue::parse(&self.today) else {
                        continue;
                    };
                    self.selection.replace(edit.task_id.clone());
                    let mut picker = super::reminders::Picker::new(today, Some(&value));
                    if incomplete {
                        picker.timed = true;
                        picker.time = rune_headless::TimeFieldState::new(None);
                    }
                    self.reminder = Some(super::reminders::Draft { edit, picker });
                }
            }
        }
    }
    fn composer_subject(&self) -> Option<NoteSubject> {
        if self.journal.browsing {
            self.journal
                .topic
                .clone()
                .or_else(|| self.journal.conversation.clone().map(NoteSubject::Task))
        } else if self.selection.ids.is_empty() && self.org.inspector_open {
            self.org
                .project()
                .map(|p| NoteSubject::Project(p.id.clone()))
        } else {
            self.selection.single().cloned().map(NoteSubject::Task)
        }
    }

    pub fn task_note_input(&mut self) -> &mut TextEdit {
        let task = self.composer_subject().expect("open conversation");
        let drafts = self.journal.drafts.entry(task.clone()).or_default();
        if drafts.is_empty() {
            drafts.push(Composer::thread(&task));
        }
        &mut drafts.last_mut().unwrap().body
    }

    pub fn send_task_note(&mut self, tx: &mut Tx) {
        if self.pending && !self.journal.sending() {
            return;
        }
        let Some(task) = self.composer_subject() else {
            return;
        };
        let Some(drafts) = self.journal.drafts.get_mut(&task) else {
            return;
        };
        let Some(draft) = drafts.last_mut() else {
            return;
        };
        let Ok((note_id, command)) = draft.edit.prepare(&draft.body.text, id) else {
            return;
        };
        self.checkpoint_editors();
        let drafts = self.journal.drafts.get_mut(&task).unwrap();
        let draft = drafts.last_mut().unwrap();
        tx.focus("task-note", false);
        tx.instant();
        if self.worker.send(Request::Note(note_id, command)).is_err() {
            draft.error = Some("Library unavailable. Copy your draft before restarting.");
            return;
        }
        self.pending = true;
        self.journal.sending.push_back(drafts.pop().unwrap());
        if drafts.is_empty() {
            self.journal.drafts.remove(&task);
        }
    }

    fn task_note_saved(&mut self, mut draft: Composer, result: Result<String, Error>, tx: &mut Tx) {
        let task = Composer::subject(&draft.edit).expect("sent thread draft");
        match result {
            Ok(_) => {
                if self.composer_subject().as_ref() == Some(&task) {
                    tx.scroll_to_bottom_instant("details-scroll");
                }
            }
            Err(error) => {
                draft.error = Some(match error {
                    Error::Uncertain => "Save unconfirmed. Check Sync before retrying.",
                    Error::Missing => "Conversation unavailable. Copy your draft before closing.",
                    _ => "Couldn’t save. Your draft is here. Return to retry.",
                });
                self.journal.drafts.entry(task).or_default().push(draft);
                tx.instant();
            }
        }
    }

    pub fn editing(&self) -> bool {
        self.management.is_some()
            || self.org.dialog.is_some()
            || self.org.confirmation.is_some()
            || self.org.picker.is_some()
            || self.org.draft.is_some()
            || self.reminder.is_some()
            || self.draft.is_some()
            || self.journal.composer.is_some()
    }

    pub fn subject_name<'a>(&'a self, note: &'a NoteRecord) -> &'a str {
        note.subject_title
            .as_deref()
            .or_else(|| {
                self.journal
                    .records
                    .iter()
                    .rev()
                    .find(|n| n.subject == note.subject)?
                    .body
                    .lines()
                    .next()
            })
            .unwrap_or("Note")
    }

    pub fn entry_groups(&self) -> Vec<Vec<&NoteRecord>> {
        let needle = self.settings().needle();
        let mut groups = self.note_groups();
        groups.retain_mut(|group| {
            group.retain(|n| n.matches_entry(&needle));
            !group.is_empty()
        });
        groups
    }

    pub fn current_subject(&self) -> Option<NoteSubject> {
        self.journal
            .topic
            .clone()
            .or_else(|| self.journal.conversation.clone().map(NoteSubject::Task))
    }

    pub fn pick_subject(&mut self, key: &NoteSubject, mods: rune::Mods) {
        if self.pending || self.editing() {
            return;
        }
        let mut selected = self.journal.picked.take().unwrap_or_default();
        if mods.shift {
            let subjects: Vec<_> = self
                .note_groups()
                .iter()
                .map(|g| g[0].subject.clone())
                .collect();
            let anchor = self
                .journal
                .pick_anchor
                .clone()
                .or_else(|| self.current_subject());
            if let Some(end) = subjects.iter().position(|k| k == key) {
                let start = subjects
                    .iter()
                    .position(|k| Some(k) == anchor.as_ref())
                    .unwrap_or(end);
                if !mods.cmd {
                    selected.clear();
                }
                selected.extend(subjects[start.min(end)..=start.max(end)].iter().cloned());
            }
        } else {
            self.journal.pick_anchor = Some(key.clone());
            if !selected.remove(key) {
                selected.insert(key.clone());
            }
        }
        self.close();
        self.journal.picked = Some(selected);
    }

    pub fn note_groups(&self) -> Vec<Vec<&NoteRecord>> {
        self.conversations().0
    }

    pub fn note_project_name(&self, note: &NoteRecord) -> &str {
        note.project_id
            .as_deref()
            .and_then(|id| self.project_label(id))
            .map_or("", |(name, _)| name)
    }

    pub fn matches_note(&self, note: &NoteRecord, needle: &str) -> bool {
        let task = note.task_id.as_deref().and_then(|id| self.task_by_id(id));
        let area_matches = !needle.is_empty()
            && note.area_id.as_ref().is_some_and(|key| {
                self.org
                    .areas
                    .iter()
                    .any(|area| area.id == *key && area.name.to_lowercase().contains(needle))
            });
        self.task_view().matches_note(
            note,
            task,
            self.note_project_name(note),
            if area_matches { "" } else { needle },
        )
    }

    pub fn conversations(&self) -> (Vec<Vec<&NoteRecord>>, usize) {
        let unseen_only = self.journal.unseen_only;
        let mut count = 0;
        let settings = self.settings();
        let needle = settings.needle();
        let scoped = self.focused_notes().filter(|n| {
            self.journal
                .project
                .as_ref()
                .is_none_or(|p| n.project_id.as_ref() == Some(p))
        });
        let mut groups = settings
            .order
            .groups(scoped, |note| self.note_project_name(note));
        if self.journal.project.is_some() {
            groups.sort_by_key(|g| !matches!(g[0].subject, gtd_core::NoteSubject::Project(_)));
        }
        groups.retain_mut(|group| {
            let unseen = group[0]
                .review_task_id
                .as_ref()
                .and_then(|id| self.data.unseen.get(id))
                .map_or(0, Vec::len);
            if unseen_only && unseen == 0 {
                return false;
            }
            if settings.active() {
                group.retain(|note| self.matches_note(note, &needle));
            }
            if group.is_empty() {
                return false;
            }
            count += unseen;
            true
        });
        (groups, count)
    }

    pub fn browse(&mut self, tx: &mut Tx) {
        self.browse_project(None, tx);
    }

    pub fn browse_project(&mut self, project: Option<String>, tx: &mut Tx) {
        if !self.begin_navigation() {
            return;
        }
        self.kept.clear();
        self.close();
        self.org.scope = None;
        self.journal.browsing = true;
        self.journal.outside_results = None;
        self.journal.project = project;
        self.journal.picked = None;
        self.journal.topic = None;
        self.journal.conversation = None;
        self.journal.unseen_only = false;
        self.journal.conversation_open = false;
        if let Some(id) = self.journal.project.clone()
            && self.org.projects.iter().any(|p| p.id == id)
            && !self.pending
        {
            self.open_project_thread(id, tx);
            return;
        }
        self.sync_conversation();
        self.position_conversation(tx);
    }

    pub fn open_project_thread(&mut self, id: String, tx: &mut Tx) {
        if self.pending || self.editing() {
            return;
        }
        self.open_conversation(&NoteSubject::Project(id), tx);
        tx.focus_when_shown("task-note", false);
    }

    pub fn sync_conversation(&mut self) {
        if !self.journal.browsing {
            return;
        }
        if let Some(subject) = self.journal.outside_results.as_ref()
            && self.current_subject().as_ref() == Some(subject)
            && self.focused_notes().any(|n| &n.subject == subject)
        {
            return;
        }
        if let Some(NoteSubject::Project(id)) = &self.journal.topic
            && self.journal.project.as_ref() == Some(id)
            && (self.journal.outside_results.is_some()
                || (!self.journal.unseen_only && !self.settings().active()))
            && self.org.projects.iter().any(|p| p.id == *id)
        {
            return;
        }
        let groups = self.note_groups();
        if groups.iter().any(|g| {
            self.journal.topic.as_ref() == Some(&g[0].subject)
                || g[0].task_id.is_some() && self.journal.conversation == g[0].task_id
        }) {
            return;
        }
        let subject = groups.first().map(|g| g[0].subject.clone());
        (self.journal.conversation, self.journal.topic) = match subject {
            Some(gtd_core::NoteSubject::Task(id)) => (Some(id), None),
            other => (None, other),
        };
    }

    pub fn open_conversation(&mut self, subject: &NoteSubject, tx: &mut Tx) {
        if self.editing() || self.pending {
            return;
        }
        self.close();
        self.journal.picked = None;
        self.journal.pick_anchor = None;
        self.journal.outside_results =
            (!self.note_groups().iter().any(|g| &g[0].subject == subject)).then(|| subject.clone());
        (self.journal.conversation, self.journal.topic) = match subject {
            NoteSubject::Task(id) => (Some(id.clone()), None),
            _ => (None, Some(subject.clone())),
        };
        self.journal.conversation_open = true;
        tx.instant();
        self.position_conversation(tx);
    }

    pub fn position_conversation(&self, tx: &mut Tx) {
        let Some(subject) = self.current_subject() else {
            return;
        };
        let needle = self.settings().needle();
        let mut entries = self.focused_notes().filter(|n| n.subject == subject);
        let review = self
            .focused_notes()
            .find(|n| n.subject == subject)
            .and_then(|n| n.review_task_id.as_ref());
        if self.settings().active()
            && let Some(note) =
                entries.find(|n| n.matches_entry(&needle) && self.matches_note(n, &needle))
        {
            tx.scroll_into_view(format!("thread-{}", note.sequence));
        } else if let Some(first) = review
            .and_then(|id| self.data.unseen.get(id))
            .and_then(|group| group.first())
        {
            tx.scroll_into_view(format!("thread-{}", first.sequence));
        } else {
            tx.scroll_to_bottom_instant("details-scroll");
        }
    }

    pub fn open_parent(&mut self, key: &str, tx: &mut Tx) {
        if self.editing() {
            return;
        }
        self.list = if self.data.history.iter().any(|t| t.id == key) {
            List::History
        } else if self.data.dropped.iter().any(|t| t.id == key) {
            List::Dropped
        } else if self.data.later_tasks.iter().any(|t| t.id == key) {
            List::MaybeLater
        } else {
            List::All
        };
        if matches!(self.list, List::Dropped | List::History | List::MaybeLater) {
            self.controls.more_open = true;
        }
        self.close();
        self.journal.browsing = false;
        if !self.visible().any(|t| t.id == key) {
            self.clear_controls(tx);
        }
        self.select(key.into(), tx);
        tx.focus_when_shown(format!("task-{key}"), false);
    }

    pub fn note_detail(&self) -> Option<&NoteRecord> {
        let key = if self.journal.browsing {
            self.selection.single()?
        } else {
            self.journal.selected.as_ref()?
        };
        self.focused_notes().find(|note| note.id == *key)
    }

    pub fn close_note(&mut self) {
        self.journal.selected = None;
        if self.journal.browsing {
            self.selection = Default::default();
        }
    }

    pub fn compose(&mut self, tx: &mut Tx) {
        let location = self
            .journal
            .project
            .clone()
            .or_else(|| self.settings().project().map(str::to_owned))
            .map(gtd_core::Location::Project)
            .or_else(|| self.org.focus.clone().map(gtd_core::Location::Area))
            .unwrap_or_default();
        if let gtd_core::Location::Project(id) = &location
            && !self.org.projects.iter().any(|p| p.id == *id)
        {
            self.status = Some("Reopen this project to add notes.");
            return;
        }
        self.compose_target(
            gtd_core::NoteTarget::Independent {
                location,
                title: None,
            },
            tx,
        );
    }

    fn compose_target(&mut self, target: gtd_core::NoteTarget, tx: &mut Tx) {
        if self.pending || self.editing() {
            return;
        }
        self.close_note();
        self.journal.picked = None;
        let mut composer = Composer::new(None);
        composer.edit.target = Some(target);
        self.journal.title = TextEdit::new("");
        self.journal.composer = Some(composer);
        tx.instant();
        tx.focus_when_shown("note-body", false);
    }

    pub fn open_note(&mut self, key: &str, tx: &mut Tx) {
        if let Some(note) = self
            .journal
            .records
            .iter()
            .find(|n| n.id == key && n.title_only)
        {
            self.open_conversation(&note.subject.clone(), tx);
            return;
        }
        if self.journal.browsing
            && !self.pending
            && let Some(d) = &self.journal.composer
        {
            let unchanged = d.edit.unchanged(&d.body.text, &self.journal.records);
            if !unchanged {
                self.journal.composer.as_mut().unwrap().error =
                    Some("Save or discard your changes first.");
                return;
            }
            self.journal.composer = None;
            self.checkpoint_editors();
        }
        if self.pending || self.editing() {
            return;
        }
        if self.journal.browsing {
            if let Some(note) = self.journal.records.iter().find(|n| n.id == key) {
                self.journal.conversation = note.task_id.clone();
                self.journal.topic = note.task_id.is_none().then(|| note.subject.clone());
            }
            self.pick(key, rune::Mods::NONE, tx);
            return;
        }
        self.journal.selected = Some(key.to_owned());
        tx.instant();
        tx.scroll_to_y("note-detail-scroll", 0.);
    }

    pub fn edit_note(&mut self, tx: &mut Tx) {
        let Some(note) = self.note_detail() else {
            return;
        };
        let mut body = TextEdit::new(&note.body);
        body.set_selection(note.body.len(), note.body.len());
        self.journal.composer = Some(Composer {
            edit: NoteDraft::edit(note),
            body,
            error: None,
        });
        tx.instant();
        tx.focus_when_shown("note-body", false);
    }

    pub fn cancel_note(&mut self) {
        if !self.pending {
            self.journal.composer = None;
            self.checkpoint_editors();
            if !self.journal.browsing && self.detail().is_none() {
                self.close();
            }
        }
    }

    pub fn append(&mut self, tx: &mut Tx) {
        if self.pending {
            return;
        }
        let Some(d) = &mut self.journal.composer else {
            return;
        };
        let Ok((note_id, command)) = d.edit.prepare(&d.body.text, id) else {
            d.error = Some("Enter some text first.");
            tx.focus("note-body", false);
            return;
        };
        self.checkpoint_editors();
        let d = self.journal.composer.as_mut().unwrap();
        self.pending = self.worker.send(Request::Note(note_id, command)).is_ok();
        d.error =
            (!self.pending).then_some("Library unavailable. Copy your draft before restarting.");
    }

    pub fn note_saved(&mut self, operation: &str, result: Result<String, Error>, tx: &mut Tx) {
        if let Some(index) = self
            .journal
            .sending
            .iter()
            .position(|d| d.edit.operation_id() == Some(operation))
        {
            let draft = self.journal.sending.remove(index).unwrap();
            self.pending = self.journal.sending();
            self.task_note_saved(draft, result, tx);
            self.checkpoint_editors();
            return;
        }
        if !self.pending
            || self
                .journal
                .composer
                .as_ref()
                .and_then(|d| d.edit.operation_id())
                != Some(operation)
        {
            return;
        }
        self.pending = false;
        match result {
            Ok(note_id) => {
                if self.journal.browsing
                    && self
                        .journal
                        .composer
                        .as_ref()
                        .is_some_and(|d| d.edit.target.is_some())
                    && let Some(note) = self.journal.records.iter().find(|n| n.id == note_id)
                {
                    self.journal.topic = Some(note.subject.clone());
                    self.journal.conversation = None;
                    self.journal.conversation_open = true;
                    self.journal.unseen_only = false;
                    self.journal.outside_results = (!self
                        .matches_note(note, &self.settings().needle()))
                    .then(|| note.subject.clone());
                    tx.scroll_to_bottom_instant("details-scroll");
                }
                self.journal.composer = None;
                if !self.journal.browsing && self.detail().is_none() {
                    self.close();
                }
                tx.scroll_into_view(if self.journal.browsing {
                    format!("card-{note_id}")
                } else {
                    format!("note-{note_id}")
                });
            }
            Err(e) => {
                if let Some(d) = &mut self.journal.composer {
                    d.error = Some(match e {
                        Error::Uncertain => {
                            "Save unconfirmed. Check Sync before adding another note."
                        }
                        Error::NoteConflict { current, revision } => {
                            d.edit.changed_elsewhere(current, revision);
                            "Discard to keep the saved version or replace it with your edit."
                        }
                        Error::Missing => {
                            "The task is unavailable. Copy your draft before closing."
                        }
                        _ => "Couldn’t save the note. Your draft is still here. Try again.",
                    });
                    tx.instant();
                    tx.focus_when_shown("note-body", false);
                }
            }
        }
        self.checkpoint_editors();
    }
}
