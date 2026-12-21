use gtd_core::{
    Access::Owner, Admission, Application, CaptureDefaults, CaptureDraft, CaptureFields, Edit,
    Error, List, TaskWrite, Update, task_view::TaskSnapshot,
};

pub const NOW: i64 = 1_800_000_000_000;

pub struct Client<A> {
    pub app: A,
    pub draft: Option<CaptureDraft>,
}

impl<A: Application> Client<A> {
    pub fn launch(mut app: A) -> Self {
        let draft = app.recover_capture(Owner).unwrap();
        Self { app, draft }
    }

    pub fn begin(&mut self, title: &str, context: Option<CaptureDefaults>) -> &mut CaptureDraft {
        self.draft.get_or_insert_with(|| {
            let contextual = context.is_some();
            let defaults = context.unwrap_or_default();
            let mut draft = CaptureDraft::default();
            draft.edit(CaptureFields {
                title: title.into(),
                contextual,
                location: defaults.location,
                next: defaults.next,
                local_reminder: defaults.reminder.then(|| self.app.local_date(NOW).unwrap()),
                ..Default::default()
            });
            draft
        })
    }

    pub fn checkpoint(&mut self) {
        self.app
            .checkpoint_capture(Owner, self.draft.as_ref())
            .unwrap();
    }

    pub fn cancel(&mut self) {
        self.app.checkpoint_capture(Owner, None).unwrap();
        self.draft = None;
    }

    pub fn prepare(&mut self, id: &str) {
        let mut ids = [format!("save-{id}"), id.into()].into_iter();
        self.draft
            .as_mut()
            .unwrap()
            .prepare(false, &self.app.participants(Owner).unwrap(), || {
                ids.next().unwrap()
            })
            .unwrap();
    }

    pub fn save(&mut self, id: &str) -> Result<Admission, Error> {
        self.save_outcome(id).map(|r| r.admission)
    }

    pub fn save_outcome(&mut self, id: &str) -> Result<gtd_core::Outcome, Error> {
        self.prepare(id);
        let outcome = self
            .app
            .capture_outcome(Owner, self.draft.as_mut().unwrap(), NOW)?;
        self.draft = None;
        Ok(outcome)
    }

    pub fn snapshot(&self) -> TaskSnapshot {
        self.app
            .read_snapshot(|q| TaskSnapshot::read(q, Owner, NOW))
            .unwrap()
    }

    pub fn edit(&mut self, id: &str, op: &str, edit: Edit) -> Result<Admission, Error> {
        self.app
            .execute_outcome(
                Owner,
                TaskWrite::Update(Update {
                    task_id: id.into(),
                    operation_id: op.into(),
                    edit,
                })
                .into(),
                NOW,
            )
            .map(|r| r.admission)
    }

    pub fn rename(&mut self, id: &str, op: &str, title: &str) -> Admission {
        let snapshot = self.snapshot();
        let view = snapshot.view(List::All);
        let task = view.action_target(id).unwrap();
        let offer = view.projection(task).offers.rename.unwrap();
        self.app
            .execute_outcome(Owner, offer.command(op.into(), title.into()).into(), NOW)
            .unwrap()
            .admission
    }
}
