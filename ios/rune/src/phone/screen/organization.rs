use super::*;
use gtd_core::{
    CompletedProject, SetProjectArea, SortMode,
    task_view::{Filter, TaskView},
};

impl Phone {
    pub(super) fn can_show_project_settings(&self) -> bool {
        matches!(self.project(), Some(Location::Project(_))) && self.detail.is_none()
            && !self.host.project_only && self.current_list() != List::History
    }

    pub(super) fn inspect_project(&mut self, expanded: bool, tx: &mut Tx) {
        let Some(Location::Project(id)) = self.project() else { return };
        self.topic = Some(NoteSubject::Project(id.clone()));
        self.project_expanded = expanded;
        self.sheet = None;
        self.settings_return = None;
        tx.blur();
        tx.scroll_to_y("thread", 0.);
    }

    pub(super) fn task_view<'a>(&'a self, data: &'a TaskSnapshot) -> TaskView<'a> {
        let mut view = data.view(self.current_list());
        view.focus = self.area.as_deref();
        view.scope = self.project();
        view.upcoming_open = self.upcoming_open;
        view.later_open = self.later_open.contains(&view.view());
        view.filters = self
            .task_filters
            .get(&view.view())
            .map_or(&[], Vec::as_slice);
        if let Some(undo) = &self.completion && undo.view == self.list_key() {
            view.kept = &undo.slots;
        }
        view
    }
}

impl Style {
    pub(super) fn view_options(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let focus = if s.host.project_only {
            data.projects.first().map(|project| project.name.clone()).unwrap_or_else(|| "Project".into())
        } else {
            area(data, s.area.as_deref())
        };
        let mut list = col().child(self.view_option("Area", &GRID, Some(focus), Sheet::Focus));
        if !s.library_home() && !s.in_review() && (s.tab != Tab::Search || s.project().is_some()) {
            let filters = if s.tab == Tab::Notes { Sheet::NoteOptions } else { Sheet::TaskOptions };
            list = list.child(self.menu_rule())
                .child(self.view_option("Filter and sort", &VIEW_SETTINGS, None, filters));
        }
        if s.can_show_project_settings() {
            list = list.child(self.menu_rule())
                .child(self.menu_row(button("Project settings", "Project settings",
                    |s, tx| s.inspect_project(true, tx)), "Project settings", &FOLDER, None, false));
        }
        list.child(self.menu_rule())
            .child(self.menu_row(button("status", s.host.label(), |s, _| {
                s.host.resolve_from_settings = false;
                s.sheet = Some(s.host.sync_sheet());
            }), "Sync", &SYNC, Some(s.host.label().into()), false))
            .child(self.menu_rule())
            .child(self.view_option("App settings", &GEAR, None, Sheet::Settings))
    }

    fn view_option(&self, name: &str, glyph: &'static Icon, value: Option<String>, destination: Sheet) -> El {
        let (key, label) = if matches!(destination, Sheet::Focus) { ("focus", "Choose focus") } else { (name, name) };
        let control = button(key, label, move |s, _| s.sheet = Some(destination.clone()));
        self.menu_row(control, name, glyph, value, false)
    }

    pub(super) fn task_options(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let view = s.task_view(data);
        let kind = view.view();
        let mut list = col().gap(6.).child(self.action("Clear filters", |s, _| {
            let kind = gtd_core::task_view::View::for_list(s.current_list(), s.project());
            s.task_filters.remove(&kind);
            s.set_selection(false);
        }));
        if let Some(order) = kind.sort_view() {
            list = list.child(self.label("Touch and hold a task, then drag to set Custom order.", 14., 450., self.t.text_secondary).wrap());
            for (name, mode) in [
                ("Created", SortMode::Created),
                ("Updated", SortMode::Updated),
                ("Custom", SortMode::Custom),
            ] {
                let order = order.clone();
                list = list.child(self.choice(
                    format!("sort-{mode:?}"),
                    name,
                    data.data.ordering.mode(&order) == mode,
                    move |s, _| {
                        s.busy = true;
                        s.send(Request::Sort(order.clone(), mode));
                    },
                ));
            }
        }
        for facet in kind.facets(s.area.is_some()) {
            for filter in view.options(*facet) {
                let label = match &filter {
                    Filter::Assigned(None) => "Unassigned".into(),
                    Filter::Assigned(Some(name)) => name.clone(),
                    Filter::Unseen => "Unseen updates".into(),
                    Filter::NoProject => "No project".into(),
                    Filter::Project(id) => location(data, &Location::Project(id.clone())),
                    Filter::Next(true) => "In Next".into(),
                    Filter::Next(false) => "Outside Next".into(),
                    Filter::Notes(true) => "With notes".into(),
                    Filter::Notes(false) => "Without notes".into(),
                    Filter::Today => "Completed today".into(),
                    Filter::Yesterday => "Completed yesterday".into(),
                    _ => continue,
                };
                list = list.child(self.choice(
                    format!("task-filter-{filter:?}"),
                    &label,
                    view.filters.contains(&filter),
                    move |s, _| {
                        let kind =
                            gtd_core::task_view::View::for_list(s.current_list(), s.project());
                        let filters = s.task_filters.entry(kind).or_default();
                        let was_selected = filters.contains(&filter);
                        filters.retain(|existing| existing.facet() != filter.facet());
                        if !was_selected {
                            filters.push(filter.clone());
                        }
                        s.set_selection(false);
                    },
                ));
            }
        }
        list
    }

    pub(super) fn project_areas(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut list = col().gap(6.);
        let Some(NoteSubject::Project(key)) = &s.topic else {
            return list;
        };
        let Some(project) = data.projects.iter().find(|p| &p.id == key) else {
            return list;
        };
        for destination in
            std::iter::once(None).chain(data.areas.iter().map(|a| Some(a.id.clone())))
        {
            let label = destination
                .as_deref()
                .map_or_else(|| "No area".into(), |id| area(data, Some(id)));
            let command = SetProjectArea {
                operation_id: id(),
                project_id: key.clone(),
                expected: project.area_id.clone(),
                destination,
            };
            list = list.child(self.choice(
                format!("project-area-{:?}", command.destination),
                &label,
                command.destination == command.expected,
                move |s, _| {
                    if command.expected != command.destination {
                        s.write(LibraryWrite::SetProjectArea(command.clone()));
                    }
                },
            ));
        }
        list
    }

    pub(super) fn project_details(&self, s: &Phone, data: &TaskSnapshot, project: &gtd_core::Project) -> El {
        let rename = (project.id.clone(), project.name.clone());
        let title = self.label(project.name.clone(), 23., 650., self.t.text).min_w(0.).shrink().wrap_anywhere();
        let title = if s.host.project_only { title } else {
            button("rename-project", "Rename project", move |s, tx| {
                s.edit(Sheet::RenameProject(rename.0.clone(), rename.1.clone()), &rename.1, tx);
            }).child(title).child(space()).child(icon(&PENCIL, 16.).color(self.blue))
        };
        let area_name = project.area_id.as_deref().map_or_else(|| "No area".into(), |id| area(data, Some(id)));
        let count = project.count;
        let body = col().gap(6.).child(title).child(self.label(
            format!("{area_name} · {count} open task{}", if count == 1 { "" } else { "s" }),
            15., 450., self.t.text_secondary).wrap());
        if s.host.project_only { return body; }
        let expanded = s.project_expanded;
        let mut fields = col().fill(self.t.card).radius(14.).px(DETAIL_INSET).child(
            button("project-fields", "Details", |s, tx| {
                tx.instant();
                s.project_expanded = !s.project_expanded;
            }).expanded(expanded).min_h(48.).child(self.label("Details", 16., 600., self.t.text))
                .child(space()).child(icon(if expanded { &DOWN } else { &RIGHT }, 16.).color(self.t.text_secondary)));
        if expanded {
            let target = Location::Project(project.id.clone());
            let assignment = project.assignment.clone();
            fields = fields.child(self.detail_divider())
                .child(self.detail_field(&GRID, "Area", &area_name, Some(
                    button("Change project area", "Change project area", |s, tx| {
                        tx.blur();
                        s.sheet = Some(Sheet::ProjectArea);
                    }))))
                .child(self.detail_divider())
                .child(self.detail_field(&PERSON, "Default assignee", project.assignment.as_deref().unwrap_or("Unassigned"),
                    Some(button("Default assignee", "Default assignee", move |s, tx| {
                        tx.blur();
                        s.assignee = TextEdit::default();
                        s.assignee.insert(assignment.as_deref().unwrap_or_default());
                        s.sheet = Some(Sheet::Assign(Assignment::Default(target.clone(), assignment.clone())));
                    }))));
            if let Some(close) = project.close_offer(id()) {
                fields = fields.child(self.detail_divider()).child(self.action("Close project", move |s, _| {
                    s.write(LibraryWrite::CloseProject(close.clone()))
                }));
            }
        }
        body.child(fields)
    }

    pub(super) fn completed_project(&self, s: &Phone, project: &CompletedProject) -> El {
        let subject = NoteSubject::Project(project.id.clone());
        let key = project.id.clone();
        let mut card = col()
            .gap(6.)
            .px(12.)
            .fill(self.t.card)
            .radius(14.)
            .child(
                self.label(project.name.clone(), 17., 600., self.t.text)
                    .wrap(),
            )
            .child(self.label(
                project.completed_local.clone(),
                14.,
                450.,
                self.t.text_secondary,
            ))
            .child(self.action("View project history", move |s, tx| {
                s.open_completed_project(key.clone(), tx);
            }))
            .child(self.action("Project notes", move |s, tx| {
                s.topic = Some(subject.clone());
                tx.scroll_to_bottom_instant("thread");
            }));
        if !s.host.project_only {
            let reopen = project.reopen_offer();
            card = card.child(self.action("Reopen project", move |s, _| {
                s.write(LibraryWrite::Manage(id(), reopen.clone()));
            }));
        }
        card
    }
}
