use super::*;
use gtd_core::{Reminders, edit_draft::ReminderDraft};

use rune_headless::{CalendarMonth, DateValue, TimeFieldState, TimeValue};

pub struct Picker {
    pub today: DateValue,
    pub day: DateValue,
    pub month: CalendarMonth,
    pub timed: bool,
    pub time: TimeFieldState,
}

impl Picker {
    pub fn new(today: DateValue, saved: Option<&str>) -> Self {
        let (day, time) = saved.map_or((today, None), |value| {
            let mut parts = value.split_whitespace();
            (
                DateValue::parse(parts.next().unwrap()).unwrap(),
                parts.next().and_then(TimeValue::parse),
            )
        });
        Self {
            today,
            day,
            month: CalendarMonth::from_date(day),
            timed: time.is_some(),
            time: TimeFieldState::new(time.or_else(|| TimeValue::hm(9, 0))),
        }
    }

    pub fn select(&mut self, day: DateValue) {
        self.day = day;
        self.month = CalendarMonth::from_date(day);
    }

    pub fn value(&self) -> Result<String, &'static str> {
        if !self.timed {
            return Ok(self.day.to_string());
        }
        let time = self.time.value().ok_or("Choose a time or turn Time off.")?;
        Ok(format!("{} {}", self.day, time.format_24(false)))
    }
}

pub trait Pick: 'static {
    fn picker(&mut self) -> &mut Picker;
    fn reminder_changed(&mut self) {}
}

impl Pick for Home {
    fn reminder_changed(&mut self) {
        self.checkpoint_editors();
    }
    fn picker(&mut self) -> &mut Picker {
        &mut self.reminder.as_mut().unwrap().picker
    }
}

impl Pick for CapturePanel {
    fn reminder_changed(&mut self) {
        self.changed();
    }
    fn picker(&mut self) -> &mut Picker {
        self.reminder.as_mut().unwrap()
    }
}

impl CapturePanel {
    pub fn toggle_reminder(&mut self, tx: &mut Tx) {
        if self.busy {
            return;
        }
        if self.reminder.take().is_some() {
            tx.resize_window(PANEL);
        } else if let Some(today) = self.today {
            self.reminder = Some(Picker::new(today, None));
            tx.resize_window(EXPANDED_PANEL);
        }
        self.changed();
    }
}

pub struct Draft {
    pub edit: ReminderDraft,
    pub picker: Picker,
}

impl Home {
    pub fn reminders(&self) -> Reminders<'_> {
        self.task_view().reminders()
    }

    pub fn begin_reminder(&mut self) {
        if self.editing() || self.pending {
            return;
        }
        let Some(task) = self.detail() else { return };
        let today = DateValue::parse(&self.today).unwrap();
        self.reminder = Some(Draft {
            edit: ReminderDraft::new(task),
            picker: Picker::new(today, task.reminder_local.as_deref()),
        });
    }

    pub fn remind_later(&mut self) {
        self.begin_reminder();
        if let Some(draft) = &mut self.reminder {
            draft.picker.select(draft.picker.today.add_days(1).unwrap());
            self.checkpoint_editors();
        }
    }

    pub fn cancel_reminder(&mut self) {
        if !self.pending {
            self.reminder = None;
            self.checkpoint_editors();
            self.status = None;
            if self.detail().is_none() {
                self.close();
            }
        }
    }

    pub fn save_reminder(&mut self) {
        let Some(draft) = &self.reminder else { return };
        if self.pending {
            return;
        }
        match draft.picker.value() {
            Ok(value) => self.submit_reminder(Some(value)),
            Err(message) => self.status = Some(message),
        }
    }

    pub fn clear_reminder(&mut self) {
        self.submit_reminder(None);
    }

    fn submit_reminder(&mut self, local: Option<String>) {
        if self.pending {
            return;
        }
        let Some(draft) = &mut self.reminder else {
            return;
        };
        let save = draft.edit.prepare(local, id);
        self.checkpoint_editors();
        self.pending = self.worker.send(Request::Reminder(save)).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.");
        }
    }

    pub fn review_reminder(&mut self) {
        let Some(draft) = &mut self.reminder else {
            return;
        };
        if let Some(task) = self.data.tasks.iter().find(|t| t.id == draft.edit.task_id)
            && draft.edit.changed_elsewhere(task)
        {
            self.status = Some("Reminder changed. Review the saved value before replacing it.");
            return;
        }
        self.cancel_reminder();
        self.status = Some("Reminder changed. Review the task before trying again.");
    }
}
