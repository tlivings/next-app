use super::*;
use rune_headless::{DateValue, TimeFieldState};

impl CapturePanel {
    pub(super) fn switch_kind(&mut self, tx: &mut Tx) {
        if self.busy || self.target.is_some() {
            return;
        }
        self.draft.set_note(!self.draft.is_note());
        self.changed();
        tx.resize_window_instant(if !self.draft.is_note() && self.reminder.is_some() {
            EXPANDED_PANEL
        } else {
            PANEL
        });
        tx.focus("title", false);
    }

    pub(super) fn quick_entry(&self) {
        show(&self.panel, None);
    }

    pub(super) fn choose_destination(&mut self, field: DestinationField) {
        self.destination_request += 1;
        if self
            .worker
            .send(Request::Destinations(self.destination_request))
            .is_err()
        {
            self.error = Some("Library unavailable.");
            return;
        }
        self.destination.picker = Some(field);
        self.destination.loading = true;
    }

    pub(super) fn set_destination(
        &mut self,
        field: DestinationField,
        id: Option<String>,
        tx: &mut Tx,
    ) {
        let before = self.destination.location();
        match field {
            DestinationField::Area => self.destination.area = id,
            DestinationField::Project => {
                self.destination.project = id;
                if self.destination.inherited().is_some() {
                    self.destination.area = None;
                }
            }
        }
        if before != self.destination.location() {
            self.changed();
        }
        self.destination.picker = None;
        tx.focus("title", false);
    }

    pub(super) fn defaults_to_next(&self) -> bool {
        self.target.as_ref().is_some_and(|target| target.next)
    }

    pub(super) fn heading(&self) -> String {
        let Some(target) = &self.target else {
            return "Quick entry".into();
        };
        let mut parts = vec!["New task"];
        if target.next {
            parts.push("Next");
        }
        if self.reminder.is_some() {
            parts.push("Reminders");
        }
        if target.location != Location::Unfiled {
            parts.push(&target.label);
        }
        if parts.len() == 1 {
            parts.push("All tasks");
        }
        parts.join("   ·   ")
    }

    pub(super) fn dismiss(&mut self) {
        if self.busy {
            return;
        }
        if self
            .worker
            .send(Request::Checkpoint(self.checkpoint_request, None))
            .is_err()
        {
            self.error = Some("Couldn’t discard the local draft.");
            return;
        }
        self.reset_panel();
    }

    fn reset_panel(&mut self) {
        self.checkpoint_request += 1;
        self.note_title.clear();
        self.assignee.clear();
        self.title = TextEdit::new("");
        self.title.focused = true;
        self.draft = CaptureDraft::default();
        self.target = None;
        self.destination = Default::default();
        self.error = None;
        self.panel.hide();

        if self.reminder.take().is_some() {
            self.panel.update(|_, tx| tx.resize_window_instant(PANEL));
        }
    }

    pub(super) fn save(&mut self, make_next: bool) {
        if self.busy {
            return;
        }
        if !self.draft.is_note()
            && let Some(picker) = &self.reminder
            && let Err(message) = picker.value()
        {
            self.error = Some(message);
            return;
        }
        self.update_fields();
        if self.draft.prepare(make_next, &self.people, id).is_err() {
            self.error = Some(if self.draft.is_note() {
                "Enter a note."
            } else {
                "Enter a task title."
            });
            return;
        }
        self.busy = self
            .worker
            .send(Request::Capture(self.draft.clone()))
            .is_ok();
        self.error =
            (!self.busy).then_some("Library unavailable. Copy your draft before restarting.");
    }

    pub(super) fn saved(
        &mut self,
        operation: Option<String>,
        draft: CaptureDraft,
        result: Result<(), Error>,
        tx: &mut Tx,
    ) {
        if !self.busy || self.draft.attempt().map(|a| &a.operation_id) != operation.as_ref() {
            return;
        }
        self.draft = draft;
        self.busy = false;
        match result {
            Ok(()) => self.reset_panel(),
            Err(Error::Uncertain) => {
                self.error = Some("Save unconfirmed. Check Sync before creating another task.");
            }
            Err(Error::Invalid) => self.error = Some("Choose a valid time for that day."),
            Err(Error::Stale | Error::Missing)
                if self.draft.fields().location != Location::Unfiled =>
            {
                self.target = None;
                self.error = Some("Area or project changed. Choose again.");
                self.destination = Default::default();
                self.checkpoint();
            }
            Err(Error::ProjectClosed) => {
                self.target = None;
                self.destination = Default::default();
                self.checkpoint();
                self.error = Some("Project completed. Save again without a project or area.");
                tx.focus_when_shown("title", false);
            }
            Err(error) => {
                eprintln!("{error:?}");
                self.error =
                    Some("Couldn’t save. Check library access and free space, then retry.");
                tx.focus_when_shown("title", false);
            }
        }
    }
}

impl CapturePanel {
    pub(super) fn area_changed(&mut self, key: &str, name: Option<String>) {
        if let Some(CaptureTarget {
            location: Location::Area(id),
            label,
            ..
        }) = &mut self.target
            && id == key
        {
            if let Some(name) = name {
                *label = name;
            } else {
                self.target = None;
                self.checkpoint();
            }
        }
    }

    pub(super) fn destinations_loaded(
        &mut self,
        generation: u64,
        choices: Result<(Vec<gtd_core::Area>, Vec<gtd_core::Project>), Error>,
    ) {
        if generation != self.destination_request
            || self.destination.picker.is_none()
            || !self.destination.loading
        {
            return;
        }
        self.destination.loading = false;
        match choices {
            Ok((areas, projects)) => {
                self.destination.areas = areas;
                self.destination.projects = projects;
            }
            Err(_) => {
                self.destination.picker = None;
                self.error = Some("Couldn’t load areas and projects. Try again.");
            }
        }
    }

    pub(super) fn update_fields(&mut self) {
        self.draft.set_note_title(&self.note_title.text);
        let mut incomplete_time = false;
        let local_reminder = self.reminder.as_ref().map(|p| {
            p.value().unwrap_or_else(|_| {
                incomplete_time = true;
                p.day.to_string()
            })
        });
        self.draft.edit(CaptureFields {
            title: self.title.text.clone(),
            contextual: self.target.is_some(),
            location: self
                .target
                .as_ref()
                .map_or_else(|| self.destination.location(), |t| t.location.clone()),
            next: self.defaults_to_next(),
            assignee: self.assignee.text.clone(),
            local_reminder,
            incomplete_time,
        });
    }

    pub(super) fn changed(&mut self) {
        self.error = None;
        self.checkpoint();
    }

    pub(super) fn checkpoint(&mut self) {
        if self.busy {
            return;
        }
        let had_text = self.draft.has_text();
        self.update_fields();
        if !had_text && !self.draft.has_text() {
            return;
        }
        let draft = self.draft.has_text().then(|| self.draft.clone());
        self.checkpoint_request += 1;
        if self
            .worker
            .send(Request::Checkpoint(self.checkpoint_request, draft))
            .is_err()
        {
            self.error = Some("Library unavailable. Copy your draft before restarting.");
        }
    }

    pub(super) fn checkpoint_failed(&mut self, generation: u64) {
        if generation == self.checkpoint_request && !self.busy && self.error.is_none() {
            self.error =
                Some("Couldn’t update the local draft. Check library access and free space.");
        }
    }

    fn restore(
        &mut self,
        draft: CaptureDraft,
        org: organization::Organization,
        today: DateValue,
        tx: &mut Tx,
    ) {
        if self.busy || !self.title.text.is_empty() || !self.assignee.text.is_empty() {
            return;
        }
        let fields = draft.fields();
        self.note_title = TextEdit::new(draft.note_title());
        self.title = TextEdit::new(fields.title.clone());
        self.title.focused = true;
        self.assignee = TextEdit::new(fields.assignee.clone());
        self.reminder = fields.local_reminder.as_ref().map(|value| {
            let mut picker = reminders::Picker::new(today, Some(value));
            if fields.incomplete_time {
                picker.timed = true;
                picker.time = TimeFieldState::new(None);
            }
            picker
        });
        tx.resize_window_instant(if !draft.is_note() && self.reminder.is_some() {
            EXPANDED_PANEL
        } else {
            PANEL
        });
        self.target = fields.contextual.then(|| CaptureTarget {
            location: fields.location.clone(),
            label: org.path(&fields.location),
            next: fields.next,
            reminder: self.reminder.is_some(),
        });
        if !fields.contextual {
            let d = &mut self.destination;
            d.projects = org.projects;
            d.areas = org.areas;
            match &fields.location {
                Location::Area(id) => d.area = Some(id.clone()),
                Location::Project(id) => d.project = Some(id.clone()),
                Location::ProjectWithArea { project, area } => {
                    d.area = Some(area.clone());
                    d.project = Some(project.clone());
                }
                Location::Unfiled => (),
            }
        }
        self.draft = draft;
    }
}

pub(super) fn restore_panel(
    db: &mut (impl gtd_core::HostCommands + gtd_core::Queries),
    panel: &AppHandle<CapturePanel>,
) {
    let result = db.recover_capture(Owner).and_then(|draft| {
        let Some(draft) = draft else {
            return Ok(None);
        };
        let today = DateValue::parse(&db.local_date(now_ms())?).ok_or(Error::Invalid)?;
        let org = organization::Organization {
            areas: db.areas(Owner)?,
            projects: db.projects(Owner)?,
            ..Default::default()
        };
        Ok(Some((draft, org, today)))
    });
    match result {
        Ok(Some((draft, org, today))) => {
            panel.update(move |s, tx| s.restore(draft, org, today, tx))
        }
        Err(_) => panel.update(|s, _| s.error = Some("Couldn’t restore the local draft.")),
        Ok(None) => (),
    }
}
