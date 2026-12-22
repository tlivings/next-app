use super::*;
use gtd_core::{
    Edit, MoveSource, Placement, ReorderView, ReviewCommand, Update,
    task_view::{Filter, NoteSort, TaskView},
};

pub(super) fn title(list: List) -> &'static str {
    match list {
        List::Next => "Next",
        List::All => "All tasks",
        List::Reminders => "Reminders",
        List::History => "Completed",
        List::Dropped => "Dropped",
        List::MaybeLater => "Maybe later",
    }
}
pub(super) fn update(task_id: String, edit: Edit) -> TaskWrite {
    TaskWrite::Update(Update {
        operation_id: id(),
        task_id,
        edit,
    })
}

fn reorder(
    view: &TaskView<'_>,
    source: MoveSource,
    anchor: &Task,
    side: Placement,
) -> Option<LibraryWrite> {
    let key = view.view().sort_view()?;
    let mode = view.data.ordering.mode(&key);
    Some(LibraryWrite::ReorderView(ReorderView {
        operation_id: id(),
        view: key,
        source,
        anchor: anchor.id.clone(),
        side,
        visible: view
            .visible()
            .filter(|task| view.can_reorder_with(task, anchor))
            .map(|task| task.id.clone())
            .collect(),
        mode,
        grouped: view.grouped(),
    }))
}

impl Phone {
    pub(in crate::phone) fn open_activity(&mut self, page: Sheet, tx: &mut Tx) {
        tx.blur();
        if !matches!(self.sheet, Some(Sheet::Activity | Sheet::Unseen)) {
            tx.animated();
            self.activity_return = self.sheet.take().filter(|sheet| matches!(sheet, Sheet::Library | Sheet::Reader));
        } else {
            tx.scroll_to_y("fields-Activity", 0.);
            self.animate_panel(tx);
        }
        self.activity_task = None;
        if matches!(page, Sheet::Activity) {
            self.activity_limit = 100;
            self.send(Request::Activity(None, self.activity_limit));
        }
        self.sheet = Some(page);
    }

    pub(super) fn toggle_selection(&mut self, key: &str) {
        if let Some(ids) = self.selection[self.tab as usize].as_mut()
            && !ids.remove(key)
        {
            ids.insert(key.into());
        }
    }
    pub(super) fn batch(&mut self, commands: Vec<TaskWrite>) {
        if commands.is_empty() || self.busy {
            return;
        }
        let commands = match self.retry_batch() {
            Some(previous)
                if previous.len() == commands.len()
                    && previous.iter().zip(&commands).all(|(before, after)| {
                        match (before, after) {
                            (TaskWrite::Update(a), TaskWrite::Update(b)) => {
                                a.task_id == b.task_id && a.edit == b.edit
                            }
                            _ => before == after,
                        }
                    }) =>
            {
                previous.clone()
            }
            _ => commands,
        };
        self.busy = true;
        self.error = None;
        self.attempt = Some(Attempt::Batch(commands.clone(), self.prepare_undo(&commands)));
        self.send(Request::Batch(commands));
    }
    pub(super) fn review(&mut self, command: ReviewCommand) {
        self.write(LibraryWrite::review(
            self.area.clone(),
            id(),
            command,
            || getrandom::u64().expect("system random source"),
        ));
    }
    fn move_task(&mut self, destination: Location, confirmed: bool) {
        if let Some(Sheet::Move(offer) | Sheet::ConfirmMove(offer, _)) = &self.sheet {
            if !confirmed && offer.requires_confirmation(&destination) {
                self.sheet = Some(Sheet::ConfirmMove(offer.clone(), destination));
            } else {
                self.write_task_edit(offer.task_id.clone(), offer.clone().edit(destination));
            }
        }
    }
}

impl Style {
    fn library_row(
        &self,
        key: impl Into<String>,
        name: &str,
        symbol: &'static Icon,
        count: Option<usize>,
        action: impl Fn(&mut Phone, &mut Tx) + 'static,
    ) -> El {
        button(key, name, action)
            .help(count.map_or_else(String::new, |count| {
                format!("{count} {}", if count == 1 { "item" } else { "items" })
            }))
            .gap(12.)
            .min_h(52.)
            .px(14.)
            .py(8.)
            .child(icon(symbol, 20.).color(self.blue))
            .child(
                self.label(name, 16., 450., self.t.text)
                    .truncate()
                    .min_w(0.)
                    .grow(1.),
            )
            .children(
                count.map(|count| self.label(count.to_string(), 15., 450., self.t.text_secondary)),
            )
            .child(icon(&RIGHT, 14.).color(self.t.text_secondary))
    }

    pub(super) fn library_home(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let divider = || el().h(1.).fill(self.t.separator).ml(14.).mr(14.);
        let group = || col().fill(self.t.card).radius(17.);
        let view = s.task_view(data);
        let reminders = view.reminders();
        let mut primary = group()
            .child(self.library_row("view-Next", "Next", &UP, Some(view.count(List::Next)),
                |s, tx| s.switch_tab(Tab::Next, true, tx)))
            .child(divider())
            .child(self.library_row(
                "view-All",
                "All tasks",
                &ALL,
                Some(view.count(List::All)),
                |s, tx| {
                    s.open_list(List::All, tx);
                },
            ))
            .child(divider())
            .child(self.library_row(
                "view-Reminders",
                "Reminders",
                &BELL,
                Some(reminders.upcoming.len()),
                |s, tx| {
                    s.open_list(List::Reminders, tx);
                },
            ))
            .child(divider())
            .child(self.library_row("view-Notes", "Notes", &NOTES, None,
                |s, tx| s.switch_tab(Tab::Notes, true, tx)))
            .children((!s.host.project_only).then(|| divider()))
            .children((!s.host.project_only).then(|| {
                let window = s
                    .host
                    .read
                    .reviews
                    .iter()
                    .find(|window| window.area == s.area);
                self.library_row(
                    "review",
                    "Review",
                    &COMPASS,
                    window.map(|window| window.items.len()),
                    Phone::open_review,
                )
            }))
            .child(divider())
            .child(
                button(
                    "library-more",
                    if s.library_more_open {
                        "Collapse More"
                    } else {
                        "Expand More"
                    },
                    |s, tx| {
                        tx.instant();
                        s.library_more_open = !s.library_more_open;
                    },
                )
                .expanded(s.library_more_open)
                .gap(12.)
                .min_h(52.)
                .px(14.)
                .py(8.)
                .child(icon(&MORE, 20.).color(self.blue))
                .child(self.label("More", 16., 450., self.t.text).grow(1.))
                .child(
                    icon(if s.library_more_open { &DOWN } else { &RIGHT }, 14.)
                        .color(self.t.text_secondary),
                ),
            );
        if s.library_more_open {
            for (kind, symbol) in [
                (List::MaybeLater, &CLOCK),
                (List::History, &CHECK),
                (List::Dropped, &TRAY),
            ] {
                primary = primary.child(divider()).child(
                    self.library_row(
                        format!("view-{kind:?}"),
                        title(kind),
                        symbol,
                        Some(view.count(kind)),
                        move |s, tx| s.open_list(kind, tx),
                    )
                    .pl(30.),
                );
            }
        }
        let mut projects = group();
        let visible = data
            .projects
            .iter()
            .filter(|project| s.area.is_none() || project.area_id == s.area)
            .collect::<Vec<_>>();
        let ordered = std::sync::Arc::<[String]>::from(
            visible
                .iter()
                .map(|project| project.id.clone())
                .collect::<Vec<_>>(),
        );
        for (index, project) in visible.iter().enumerate() {
            let place = Location::Project(project.id.clone());
            if index > 0 {
                projects = projects.child(divider());
            }
            projects = projects.child(self.library_row(
                format!("project-{}", project.id),
                &project.name,
                &FOLDER,
                Some(project.count),
                move |s, tx| s.open_project(Tab::All, place.clone(), tx),
            ));
            if s.arranging_projects && !s.host.project_only {
                let mut controls = row().px(10.).gap(8.).flex_wrap();
                for (direction, side, anchor) in [
                    (
                        "up",
                        Placement::Before,
                        index.checked_sub(1).and_then(|i| visible.get(i)),
                    ),
                    ("down", Placement::After, visible.get(index + 1)),
                ] {
                    if let Some(anchor) = anchor {
                        let key = project.id.clone();
                        let target = anchor.id.clone();
                        let ordered = ordered.clone();
                        controls = controls.child(
                            button(
                                format!("project-order-{direction}-{key}"),
                                &format!("Move {} {direction}", project.name),
                                move |s, _| {
                                    s.write(LibraryWrite::ReorderView(ReorderView {
                                        operation_id: id(),
                                        view: gtd_core::SortView::Projects,
                                        source: MoveSource::One(key.clone()),
                                        anchor: target.clone(),
                                        side,
                                        visible: ordered.to_vec(),
                                        mode: gtd_core::SortMode::Custom,
                                        grouped: false,
                                    }))
                                },
                            )
                            .size(44., 44.).center()
                            .child(icon(if direction == "up" { &UP } else { &DOWN }, 20.).color(self.blue)),
                        );
                    }
                }
                projects = projects.child(controls);
            }
        }
        let mut home = col().gap(18.).pb(8.).children((!s.arranging_projects).then_some(primary));
        if !visible.is_empty() || !s.host.project_only {
            let heading = row().items_center().flex_wrap().child(
                self.label("Projects", 17., 620., self.t.text)
                    .role("heading")
                    .wrap_anywhere()
                    .min_w(0.)
                    .grow(1.),
            );
            home = home.child(col().gap(4.).child(heading).child(projects));
        }
        home
    }


    pub(super) fn tools(&self, s: &Phone) -> El {
        let mut tools = row().items_center().gap(2.).min_w(0.).flex_wrap();
        if s.library_home() {
            let visible = s.data.as_ref().into_iter().flat_map(|data| &data.projects)
                .filter(|p| s.area.is_none() || p.area_id == s.area).count();
            if !s.host.project_only {
                if visible > 1 || s.arranging_projects {
                    tools = tools.child(self.tool_icon(
                        if s.arranging_projects {
                            "Done"
                        } else {
                            "Reorder"
                        },
                        if s.arranging_projects { &CHECK } else { &REORDER },
                        |s, tx| {
                            tx.instant();
                            s.arranging_projects = !s.arranging_projects;
                        },
                    ));
                }
                if !s.arranging_projects {
                    tools = tools.child(button("new-project", "New project", |s, tx| s.edit(Sheet::Project, "", tx))
                        .size(44., 44.).center().child(icon(&NEW_PROJECT, 21.).color(self.blue)));
                }
            }
            return tools;
        }
        if s.in_review() {
            return self.review_tools(s, tools);
        }
        if s.tab == Tab::Notes {
            if let Some(undo @ gtd_core::Conversion::ToTask { subject, .. }) = &s.undo_conversion {
                let subject = NoteSubject::Independent(subject.clone());
                if s.notes.iter().any(|n| n.subject == subject) && !s.threads.pending(&subject) {
                    let command = undo.clone();
                    tools = tools.child(self.tool_icon("Undo conversion", &UNDO, move |s, _| {
                        s.write(LibraryWrite::Convert(command.clone()))
                    }));
                }
            }
            return tools
                .child(if s.notes_selection.is_some() {
                    self.tool_icon("Cancel", &CLOSE, |s, tx| {
                        tx.instant();
                        s.notes_selection = None;
                    })
                } else {
                    self.tool_icon("Select", &SELECT, |s, tx| {
                        tx.instant();
                        tx.blur();
                        s.notes_selection = Some(Default::default());
                    })
                });
        }
        if s.tab == Tab::Search && s.project().is_none() {
            return el();
        }
        if let Some(selection) = s.selected_ids() {
            return row()
                .gap(6.)
                .child(self.tool_icon("Cancel", &CLOSE, |s, _| s.set_selection(false)))
                .child(if selection.is_empty() {
                    el().size(44., 44.).center().child(icon(&MORE, 21.).color(self.t.text_secondary))
                } else {
                    self.tool_icon("Actions", &MORE, |s, tx| {
                        tx.instant();
                        s.sheet = Some(Sheet::Bulk)
                    })
                });
        }
        if s.action_undo().is_some() {
            tools = tools.child(self.tool_icon("Undo task change", &UNDO, Phone::undo_action))
                .child(self.tool_icon("Dismiss undo", &CLOSE, |s, _| s.undo = None));
        }
        let mut undo = vec![];
        for slot in s.completion.iter().flat_map(|undo| &undo.slots) {
            if let Some(task) = s.task(&slot.id)
                && let Some(data) = &s.data
                && let Some(edit) = data
                    .view(List::History)
                    .projection(task)
                    .offers
                    .reopen
                    .and_then(|o| o.edit(slot))
            {
                undo.push(update(task.id.clone(), edit));
            }
        }
        if !undo.is_empty() {
            tools = tools.child(self.tool_icon("Undo", &UNDO, move |s, _| s.batch(undo.clone())));
        }
        if s.current_list() != List::History {
            tools = tools.child(self.tool_icon("Select", &SELECT, |s, tx| {
                tx.instant();
                s.set_selection(true)
            }));
        }
        if let Some(Location::Project(project)) = s.project() {
            let subject = NoteSubject::Project(project.clone());
            tools = tools.child(
                button("project-notes", "Project notes", move |s, tx| {
                    s.topic = Some(subject.clone());
                    tx.scroll_to_bottom_instant("thread");
                })
                .size(44., 44.)
                .center()
                .child(icon(&NOTES, 20.).color(self.blue)),
            );
        }
        if s.tab == Tab::All {
            tools = tools.child(self.tool_icon("Browse", &BOOKS, |s, _| s.sheet = Some(Sheet::Library)));
        }
        tools
    }

    pub(super) fn more_actions(&self, s: &Phone, data: &TaskSnapshot, task: &Task) -> El {
        let view = s.task_view(data);
        let offers = view.projection(task).offers;
        let mut list = col().gap(6.);
        if let Some(settle) = offers.settle
            && task.reminder_ms.is_some_and(|ms| ms <= data.clock_ms)
        {
            let command = settle.command(id(), false);
            let next = settle.command(id(), true);
            list = list
                .child(self.action("Acknowledge reminder", move |s, _| {
                    s.write(command.clone().into())
                }))
                .child(self.action("Dismiss reminder and make Next", move |s, _| {
                    s.write(next.clone().into())
                }));
        }
        if let Some(events) = data.data.unseen.get(&task.id) {
            let commands: Vec<_> = events
                .iter()
                .map(|event| update(event.task_id.clone(), event.mark_seen()))
                .collect();
            list = list.child(self.action("Mark seen", move |s, _| s.batch(commands.clone())));
        }
        let key = task.id.clone();
        list = list.child(self.action("View all task activity", move |s, tx| {
            tx.blur();
            s.activity_task = Some(key.clone());
            s.activity_limit = 100;
            s.host.read.activity.clear();
            s.sheet = Some(Sheet::Activity);
            s.send(Request::Activity(s.activity_task.clone(), s.activity_limit));
        }));
        if !s.host.project_only
            && let Some(m) = view.move_offer(task)
        {
            list = list.child(self.action("Move task", move |s, tx| {
                tx.blur();
                s.sheet = Some(Sheet::Move(m.clone()))
            }));
        }
        for (name, offer) in [
            (
                if task.maybe_later {
                    "Return to active"
                } else if task.reminder_ms.is_some() {
                    "Maybe later (clears reminder)"
                } else {
                    "Maybe later"
                },
                offers.toggle_later,
            ),
            ("Drop task", offers.drop_task),
            ("Restore task", offers.restore),
        ] {
            if let Some(o) = offer {
                let command = o.command(id());
                list = list.child(self.action(name, move |s, _| s.write(command.clone().into())));
            }
        }
        let rows: Vec<_> = view.visible().collect();
        if let Some(i) = rows.iter().position(|t| t.id == task.id) {
            let mut buttons = row().center();
            for (name, index, side) in [
                ("Move up", i.wrapping_sub(1), Placement::Before),
                ("Move down", i + 1, Placement::After),
            ] {
                if let Some(target) = rows.get(index)
                    && view.can_reorder_with(task, target)
                {
                    if let Some(command) =
                        reorder(&view, MoveSource::One(task.id.clone()), target, side)
                    {
                        buttons =
                            buttons.child(self.action(name, move |s, _| s.write(command.clone())));
                    }
                }
            }
            list = list.child(buttons);
        }
        list
    }

    pub(super) fn library(&self, s: &Phone, data: &TaskSnapshot, sheet: &Sheet) -> El {
        let mut list = col().gap(7.);
        let view = s.task_view(data);
        match sheet {
            Sheet::Library => {
                for (tab, name) in [(Tab::Next, "Next"), (Tab::Notes, "Notes")] {
                    list = list.child(self.choice(format!("view-{name}"), name, false,
                        move |s, tx| s.switch_tab(tab, true, tx)));
                }
                for kind in [
                    List::All,
                    List::Reminders,
                    List::MaybeLater,
                    List::History,
                    List::Dropped,
                ] {
                    list = list.child(self.choice(
                        format!("view-{kind:?}"),
                        title(kind),
                        s.current_list() == kind,
                        move |s, tx| s.open_list(kind, tx),
                    ));
                }
                list = list.child(self.action("Activity", |s, tx| s.open_activity(Sheet::Unseen, tx)));
                if !s.host.project_only {
                    list = list.child(self.action("Review", Phone::open_review));
                }
            }
            Sheet::Move(offer) => {
                for place in std::iter::once(Location::Unfiled)
                    .chain(data.areas.iter().map(|a| Location::Area(a.id.clone())))
                    .chain(
                        data.projects
                            .iter()
                            .map(|p| Location::Project(p.id.clone())),
                    )
                {
                    list = list.child(self.choice(
                        format!("move-{place:?}"),
                        &location(data, &place),
                        offer.expected == place,
                        move |s, _| s.move_task(place.clone(), false),
                    ));
                }
            }
            Sheet::ConfirmMove(_, place) => {
                let place = place.clone();
                list = list
                    .child(
                        self.label(
                            format!(
                                "Remove from this project and move to {}?",
                                location(data, &place)
                            ),
                            17.,
                            500.,
                            self.t.text,
                        )
                        .wrap(),
                    )
                    .child(self.action("Move", move |s, _| s.move_task(place.clone(), true)));
            }
            Sheet::Activity | Sheet::Unseen => {
                if s.activity_task.is_none() {
                    let mut scope = row().gap(4.).px(4.).py(4.).radius(14.).fill(self.t.bg);
                    for (label, candidate) in
                        [("Unseen", Sheet::Unseen), ("All activity", Sheet::Activity)]
                    {
                        let selected = matches!((&candidate, sheet),
                            (Sheet::Activity, Sheet::Activity) | (Sheet::Unseen, Sheet::Unseen));
                        scope = scope.child(
                            button(format!("activity-{label}"), label, move |s, tx| {
                                if !selected {
                                    s.open_activity(candidate.clone(), tx);
                                }
                            })
                            .grow(1.)
                            .min_w(0.)
                            .center()
                            .radius(11.)
                            .a11y_selected(selected)
                            .fill(if selected {
                                self.t.card
                            } else {
                                Color::TRANSPARENT
                            })
                            .child(
                                self.label(
                                    label,
                                    15.,
                                    600.,
                                    if selected {
                                        self.t.text
                                    } else {
                                        self.t.text_secondary
                                    },
                                )
                                .wrap(),
                            ),
                        );
                    }
                    list = list.child(scope);
                }
                let scope = list;
                let fade = Curve::tween(0.16, Easing::EASE_OUT);
                list = col().gap(7.).key(if matches!(sheet, Sheet::Unseen) {
                    "unseen-events"
                } else {
                    "all-events"
                }).transition(Transition::opacity()).transition_motion(fade, fade);
                let mut events: Vec<_> = if matches!(sheet, Sheet::Unseen) {
                    data.data.unseen.values().flatten().collect()
                } else if s.host.read.activity_task == s.activity_task {
                    s.host.read.activity.iter().collect()
                } else {
                    Vec::new()
                };
                events.retain(|e| {
                    s.activity_task.is_some() || s.area.is_none() || s.area == e.area_id
                });
                events.sort_by_key(|e| std::cmp::Reverse(e.sequence));
                if matches!(sheet, Sheet::Unseen) {
                    // Fold events for each task together, with the most recent group first.
                    let mut newest = HashMap::new();
                    let mut mark_all = Vec::new();
                    for event in &events {
                        newest
                            .entry(event.task_id.as_str())
                            .or_insert_with(|| {
                                mark_all.push(update(event.task_id.clone(), event.mark_through()));
                                event.sequence
                            });
                    }
                    events.sort_by_key(|event| std::cmp::Reverse(newest[event.task_id.as_str()]));
                    if !mark_all.is_empty() {
                        list = list.child(row().child(space()).child(self.mark_all_seen(mark_all)));
                    }
                }
                if events.is_empty() {
                    list = list.child(col().center().py(24.).child(
                        self.label(
                            if matches!(sheet, Sheet::Unseen) { "You’re caught up" } else { "No activity yet" },
                            17.,
                            550.,
                            self.t.text_secondary,
                        ).wrap(),
                    ));
                }
                if matches!(sheet, Sheet::Activity)
                    && s.activity_task.is_none()
                    && s.area.is_none()
                    && let Some(cleanup) = &s.host.read.automation.last_cleanup
                {
                    list = list.child(
                        self.label(
                            format!(
                                "Cleanup · {} · {} completed and {} dropped tasks",
                                cleanup.local_time, cleanup.completed, cleanup.dropped
                            ),
                            15.,
                            550.,
                            self.t.text_secondary,
                        )
                        .wrap(),
                    );
                }
                for e in events {
                    let key = e.task_id.clone();
                    let summary = format!("{} · {}", e.author(), e.action);
                    let snippet = e
                        .body
                        .as_deref()
                        .or(e.detail.as_deref())
                        .filter(|body| !body.is_empty());
                    let mut event = col()
                        .gap(4.)
                        .min_w(0.)
                        .grow(1.)
                        .child(self.label(&e.title, 17., 650., self.t.text).wrap_anywhere())
                        .child(
                            self.label(
                                &summary,
                                14.,
                                550.,
                                if e.unseen {
                                    self.blue
                                } else {
                                    self.t.text_secondary
                                },
                            )
                            .wrap(),
                        );
                    if let Some(snippet) = snippet {
                        event = event.child(
                            self.label(snippet, 14., 450., self.t.text_secondary)
                                .wrap_anywhere()
                                .max_lines(2),
                        );
                    }
                    event = event.child(
                        self.label(&e.local_time, 13., 450., self.t.text_secondary).wrap(),
                    );
                    let mut item = row().items_center().gap(4.).px(10.).fill(self.t.card).radius(14.).child(
                        button(
                            format!("event-{}", e.sequence),
                            &format!("{} · {} · {}", e.title, summary, e.local_time),
                            move |s, tx| {
                                if s.task(&key).is_some() {
                                    s.sheet = None;
                                    if s.topic.is_some() { s.return_topic = s.topic.take(); }
                                    s.detail = Some(key.clone());
                                    tx.animated();
                                } else {
                                    s.error = Some("Task unavailable.")
                                }
                            },
                        )
                        .grow(1.)
                        .min_w(0.)
                        .gap(8.)
                        .py(10.)
                        .child(el().size(7., 7.).radius(4.).shrink_by(0.).fill(
                            if e.unseen { self.blue } else { Color::TRANSPARENT }
                        ))
                        .child(event)
                        .child(icon(&RIGHT, 14.).color(self.t.text_secondary)),
                    );
                    if e.unseen {
                        let command = update(e.task_id.clone(), e.mark_seen());
                        item = item.child(
                            button(
                                format!("seen-{}", e.sequence),
                                &format!("Mark update as seen: {} · {}", e.title, e.local_time),
                                move |s, _| s.write(command.clone().into()),
                            )
                            .size(44., 44.)
                            .shrink_by(0.)
                            .center()
                            .child(icon(&CHECK, 18.).color(self.blue)),
                        );
                    }
                    list = list.child(item);
                }
                if matches!(sheet, Sheet::Activity) && s.host.read.activity_task == s.activity_task
                    && s.host.read.more_activity {
                    list = list.child(self.action("Show older activity", |s, _| {
                        s.activity_limit += 100;
                        s.send(Request::Activity(s.activity_task.clone(), s.activity_limit));
                    }));
                }
                list = scope.child_exit(Transition::opacity()).child_exit_motion(fade).child(list);
            }
            Sheet::NoteOptions => {
                for (label, filter) in [
                    ("All notes", None),
                    ("Task notes", Some(Filter::Linked(true))),
                    ("Independent", Some(Filter::Linked(false))),
                    ("Project notes", Some(Filter::ProjectNotes)),
                ] {
                    list = list.child(
                        self.choice(
                            label.into(),
                            label,
                            filter
                                .as_ref()
                                .map_or(s.filters.is_empty(), |f| s.filters.contains(f)),
                            move |s, _| {
                                if let Some(f) = filter.clone() {
                                    s.toggle_filter(f)
                                } else {
                                    s.filters.clear()
                                }
                            },
                        ),
                    );
                }
                for (label, sort) in [
                    ("Updated", NoteSort::Updated),
                    ("Created", NoteSort::Created),
                    ("Title", NoteSort::Title),
                    ("Project", NoteSort::Project),
                ] {
                    list = list.child(self.choice(
                        label.into(),
                        label,
                        s.order.by == sort,
                        move |s, _| s.order.by = sort,
                    ));
                }
                list = list.child(self.action(
                    if s.order.descending {
                        "Descending"
                    } else {
                        "Ascending"
                    },
                    |s, _| s.order.descending = !s.order.descending,
                ));
                list = list.child(self.note_filters(s, data));
            }
            Sheet::Bulk => {
                if let Some(ids) = s.selected_ids() {
                    let tasks: Vec<_> = view
                        .selectable_tasks()
                        .into_iter()
                        .filter(|t| ids.contains(&t.id))
                        .collect();
                    let offers = view.selection_offers(&tasks);
                    list = list.child(self.label(
                        format!("{} selected", ids.len()),
                        17.,
                        500.,
                        self.t.text,
                    ));
                    for (name, offer) in [
                        ("Make Next", offers.make_next),
                        ("Remove from Next", offers.remove_next),
                        ("Complete", offers.complete),
                        ("Restore", offers.restore),
                        ("Drop", offers.drop_tasks),
                        ("Maybe later", offers.later),
                    ] {
                        if let Some(o) = offer {
                            let label = if name == "Maybe later" && o.returns_from_later() {
                                "Return to active"
                            } else {
                                name
                            };
                            let checked = view.checked(|key| ids.contains(key));
                            list = list.child(self.action(label, move |s, _| {
                                if let Some(ids) = s.selected_ids()
                                    && let Ok(commands) = o.commands(ids, id)
                                {
                                    if name == "Complete" {
                                        s.completion = Some(CompletionUndo { view: s.list_key(), slots: checked.clone() });
                                    }
                                    s.batch(commands.into_iter().map(TaskWrite::Update).collect())
                                } else {
                                    s.error = Some("Selection changed. Select tasks again.")
                                }
                            }));
                        }
                    }
                    if let Some(offer) = offers.edit
                        && offer.matches(ids)
                    {
                        list = list.child(self.action("Assign selection", |s, _| {
                            s.assignee = TextEdit::default();
                            s.sheet = Some(Sheet::BulkAssign);
                        }));
                        if !s.host.project_only {
                            list =
                                list.child(self.action("File selection", |s, _| {
                                    s.sheet = Some(Sheet::BulkMove)
                                }));
                        }
                    }
                    if tasks.len() == ids.len()
                        && view.visible().any(|anchor| {
                            !ids.contains(&anchor.id)
                                && tasks.iter().all(|task| view.can_reorder_with(task, anchor))
                        })
                    {
                        list =
                            list.child(self.action("Reorder selection", |s, _| {
                                s.sheet = Some(Sheet::BulkOrder)
                            }));
                    }
                    list = list.child(
                        self.action("Copy selection", |s, _| s.sheet = Some(Sheet::BulkCopy)),
                    );
                }
            }
            Sheet::BulkMove | Sheet::BulkAssign | Sheet::BulkOrder | Sheet::BulkCopy => {
                let Some(ids) = s.selected_ids() else {
                    return list;
                };
                let tasks: Vec<_> = view
                    .selectable_tasks()
                    .into_iter()
                    .filter(|t| ids.contains(&t.id))
                    .collect();
                if tasks.len() != ids.len() || tasks.is_empty() {
                    return list.child(self.label(
                        "Selection changed. Select tasks again.",
                        16.,
                        500.,
                        self.t.text,
                    ));
                }
                if matches!(sheet, Sheet::BulkCopy) {
                    for (label, format) in [
                        ("Copy tasks", gtd_core::copy::Format::Plain),
                        ("Copy tasks as Markdown", gtd_core::copy::Format::Markdown),
                        ("Copy tasks with notes", gtd_core::copy::Format::WithNotes),
                    ] {
                        let text = tasks
                            .iter()
                            .map(|task| {
                                let project = task
                                    .project_id
                                    .as_ref()
                                    .map(|id| location(data, &Location::Project(id.clone())));
                                let area_name =
                                    task.area_id.as_deref().map(|id| area(data, Some(id)));
                                let notes = s
                                    .notes
                                    .iter()
                                    .filter(|note| note.task_id.as_ref() == Some(&task.id))
                                    .collect::<Vec<_>>();
                                gtd_core::copy::task(
                                    task,
                                    project.as_deref(),
                                    area_name.as_deref(),
                                    &notes,
                                    format,
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        list = list.child(
                            self.action(label, move |s, _| s.host.call(&format!("copy:{text}"))),
                        );
                    }
                } else if matches!(sheet, Sheet::BulkOrder) {
                    let source =
                        MoveSource::Selection(tasks.iter().map(|t| t.id.clone()).collect());
                    for anchor in view.visible().filter(|anchor| {
                        !ids.contains(&anchor.id)
                            && tasks.iter().all(|task| view.can_reorder_with(task, anchor))
                    }) {
                        for (direction, side) in
                            [("Before", Placement::Before), ("After", Placement::After)]
                        {
                            if let Some(command) = reorder(&view, source.clone(), anchor, side) {
                                let name = format!("{direction} {}", anchor.title);
                                list = list.child(
                                    button(
                                        format!("reorder-{direction}-{}", anchor.id),
                                        &name,
                                        move |s, _| s.write(command.clone()),
                                    )
                                    .child(self.label(name, 16., 600., self.blue).wrap()),
                                );
                            }
                        }
                    }
                } else if let Some(offer) = view.selection_offers(&tasks).edit {
                    if matches!(sheet, Sheet::BulkMove) {
                        for place in std::iter::once(Location::Unfiled)
                            .chain(data.areas.iter().map(|a| Location::Area(a.id.clone())))
                            .chain(
                                data.projects
                                    .iter()
                                    .map(|p| Location::Project(p.id.clone())),
                            )
                        {
                            let offer = offer.clone();
                            let name = format!("Move to {}", location(data, &place));
                            list = list.child(
                                button(format!("bulk-move-{place:?}"), &name, move |s, _| {
                                    s.batch(
                                        offer
                                            .move_to(place.clone(), id)
                                            .into_iter()
                                            .map(TaskWrite::Update)
                                            .collect(),
                                    );
                                })
                                .child(self.label(name, 16., 600., self.blue).wrap()),
                            );
                        }
                    } else {
                        let clear = offer.clone();
                        list = list
                            .child(
                                text_input(&s.assignee, TextStyle::new(17., 450.))
                                    .key("bulk-assignee")
                                    .label("Name")
                                    .single_line()
                                    .min_h(48.)
                                    .placeholder("Name", self.t.text_secondary)
                                    .color(self.t.text)
                                    .on_edit(|s: &mut Phone| &mut s.assignee)
                                    .on_input_change(|s: &mut Phone, _| {
                                        s.attempt = None;
                                        s.error = None;
                                    }),
                            )
                            .child(self.action("Assign", move |s, _| {
                                let name = s.assignee.text.trim();
                                if !name.is_empty() {
                                    let value =
                                        gtd_core::assignment_value(&s.host.read.people, name);
                                    s.batch(
                                        offer
                                            .assign(Some(value), id)
                                            .into_iter()
                                            .map(TaskWrite::Update)
                                            .collect(),
                                    );
                                }
                            }))
                            .child(self.action("Unassigned", move |s, _| {
                                s.batch(
                                    clear
                                        .assign(Some(String::new()), id)
                                        .into_iter()
                                        .map(TaskWrite::Update)
                                        .collect(),
                                );
                            }));
                    }
                }
            }
            _ => {}
        }
        list
    }
}
