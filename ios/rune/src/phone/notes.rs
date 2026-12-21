use super::*;
use gtd_core::{NoteTarget, edit_draft::NoteDraft};
use std::collections::HashMap;

struct Reply {
    draft: NoteDraft,
    text: TextEdit,
}

#[derive(Default)]
pub(super) struct Threads {
    drafts: HashMap<NoteSubject, Vec<Reply>>,
    sending: HashMap<String, (NoteSubject, Reply)>,
}

impl Threads {
    pub(super) fn pending(&self, subject: &NoteSubject) -> bool {
        self.drafts
            .get(subject)
            .is_some_and(|drafts| drafts.iter().any(|r| !r.text.text.is_empty()))
            || self.sending.values().any(|(key, _)| key == subject)
    }
    pub(super) fn restore(&mut self, editors: Vec<EditorDraft>) {
        for editor in editors {
            if let EditorDraft::Thread(draft, value) = editor {
                let subject = match &draft.target {
                    Some(NoteTarget::Reply(id)) => NoteSubject::Independent(id.clone()),
                    Some(NoteTarget::Project(id)) => NoteSubject::Project(id.clone()),
                    _ => match &draft.task_id {
                        Some(id) => NoteSubject::Task(id.clone()),
                        None => continue,
                    },
                };
                self.drafts.entry(subject).or_default().push(Reply {
                    draft,
                    text: TextEdit::new(&value),
                });
            }
        }
    }

    pub(super) fn input(&self, subject: &NoteSubject) -> Option<&TextEdit> {
        self.drafts.get(subject)?.last().map(|r| &r.text)
    }
}

impl Phone {
    pub(super) fn open_note_result(&mut self, id: &str, tx: &mut Tx) {
        self.entry = Some(id.to_owned());
        if let Some(NoteSubject::Task(task_id)) = self.entry_record().map(|note| &note.subject)
            && self.task(task_id).is_some()
        {
            self.detail = Some(task_id.clone());
            self.expanded_detail = None;
            tx.scroll_center_in_instant("thread", format!("entry-{id}"));
        }
        self.sheet = Some(Sheet::Reader);
        tx.blur();
    }

    pub(super) fn entry_record(&self) -> Option<&NoteRecord> {
        self.notes
            .iter()
            .find(|n| Some(&n.id) == self.entry.as_ref())
    }

    pub(super) fn subject(&self) -> Option<NoteSubject> {
        self.topic
            .clone()
            .or_else(|| self.detail.clone().map(NoteSubject::Task))
    }

    pub(super) fn reply_input(&mut self, subject: NoteSubject) -> &mut TextEdit {
        let drafts = self.threads.drafts.entry(subject.clone()).or_default();
        if drafts.is_empty() {
            let mut draft = NoteDraft::new(None);
            match subject {
                NoteSubject::Task(id) => draft.task_id = Some(id),
                NoteSubject::Independent(id) => draft.target = Some(NoteTarget::Reply(id)),
                NoteSubject::Project(id) => draft.target = Some(NoteTarget::Project(id)),
            }
            drafts.push(Reply {
                draft,
                text: TextEdit::default(),
            });
        }
        let current = drafts.len() - 1;
        &mut drafts[current].text
    }

    pub(super) fn checkpoint_notes(&mut self) {
        let drafts = self
            .threads
            .drafts
            .values()
            .flatten()
            .chain(self.threads.sending.values().map(|(_, r)| r))
            .filter(|r| !r.text.text.is_empty())
            .map(|r| EditorDraft::Thread(r.draft.clone(), r.text.text.clone()))
            .collect();
        self.send(Request::Editors(drafts));
    }

    pub(super) fn reply(&mut self, tx: &mut Tx) {
        if self.busy {
            return;
        }
        let Some(subject) = self.subject() else {
            return;
        };
        let Some(drafts) = self.threads.drafts.get_mut(&subject) else {
            return;
        };
        let Some(reply) = drafts.last_mut() else {
            return;
        };
        let Ok((key, command)) = reply.draft.prepare(&reply.text.text, id) else {
            return;
        };
        let Some(reply) = drafts.pop() else { return };
        self.threads.sending.insert(key.clone(), (subject, reply));
        self.error = None;
        self.checkpoint_notes();
        self.send(Request::Send(key, command.into()));
        tx.focus("reply", false);
    }

    pub(super) fn sent(&mut self, key: &str, result: Result<(), Error>, tx: &mut Tx) {
        let Some((subject, reply)) = self.threads.sending.remove(key) else {
            return;
        };
        if result.is_err() {
            self.threads.drafts.entry(subject).or_default().push(reply);
            self.error = Some("Message not sent. Return to retry.");
        } else if self.subject().as_ref() == Some(&subject) {
            tx.scroll_to_bottom_instant("thread");
        }
        self.checkpoint_notes();
    }
}
