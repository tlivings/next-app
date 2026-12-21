use super::*;

fn capture_location(project: Option<String>, area: Option<String>) -> Location {
    match (project, area) {
        (Some(project), Some(area)) => Location::ProjectWithArea { project, area },
        (Some(project), None) => Location::Project(project),
        (None, Some(area)) => Location::Area(area),
        (None, None) => Location::Unfiled,
    }
}

impl Phone {
    fn assign(&mut self, value: Option<String>, tx: &mut Tx) {
        if let Some(Sheet::Assign(Assignment::Default(target, expected))) = &self.sheet {
            let command = gtd_core::Management::SetDefaultAssignment {
                target: target.clone(),
                expected: expected.clone(),
                assignment: value,
            };
            if let Some(retry @ LibraryWrite::Manage(_, previous)) = self.retry()
                && previous == &command
            {
                return self.write(retry.clone());
            }
            self.write(LibraryWrite::Manage(id(), command));
        } else if let Some(Sheet::Assign(Assignment::Task(task, revision))) = &self.sheet {
            let (task, revision) = (task.clone(), *revision);
            let edit = gtd_core::Edit::SetAssignment {
                revision,
                assignment: value,
            };
            if let Some(retry @ LibraryWrite::Task {
                write: TaskWrite::Update(command),
                ..
            }) = self.retry()
                && command.task_id == task
                && command.edit == edit
            {
                return self.write(retry.clone());
            }
            self.write(
                TaskWrite::Update(gtd_core::Update {
                    operation_id: id(),
                    task_id: task,
                    edit,
                })
                .into(),
            );
        } else if matches!(self.sheet, Some(Sheet::Assign(Assignment::Capture))) {
            self.change(|f| f.assignee = value.unwrap_or_default());
            self.back(tx);
        }
    }
}

impl Style {
    pub(super) fn choice(
        &self,
        key: String,
        label: &str,
        selected: bool,
        f: impl Fn(&mut Phone, &mut Tx) + 'static,
    ) -> El {
        button(key, label, f)
            .a11y_selected(selected)
            .min_h(48.)
            .px(12.)
            .fill(self.t.bg)
            .radius(12.)
            .child(
                self.label(label, 16., 500., self.t.text)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
            .child(space())
            .child(icon(if selected { &CHECK } else { &RIGHT }, 18.).color(self.blue))
    }

    fn focus_choices(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut list = col().gap(6.);
        if !s.host.project_only {
            list = list
                .child(
                    self.choice("all".into(), "Everything", s.area.is_none(), |s, tx| {
                        s.focus_area(None, tx);
                    }),
                )
                .child(self.label("Areas", 16., 650., self.t.text));
            for a in &data.areas {
                let id = a.id.clone();
                list = list.child(self.choice(
                    format!("area-{id}"),
                    &a.name,
                    s.area.as_ref() == Some(&id),
                    move |s, tx| {
                        s.focus_area(Some(id.clone()), tx);
                    },
                ));
            }
            if let Some(selected) = data
                .areas
                .iter()
                .find(|area| Some(&area.id) == s.area.as_ref())
            {
                let rename = (selected.id.clone(), selected.name.clone());
                let target = (
                    Location::Area(selected.id.clone()),
                    selected.assignment.clone(),
                );
                list = list
                    .child(self.action("Rename focused area", move |s, tx| {
                        s.edit(Sheet::RenameArea(rename.0.clone(), rename.1.clone()), &rename.1, tx);
                    }))
                    .child(self.action("Area default assignee", move |s, _| {
                        s.assignee = TextEdit::default();
                        s.assignee.insert(target.1.as_deref().unwrap_or_default());
                        s.sheet = Some(Sheet::Assign(Assignment::Default(target.0.clone(), target.1.clone())));
                    }));
            }
            list = list.child(self.action("New area", |s, tx| s.edit(Sheet::Area, "", tx)));
        }
        list = list.child(self.label("Projects", 16., 650., self.t.text));
        for p in &data.projects {
            if s.area.is_some() && p.area_id != s.area {
                continue;
            }
            let place = Location::Project(p.id.clone());
            list = list.child(self.choice(
                format!("project-{}", p.id),
                &p.name,
                s.project() == Some(&place),
                move |s, tx| {
                    s.open_project(Tab::All, place.clone(), tx);
                    s.sheet = None;
                },
            ));
        }
        if !s.host.project_only {
            list = list.child(self.action("New project", |s, tx| s.edit(Sheet::Project, "", tx)));
        }
        list
    }

    fn destination_choices(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let choosing = matches!(s.sheet, Some(Sheet::NewTaskDestination));
        let location = &s.draft.fields().location;
        let (project, direct_area) = match location {
            Location::Unfiled => (None, None),
            Location::Area(area) => (None, Some(area)),
            Location::Project(project) => (Some(project), None),
            Location::ProjectWithArea { project, area } => (Some(project), Some(area)),
        };
        let inherited = data
            .projects
            .iter()
            .find(|p| Some(&p.id) == project)
            .and_then(|p| p.area_id.as_deref());
        let mut list = col();
        if !s.host.project_only {
            let control = button("all", "Unfiled", |s, tx| {
                s.choose_capture_destination(Location::Unfiled, tx);
            });
            list = list.child(self.menu_row(control, "Unfiled", &TRAY, None,
                !choosing && *location == Location::Unfiled));
        }
        if !choosing || !data.projects.is_empty() {
            list = list.child(self.filing_section("Projects"));
        }
        let can_clear_project = !choosing && !s.host.project_only && project.is_some();
        if can_clear_project {
            let place = capture_location(None, direct_area.cloned());
            let control = button("no-project", "No project", move |s, tx| {
                s.choose_capture_destination(place.clone(), tx);
            });
            list = list.child(self.menu_row(control, "No project", &FOLDER, None, false));
        }
        for (index, p) in data.projects.iter().enumerate() {
            let keep_area = p.area_id.is_none() && !s.host.project_only;
            let place = capture_location(
                Some(p.id.clone()),
                direct_area.cloned().filter(|_| keep_area),
            );
            let selected = !choosing && *location == place;
            let control = button(format!("project-{}", p.id), &p.name,
                move |s, tx| s.choose_capture_destination(place.clone(), tx));
            let value = p.area_id.as_deref().map(|id| area(data, Some(id)));
            list = list.children((index > 0 || can_clear_project).then(|| self.menu_rule()))
                .child(self.menu_row(control, &p.name, &FOLDER, value, selected));
        }
        if let Some(inherited) = inherited.filter(|_| !choosing) {
            list = list.child(
                self.label(
                    format!(
                        "Area · {} (inherited from project)",
                        area(data, Some(inherited))
                    ),
                    16.,
                    500.,
                    self.t.text_secondary,
                )
                .pl(40.).pr(8.)
                .wrap(),
            );
        } else if !s.host.project_only && (!choosing || !data.areas.is_empty()) {
            list = list.child(self.filing_section("Areas"));
            for (index, (key, label)) in (!choosing).then_some((None, "No area")).into_iter()
                .chain(data.areas.iter().map(|a| (Some(&a.id), a.name.as_str())))
                .enumerate()
            {
                let place = capture_location(project.cloned(), key.cloned());
                let selected = !choosing && *location == place;
                let control = button(format!("capture-area-{key:?}"), label,
                    move |s, tx| s.choose_capture_destination(place.clone(), tx));
                list = list.children((index > 0).then(|| self.menu_rule()))
                    .child(self.menu_row(control, label, &GRID, None, selected));
            }
        }
        list
    }

    fn filing_section(&self, name: &str) -> El {
        self.label(name, 13., 610., self.t.text_secondary).pl(40.).pr(8.).pt(8.).wrap()
    }

    pub(super) fn menu_row(&self, control: El, name: &str, glyph: &'static Icon, value: Option<String>, selected: bool) -> El {
        let (accessory, color) = if selected { (&CHECK, self.blue) } else { (&RIGHT, self.t.text_secondary) };
        control.a11y_selected(selected)
            .min_h(52.)
            .px(8.)
            .py(8.)
            .gap(12.)
            .child(icon(glyph, 20.).color(self.t.text_secondary).shrink_by(0.))
            .child(col().grow(1.).min_w(0.).gap(2.)
                .child(self.label(name, 16., 560., self.t.text).wrap())
                .children(value.map(|value| self.settings_hint(value))))
            .child(icon(accessory, 14.).color(color).shrink_by(0.))
    }

    pub(super) fn menu_rule(&self) -> El {
        self.settings_rule().ml(40.).mr(8.)
    }

    fn menu_header(&self, title: &str, key: &str, dismiss: &'static str) -> El {
        row().items_center().gap(12.).pl(8.)
            .child(self.label(title, 19., 680., self.t.text)
                .key(key.to_owned()).role("heading").focusable(true)
                .grow(1.).min_w(0.).wrap())
            .child(self.sheet_close(dismiss))
    }

    fn sheet_close(&self, dismiss: &'static str) -> El {
        button(dismiss, dismiss, Phone::back)
            .size(44., 44.).shrink_by(0.).center()
            .child(el().size(30., 30.).radius(15.).fill(self.t.bg).center()
                .child(icon(&CLOSE, 16.).color(self.t.text_secondary)))
    }

    pub(super) fn sheet(&self, s: &Phone, data: &TaskSnapshot, sheet: &Sheet) -> El {
        let [top, right, bottom, left] = self.inset;
        let note = s.draft.is_note();
        let task_entry = matches!(sheet, Sheet::Capture) && !note;
        // Filing and reading dismiss the editor. Anchor their controls at the
        // final safe area even while UIKit animates the keyboard offscreen.
        let inset = match sheet {
            Sheet::Destination | Sheet::NewTaskDestination | Sheet::Reader => bottom,
            _ => bottom.max(self.keyboard),
        };
        let available = (self.height - top - inset - 10.).max(90.);
        let draft_saved = s.draft.has_text() && s.saved == s.checkpoint
            && s.typing_until.is_none() && s.error.is_none();
        let name = match sheet {
            Sheet::Resolve(..) => "Resolve conflict",
            Sheet::Delete(..) => "Delete",
            Sheet::Preview(..) => "Review policy",
            Sheet::Focus => "Area",
            Sheet::Actions => "Actions",
            Sheet::Convert(..) => "Convert",
            Sheet::Library => "Library",
            Sheet::Activity if s.activity_task.is_some() => "Task activity",
            Sheet::Activity | Sheet::Unseen => "Activity",
            Sheet::ViewOptions => "View settings",
            Sheet::NoteOptions | Sheet::TaskOptions => "Filter and sort",
            Sheet::ProjectOptions => "Project settings",
            Sheet::ProjectArea => "Project area",
            Sheet::RenameProject(..) => "Rename project",
            Sheet::RenameArea(..) => "Rename area",
            Sheet::BulkOrder => "Move selected tasks",
            Sheet::BulkMove => "Move selected tasks",
            Sheet::BulkAssign => "Assign selected tasks",
            Sheet::BulkCopy => "Copy selected tasks",
            Sheet::Bulk => "Selected tasks",
            Sheet::Move(..) => "Move task",
            Sheet::TaskArea(..) => "Task area",
            Sheet::ConfirmMove(..) => "Confirm move",
            Sheet::Settings | Sheet::Appearance | Sheet::Sync { .. } | Sheet::Policies => {
                return self.settings_page(s, sheet);
            }
            Sheet::Reminder(..) => "Reminder",
            Sheet::Assign(..) => "Assigned to",
            Sheet::Destination | Sheet::NewTaskDestination => "File in",
            Sheet::Area => "New area",
            Sheet::Project => "New project",
            Sheet::Capture if !s.draft.fields().contextual => "Quick entry",
            Sheet::Capture if note => "New note",
            Sheet::Capture => "New task",
            Sheet::Rename(..) => "Edit task",
            Sheet::Reader => "Note",
            Sheet::Correction(..) => "Edit note",
        };
        let mut bar = if matches!(sheet, Sheet::Capture) {
            row()
                .items_center()
                .gap(10.)
                .child(
                    button("Cancel", "Cancel", Phone::back)
                        .size(44., 44.)
                        .center()
                        .radius(22.)
                        .fill(self.t.bg)
                        .child(icon(&CLOSE, 22.).color(self.t.text)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .center()
                        .gap(2.)
                        .child(self.label(name, 17., 680., self.t.text).wrap())
                        .children((!task_entry).then(|| self.label(if draft_saved { "Draft saved" } else { "\u{a0}" },
                            13., 450., self.t.text_secondary).wrap())),
                )
                .children((!s.draft.fields().contextual).then(|| self.tool_icon(
                    if note { "Switch to task" } else { "Switch to note" },
                    if note { &TASK } else { &NOTES },
                    |s, tx| {
                        tx.instant();
                        s.draft.set_note(!s.draft.is_note());
                        s.change(|_| {});
                    },
                )))
                .child(
                    button("Save", "Save", Phone::save)
                        .min_w(if task_entry { 62. } else { 44. })
                        .min_h(44.)
                        .center()
                        .radius(22.)
                        .fill(self.blue)
                        .child(if task_entry {
                            self.label("Save", 16., 650., Color::WHITE).px(10.)
                        } else { icon(&CHECK, 22.).color(self.t.card) }),
                )
        } else if matches!(sheet, Sheet::ViewOptions) {
            self.menu_header(name, "view-settings-title", "Done")
        } else if matches!(sheet, Sheet::Destination | Sheet::NewTaskDestination) {
            let dismiss = if matches!(sheet, Sheet::Destination) { "Back" } else { "Cancel" };
            self.menu_header(name, "filing-title", dismiss)
        } else if matches!(sheet, Sheet::Activity | Sheet::Unseen) {
            row().items_center().gap(8.)
                .child(el().w(44.).shrink_by(0.))
                .child(col().grow(1.).min_w(0.).center()
                    .child(self.label(name, 17., 680., self.t.text).wrap()
                        .key("activity-title").role("heading").focusable(true)))
                .child(self.sheet_close("Cancel"))
        } else {
            row()
                .items_center()
                .child(self.action(
                    if matches!(sheet, Sheet::Focus | Sheet::NoteOptions | Sheet::TaskOptions | Sheet::ProjectOptions) {
                        "Back"
                    } else if matches!(
                        sheet,
                        Sheet::Reader
                            | Sheet::Settings
                            | Sheet::Library
                    ) {
                        "Done"
                    } else {
                        "Cancel"
                    },
                    Phone::back,
                ))
                .child(space())
                .child(self.label(name, 17., 650., self.t.text).min_w(0.).shrink())
                .child(space())
        };
        let mut body = col()
            .gap(10.)
            .key(format!("fields-{name}"))
            .min_h(0.)
            .shrink()
            .scroll(ScrollSpec::default());
        if matches!(sheet, Sheet::Activity | Sheet::Unseen) {
            let offsets = s.scroll_offsets.clone();
            let key = format!("fields-{name}");
            body = body.on_scroll_offset(move |p| {
                offsets.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.clone(), f64::from(p.offset[1]));
            });
        }
        match sheet {
            Sheet::Policies | Sheet::Preview(..) | Sheet::Delete(..) | Sheet::Resolve(..) => {
                body = body.child(self.controls(s, sheet))
            }
            Sheet::Actions => body = body.child(self.subject_actions(s, data)),
            Sheet::Convert(command) => {
                let command = command.clone();
                let text = match command {
                    gtd_core::Conversion::ToNote { .. } => {
                        "Keep the title and conversation as a note. Remove this task and cancel its reminder?"
                    }
                    gtd_core::Conversion::ToTask { .. } => "Move this conversation to a task?",
                };
                body = body
                    .child(self.label(text, 17., 450., self.t.text).wrap())
                    .child(self.action("Confirm conversion", move |s, _| {
                        s.write(LibraryWrite::Convert(command.clone()))
                    }));
            }
            Sheet::Library
            | Sheet::Activity
            | Sheet::Unseen
            | Sheet::Bulk
            | Sheet::BulkMove
            | Sheet::BulkAssign
            | Sheet::BulkCopy
            | Sheet::BulkOrder
            | Sheet::Move(..)
            | Sheet::ConfirmMove(..)
            | Sheet::NoteOptions => body = body.child(self.library(s, data, sheet)),
            Sheet::Settings | Sheet::Appearance | Sheet::Sync { .. } => unreachable!(),
            Sheet::TaskArea(..) => body = body.child(self.task_areas(s, data)),
            Sheet::Reminder(reminder) => {
                if let Reminder::Task { draft, proposed } = reminder
                    && let Some(current) = &draft.conflict {
                    body = body.child(
                        self.label(
                            format!("Current reminder · {}", current.as_deref().unwrap_or("Off")),
                            16.,
                            550.,
                            self.t.text,
                        )
                        .wrap(),
                    );
                    if let Some(proposed) = proposed.clone() {
                        body = body.child(
                            self.label(
                                format!("Your reminder · {}", proposed.as_deref().unwrap_or("Off")),
                                16.,
                                500.,
                                self.t.text,
                            )
                            .wrap(),
                        );
                        let label = if proposed.is_some() {
                            "Replace reminder"
                        } else {
                            "Clear current reminder"
                        };
                        body = body.child(self.action(label, move |s, tx| {
                            s.reminder(proposed.as_deref().unwrap_or_default(), tx);
                        }));
                    }
                }
                let saved = if matches!(reminder, Reminder::Task { .. }) {
                    s.selected().and_then(|task| task.reminder_local.as_deref())
                } else {
                    s.draft.fields().local_reminder.as_deref()
                }
                .unwrap_or_default();
                for (key, label) in [("day", "Day only"), ("date", "Date and time")] {
                    let command = format!("{key}:{saved}");
                    body = body.child(
                        self.choice(key.into(), label, false, move |s, _| s.host.call(&command)),
                    );
                }
                body = body.child(
                    self.label(
                        "Day reminders appear in Next without an alert.",
                        15.,
                        400.,
                        self.t.text_secondary,
                    )
                    .wrap(),
                );
                if !matches!(reminder, Reminder::Task { draft, .. } if draft.conflict.is_some()) && !saved.is_empty() {
                    body = body.child(self.action("Clear reminder", |s, tx| s.reminder("", tx)));
                }
            }
            Sheet::Assign(assignment) => {
                body = body
                    .child(
                        text_input(&s.assignee, TextStyle::new(17., 450.))
                            .key("assignee")
                            .label("Name or handle")
                            .single_line()
                            .placeholder("Name or @handle", self.t.text_secondary)
                            .min_h(48.)
                            .px(12.)
                            .fill(self.t.bg)
                            .radius(12.)
                            .on_edit(|s: &mut Phone| &mut s.assignee),
                    )
                    .child(self.action("Assign", |s, tx| {
                        let name = s.assignee.text.trim();
                        if !name.is_empty() {
                            s.assign(
                                Some(gtd_core::assignment_value(&s.host.read.people, name)),
                                tx,
                            );
                        }
                    }));
                if matches!(assignment, Assignment::Task(..)) {
                    body = body
                        .child(self.action("Unassigned", |s, tx| s.assign(Some(String::new()), tx)))
                        .child(
                            self.action("Use project or area default", |s, tx| s.assign(None, tx)),
                        );
                } else if matches!(assignment, Assignment::Default(..)) {
                    body = body.child(self.action("Clear default", |s, tx| s.assign(None, tx)));
                } else {
                    body = body.child(self.action("Unassigned", |s, tx| s.assign(None, tx)));
                }
                for p in &s.host.read.people {
                    let handle = format!("@{}", p.handle);
                    body = body.child(self.choice(
                        handle.clone(),
                        &format!("{} · {}", p.name, handle),
                        false,
                        move |s, tx| s.assign(Some(handle.clone()), tx),
                    ));
                }
            }
            Sheet::ViewOptions => body = body.child(self.view_options(s, data)),
            Sheet::Focus => body = body.child(self.focus_choices(s, data)),
            Sheet::Destination | Sheet::NewTaskDestination => {
                body = body.child(self.destination_choices(s, data));
            }
            Sheet::TaskOptions => body = body.child(self.task_options(s, data)),
            Sheet::ProjectOptions | Sheet::ProjectArea => {
                body = body.child(self.project_options(s, data, sheet))
            }
            Sheet::Reader => {
                if let Some(entry) = s.entry_record() {
                    body = body.child(
                        self.label(
                            format!("{} · {}", super::threads::author(entry), entry.local_time),
                            14.,
                            500.,
                            self.t.text_secondary,
                        )
                        .wrap(),
                    );
                    body = body.child(
                        self.label(entry.body.clone(), 18., 400., self.t.text)
                            .wrap_anywhere(),
                    );
                    if s.tab == Tab::Notes && s.topic.is_none() && s.detail.is_none() {
                        let subject = entry.subject.clone();
                        body = body.child(self.action("Open conversation", move |s, tx| {
                            tx.animated();
                            s.sheet = None;
                            s.topic = Some(subject.clone());
                            tx.scroll_to_bottom_instant("thread");
                        }));
                    }
                    if let Some(task) = entry.task_id.as_deref().and_then(|key| s.task(key)) {
                        let status = if task.completed_ms.is_some() {
                            "Completed"
                        } else if task.dropped.is_some() {
                            "Dropped"
                        } else if task.maybe_later {
                            "Maybe later"
                        } else if task.next {
                            "Next"
                        } else {
                            "Active"
                        };
                        let label = format!(
                            "{status} · {} · {}",
                            location(data, &task.location()),
                            area(data, task.area_id.as_deref())
                        );
                        let key = task.id.clone();
                        body = body.child(
                            button("reader-task", "Open task", move |s, tx| {
                                s.sheet = None;
                                s.return_topic = s.topic.take();
                                s.detail = Some(key.clone());
                                if let Some(id) = &s.entry {
                                    tx.scroll_center_in_instant("thread", format!("entry-{id}"));
                                }
                            })
                            .child(self.label(label, 16., 550., self.blue).wrap()),
                        );
                        if let Some(deadline) =
                            s.host.read.automation.completion_expiry.get(&task.id)
                        {
                            body = body.child(
                                self.label(
                                    format!("Scheduled for cleanup · {deadline}"),
                                    15.,
                                    500.,
                                    self.t.text_secondary,
                                )
                                .wrap(),
                            );
                        }
                    }
                    let mut siblings = s
                        .notes
                        .iter()
                        .rev()
                        .filter(|note| !note.title_only && note.subject == entry.subject)
                        .peekable();
                    let mut previous = None;
                    while let Some(note) = siblings.next() {
                        if note.id == entry.id {
                            for (label, sibling) in [
                                ("Previous note", previous),
                                ("Next note", siblings.peek().copied()),
                            ] {
                                if let Some(sibling) = sibling {
                                    let key = sibling.id.clone();
                                    body = body.child(self.action(label, move |s, tx| {
                                        tx.instant();
                                        s.entry = Some(key.clone());
                                        tx.scroll_to_y("fields-Note", 0.);
                                    }));
                                }
                            }
                            break;
                        }
                        previous = Some(note);
                    }
                    bar = bar.child(self.tool_icon("Copy note", &COPY, |s, _| {
                        if let Some(entry) = s.entry_record() {
                            s.host.call(&format!("copy:{}", entry.body))
                        }
                    }));
                    if !entry.completion {
                        if !s.host.replica {
                            let deletion = entry.delete_offer(id());
                            let body_text = entry.body.clone();
                            body = body.child(self.action("Delete note", move |s, _| {
                                s.sheet = Some(Sheet::Delete(body_text.clone(), deletion.clone()))
                            }));
                        }
                        bar = bar.child(self.tool_icon("Edit", &PENCIL, |s, tx| {
                            if let Some(n) = s.entry_record() {
                                let text = n.body.clone();
                                s.edit(Sheet::Correction(NoteDraft::edit(n)), &text, tx);
                            }
                        }));
                    }
                    bar = bar.child(self.activity_button(s, data)).child(self.view_settings_button());
                }
            }
            _ => {
                let conflict = match sheet {
                    Sheet::Rename(draft) => draft.conflict.as_ref(),
                    Sheet::Correction(draft) => draft.conflict.as_ref(),
                    _ => None,
                };
                if !matches!(sheet, Sheet::Capture) {
                    bar = bar.child(self.action(
                        if conflict.is_some() {
                            "Replace"
                        } else {
                            "Save"
                        },
                        Phone::save,
                    ));
                }
                if let Some(current) = conflict {
                    body = body.child(
                        self.label(
                            format!("Current version\n{current}"),
                            16.,
                            550.,
                            self.t.text,
                        )
                        .wrap(),
                    );
                }
                let multiline = matches!(sheet, Sheet::Correction(..)) || (matches!(sheet, Sheet::Capture) && note);
                let placeholder = if multiline {
                    "Write a note…"
                } else if matches!(
                    sheet,
                    Sheet::Area | Sheet::Project | Sheet::RenameArea(..) | Sheet::RenameProject(..)
                ) {
                    "Name"
                } else if matches!(sheet, Sheet::Capture) {
                    "What do you need to do?"
                } else {
                    "Task title"
                };
                let capture = matches!(sheet, Sheet::Capture);
                let editor_height = if task_entry {
                    (available - 230. * self.scale).max(112. * self.scale)
                } else {
                    (83. * self.scale).clamp(96., 136.)
                };
                let field = text_input(
                        &s.input,
                        TextStyle::new(if task_entry { 22. } else if capture { 21. } else { 19. } * self.scale, 500.),
                    )
                    .key("editor")
                    .label("Title")
                    .placeholder(placeholder, self.t.text_secondary)
                    .return_inserts_newline(multiline)
                    .color(self.t.text)
                    .caret(self.blue, self.blue.alpha(0.2))
                    .min_h(if capture { editor_height } else { 58. })
                    .px(if capture { 4. } else { 12. })
                    .py(if task_entry { 20. } else if capture { 6. } else { 14. })
                    .radius(14.)
                    .fill(if capture { self.t.card } else { self.t.bg })
                    .on_edit(|s: &mut Phone| &mut s.input)
                    .on_input_change(Phone::typed)
                    .on_submit(Phone::save);
                body = body.child(if task_entry {
                    rune::auto_grow(field, 1, 6).min_h(editor_height).max_h(editor_height)
                } else {
                    field.max_h(if capture { editor_height } else { 136. })
                });
                if matches!(sheet, Sheet::Capture) {
                    let fields = s.draft.fields();
                    let mut dest = match &fields.location {
                        Location::Project(id) | Location::ProjectWithArea { project: id, .. }
                            if !data.projects.iter().any(|p| &p.id == id) =>
                        {
                            "Unavailable project".into()
                        }
                        target => location(data, target),
                    };
                    let parent = match &fields.location {
                        Location::Project(id) => data
                            .projects
                            .iter()
                            .find(|p| p.id == *id)
                            .and_then(|p| p.area_id.as_deref()),
                        Location::ProjectWithArea { area, .. } => Some(area.as_str()),
                        _ => None,
                    };
                    if let Some(parent) = parent {
                        dest = format!("{dest} · {}", area(data, Some(parent)));
                    }
                    let destination = button("destination", &dest, |s, tx| {
                        tx.instant();
                        s.sheet = Some(Sheet::Destination);
                        tx.blur();
                    });
                    if !note {
                        body = body
                            .child(self.label(if draft_saved { "Draft saved" } else { "\u{a0}" }, 13., 450., self.t.text_secondary))
                            .child(self.settings_rule())
                            .child(destination.min_h(44.).gap(9.)
                                .child(icon(&FOLDER, 18.).color(self.t.text_secondary))
                                .child(self.label("Destination", 16., 550., self.t.text))
                                .child(space())
                                .child(self.label(dest, 15., 450., self.t.text_secondary).min_w(0.).shrink().truncate())
                                .child(icon(&RIGHT, 15.).color(self.t.text_secondary)));
                        let next = button("next", "Next", |s, _| s.change(|f| f.next = !f.next))
                            .role("switch")
                            .checked(fields.next);
                        let next = self.capture_chip(next, &UP, "Next", fields.next);
                        let when = button("when", "Reminder", |s, tx| {
                            tx.blur();
                            tx.instant();
                            s.sheet = Some(Sheet::Reminder(Reminder::Capture));
                        });
                        let when = self.capture_chip(
                            when,
                            &BELL,
                            fields.local_reminder.as_deref().unwrap_or("Reminder"),
                            fields.local_reminder.is_some(),
                        );
                        let who = button("who", "Assigned to", |s, tx| {
                            tx.blur();
                            s.assignee = TextEdit::default();
                            s.sheet = Some(Sheet::Assign(Assignment::Capture));
                        });
                        let who = self.capture_chip(
                            who,
                            &PERSON,
                            if fields.assignee.is_empty() {
                                "Assigned to"
                            } else {
                                &fields.assignee
                            },
                            !fields.assignee.is_empty(),
                        );
                        if self.scale > 1.25 {
                            body = body.child(next).child(when).child(who);
                        } else {
                            body = body.child(
                                row()
                                    .gap(8.)
                                    .flex_wrap()
                                    .child(next)
                                    .child(when.shrink())
                                    .child(who.shrink()),
                            );
                        }
                    } else {
                        body = body.child(self.capture_chip(destination, &FOLDER, &dest, false));
                    }

                }
            }
        }
        let mut content = col()
            .key(format!("modal-{name}"))
            // Keep the accessibility frames of controls inside the modal stationary.
            .transition(Transition::opacity())
            .transition_motion(Curve::tween(0.18, Easing::EASE_OUT), Curve::tween(0.15, Easing::EASE_IN))
            .modal_tx(false, Phone::back)
            .a11y_modal()
            .fill(self.t.card)
            .radius(22.)
            .px(if task_entry { 20. } else { 14. })
            .py(14.)
            .gap(8.)
            .max_h(if task_entry { available } else { (available - 8.).max(90.) })
            .child(bar);
        if task_entry {
            content = content.h(available);
        }
        if matches!(sheet, Sheet::Activity | Sheet::Unseen)
            && let Some(message) = s.host.pull_message
        {
            content = content.child(row().center()
                .child(self.label(message, 14., 600., self.blue).wrap()));
        }
        if let Some(err) = s.error {
            content = content.child(self.label(err, 15., 500., self.t.text).wrap());
            if let Some(commands) = s.retry_batch().cloned() {
                content = content
                    .child(self.action("Retry batch", move |s, _| s.batch(commands.clone())));
            }
        }
        col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .pl(left + if matches!(sheet, Sheet::Capture) { 0. } else { 10. })
            .pr(right + if matches!(sheet, Sheet::Capture) { 0. } else { 10. })
            .pb(inset + if matches!(sheet, Sheet::Capture) { 0. } else { 6. })
            .fill(Color::BLACK.alpha(0.26))
            .child(space())
            .child(content.child(body))
    }

    fn capture_chip(&self, button: El, image: &'static Icon, title: &str, selected: bool) -> El {
        button
            .min_w(0.)
            .px(11.)
            .py(9.)
            .gap(6.)
            .radius(22.)
            .fill(if selected {
                self.blue.alpha(0.12)
            } else {
                self.t.bg
            })
            .child(icon(image, 17.).color(if selected {
                self.blue
            } else {
                self.t.text_secondary
            }))
            .child(
                self.label(
                    title,
                    15.,
                    550.,
                    if selected { self.blue } else { self.t.text },
                )
                .min_w(0.)
                .shrink()
                .truncate(),
            )
    }

    fn task_areas(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut list = col().gap(6.);
        let (Some(Sheet::TaskArea(key, offer)), Some(task)) = (&s.sheet, s.selected()) else {
            return list;
        };
        for choice in std::iter::once(None).chain(data.areas.iter().map(Some)) {
            let target = choice.map(|area| area.id.clone());
            let label = choice.map_or("No area", |area| area.name.as_str());
            let selected = target == task.area_id;
            let key = key.clone();
            let offer = *offer;
            list = list.child(self.choice(
                format!("task-area-{target:?}"),
                label,
                selected,
                move |s, tx| {
                    if selected {
                        return s.back(tx);
                    }
                    s.write_task_edit(key.clone(), offer.edit(target.clone()));
                },
            ));
        }
        list
    }
}
