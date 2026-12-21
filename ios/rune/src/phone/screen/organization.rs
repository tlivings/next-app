use super::*;
use gtd_core::{
    CompletedProject, SetProjectArea, SortMode,
    task_view::{Filter, TaskView},
};

impl Phone {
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
        if s.project().is_some() && !s.host.project_only && s.current_list() != List::History {
            list = list.child(self.menu_rule())
                .child(self.view_option("Project settings", &FOLDER, None, Sheet::ProjectOptions));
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

    pub(super) fn project_options(&self, s: &Phone, data: &TaskSnapshot, sheet: &Sheet) -> El {
        let mut list = col().gap(6.);
        let Some(Location::Project(key)) = s.project() else {
            return list;
        };
        let Some(project) = data.projects.iter().find(|p| &p.id == key) else {
            return list;
        };
        if matches!(sheet, Sheet::ProjectArea) {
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
        } else {
            let rename = (project.id.clone(), project.name.clone());
            list = list.child(self.action("Rename project", move |s, tx| {
                s.edit(Sheet::RenameProject(rename.0.clone(), rename.1.clone()), &rename.1, tx);
            }));
            list = list.child(self.action("Change project area", |s, _| {
                s.sheet = Some(Sheet::ProjectArea)
            }));
            let target = (
                Location::Project(project.id.clone()),
                project.assignment.clone(),
            );
            list = list.child(self.action("Default assignee", move |s, _| {
                s.assignee = TextEdit::default();
                s.assignee.insert(target.1.as_deref().unwrap_or_default());
                s.sheet = Some(Sheet::Assign(Assignment::Default(target.0.clone(), target.1.clone())));
            }));
            list = list.child(if let Some(close) = project.close_offer(id()) {
                self.action("Close project", move |s, _| {
                    s.write(LibraryWrite::CloseProject(close.clone()))
                })
            } else {
                self.label(
                    "Finish or move the remaining tasks before closing this project.",
                    16.,
                    450.,
                    self.t.text_secondary,
                )
                .wrap()
            });
        }
        list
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
