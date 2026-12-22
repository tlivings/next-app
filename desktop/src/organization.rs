use super::*;
use gtd_core::{Area, CompletedProject, CreateArea, CreateProject, Project};

#[derive(PartialEq)]
pub enum Picker {
    Area,
    Move,
}

#[derive(Default)]
pub struct Organization {
    pub inspector_open: bool,
    pub inspector_expanded: bool,
    pub choosing_project_area: bool,
    pub choosing_area: bool,
    pub dialog: Option<area::AreaDialog>,
    pub picker: Option<Picker>,
    pub focus: Option<String>,
    pub confirmation: Option<(gtd_core::task_view::MoveOffer, Location)>,
    pub areas: Vec<Area>,
    pub projects: Vec<Project>,
    pub completed: Vec<CompletedProject>,
    pub scope: Option<Location>,
    pub draft: Option<NameDraft>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum DestinationField {
    Area,
    Project,
}

#[derive(Default)]
pub struct QuickDestination {
    pub areas: Vec<Area>,
    pub projects: Vec<Project>,
    pub area: Option<String>,
    pub project: Option<String>,
    pub picker: Option<DestinationField>,
    pub loading: bool,
}

impl QuickDestination {
    pub fn inherited(&self) -> Option<&String> {
        self.projects
            .iter()
            .find(|p| Some(&p.id) == self.project.as_ref())?
            .area_id
            .as_ref()
    }

    pub fn area_label(&self) -> &str {
        let Some(id) = self.inherited().or(self.area.as_ref()) else {
            return "Area…";
        };
        self.areas
            .iter()
            .find(|a| &a.id == id)
            .map_or("Unavailable", |a| &a.name)
    }

    pub fn project_label(&self) -> &str {
        let Some(id) = &self.project else {
            return "Project…";
        };
        self.projects
            .iter()
            .find(|p| &p.id == id)
            .map_or("Unavailable", |p| &p.name)
    }

    pub fn location(&self) -> Location {
        match (&self.project, &self.area) {
            (Some(project), Some(area)) => Location::ProjectWithArea {
                project: project.clone(),
                area: area.clone(),
            },
            (Some(project), None) => Location::Project(project.clone()),
            (None, Some(area)) => Location::Area(area.clone()),
            _ => Location::Unfiled,
        }
    }

    pub fn choices(&self, field: DestinationField) -> Vec<(String, String)> {
        match field {
            DestinationField::Area => self
                .areas
                .iter()
                .map(|a| (a.id.clone(), a.name.clone()))
                .collect(),
            DestinationField::Project => self
                .projects
                .iter()
                .map(|p| (p.id.clone(), project_path(&self.areas, &p.area_id, &p.name)))
                .collect(),
        }
    }
}

fn project_path(areas: &[Area], area_id: &Option<String>, name: &str) -> String {
    match areas.iter().find(|a| Some(&a.id) == area_id.as_ref()) {
        Some(area) => format!("{}  /  {name}", area.name),
        None => name.to_owned(),
    }
}

impl Organization {
    pub fn includes(&self, area: &Option<String>) -> bool {
        self.focus.is_none() || self.focus == *area
    }

    pub fn project(&self) -> Option<&Project> {
        let Location::Project(id) = self.scope.as_ref()? else {
            return None;
        };
        self.projects.iter().find(|p| p.id == *id)
    }

    pub fn completed_project(&self) -> Option<&CompletedProject> {
        let Location::Project(id) = self.scope.as_ref()? else {
            return None;
        };
        self.completed.iter().find(|p| p.id == *id)
    }

    pub fn project_info(&self, id: &str) -> Option<(&str, &Option<String>)> {
        self.projects
            .iter()
            .map(|p| (&p.id, p.name.as_str(), &p.area_id))
            .chain(
                self.completed
                    .iter()
                    .map(|p| (&p.id, p.name.as_str(), &p.area_id)),
            )
            .find(|(key, _, _)| *key == id)
            .map(|(_, name, area)| (name, area))
    }

    pub fn name(&self, location: &Location) -> Option<&str> {
        match location {
            Location::Area(id) => self
                .areas
                .iter()
                .find(|a| a.id == *id)
                .map(|a| a.name.as_str()),
            Location::Project(id) => self.project_info(id).map(|(name, _)| name),
            Location::Unfiled => Some("No project or area"),
            Location::ProjectWithArea { .. } => None,
        }
    }

    pub fn path(&self, location: &Location) -> String {
        let name = self.name(location).unwrap_or("Unavailable");
        if let Location::Project(id) = location
            && let Some((_, area_id)) = self.project_info(id)
        {
            return project_path(&self.areas, area_id, name);
        }
        name.to_owned()
    }

    pub fn heading(&self) -> Option<&str> {
        self.name(self.scope.as_ref()?)
    }
}

pub struct NameDraft {
    pub name: TextEdit,
    pub error: Option<&'static str>,
    pub project: bool,
    pub parent: Option<String>,
    retry: Option<Creation>,
}

#[derive(Clone)]
pub struct Creation {
    pub location: Location,
    operation_id: String,
    name: String,
    parent: Option<String>,
}

impl Creation {
    pub fn command(&self) -> Result<LibraryWrite, Error> {
        let write = match &self.location {
            Location::Area(key) => LibraryWrite::CreateArea(CreateArea {
                operation_id: self.operation_id.clone(),
                id: key.clone(),
                name: self.name.clone(),
            }),
            Location::Project(key) => LibraryWrite::CreateProject(CreateProject {
                operation_id: self.operation_id.clone(),
                id: key.clone(),
                name: self.name.clone(),
                area_id: self.parent.clone(),
            }),
            Location::Unfiled | Location::ProjectWithArea { .. } => return Err(Error::Invalid),
        };
        Ok(write)
    }
}

impl Home {
    pub fn inspect_project(&mut self, expanded: bool, tx: &mut Tx) {
        if self.editing() || self.org.project().is_none() {
            return;
        }
        self.close();
        self.org.inspector_open = true;
        self.org.inspector_expanded = expanded;
        tx.blur();
        tx.instant();
        tx.scroll_to_y("details-scroll", 0.);
    }

    pub fn toggle_inspector(&mut self, tx: &mut Tx) {
        if self.editing() {
            return;
        }
        if !self.selection.ids.is_empty() || self.journal.selected.is_some() {
            self.close();
        } else if self.org.inspector_open {
            self.org.inspector_open = false;
            self.org.choosing_project_area = false;
        } else {
            self.inspect_project(false, tx);
        }
    }

    pub fn complete_project(&mut self) {
        if self.editing() || self.pending || self.lift.is_some() {
            return;
        }
        let Some(project) = self.org.project() else {
            return;
        };
        let Some(command) = project.close_offer(id()) else {
            self.status =
                Some("Finish or move the remaining tasks before completing this project.");
            return;
        };
        self.pending = self.worker.send(Request::CloseProject(command)).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.");
        }
    }

    pub fn new_task(&self) {
        let settings = self.settings();
        let Some(CaptureDefaults {
            location,
            next,
            reminder,
        }) = CaptureDefaults::for_view(
            self.list,
            self.org.scope.as_ref(),
            if self.review.active {
                None
            } else {
                settings.project()
            },
            self.org.focus.as_deref(),
            !self.review.active && settings.filters.contains(&controls::Filter::Next(true)),
        )
        else {
            return;
        };
        show(
            &self.panel,
            Some(CaptureTarget {
                label: self.org.path(&location),
                location,
                next,
                reminder,
            }),
        );
    }

    pub fn new_place(&mut self, project: bool, tx: &mut Tx) {
        if self.editing() || self.pending {
            return;
        }
        self.close();
        self.review.active = false;
        self.journal.browsing = false;
        let parent = self.org.focus.clone();
        self.org.draft = Some(NameDraft {
            name: TextEdit::new(""),
            error: None,
            retry: None,
            project,
            parent,
        });
        tx.instant();
        tx.focus_when_shown("place-name", false);
    }

    pub fn choose_place(&mut self, location: Location) {
        if !self.begin_navigation() {
            return;
        }
        self.close();
        self.journal.browsing = false;
        self.list = List::All;
        if let Location::Project(id) = &location
            && self
                .org
                .projects
                .iter()
                .any(|p| p.id == *id && !self.org.includes(&p.area_id))
        {
            self.org.focus = None;
        }
        if self.org.scope.as_ref() != Some(&location) {
            self.kept.clear();
            self.org.inspector_expanded = false;
        }
        self.org.scope = Some(location);
        if self.org.project().is_some() {
            self.controls.projects_collapsed = false;
        }
        if self.org.completed_project().is_some() {
            self.controls.more_open = true;
            self.list = List::History;
        }
    }

    pub fn save_place(&mut self) {
        if self.pending {
            return;
        }
        let Some(d) = &mut self.org.draft else { return };
        let name = d.name.text.trim();
        if name.is_empty() {
            d.error = Some("Enter a name.");
            return;
        }
        let command = d
            .retry
            .take()
            .filter(|c| c.name == name && c.parent == d.parent)
            .unwrap_or_else(|| Creation {
                operation_id: id(),
                location: if d.project {
                    Location::Project(id())
                } else {
                    Location::Area(id())
                },
                name: name.into(),
                parent: d.parent.clone(),
            });
        d.retry = Some(command.clone());
        self.pending = self.worker.send(Request::Place(command)).is_ok();
        d.error = (!self.pending).then_some("Library unavailable.");
    }

    pub fn place_saved(&mut self, result: Result<Admission, Error>, key: Location) {
        self.pending = false;
        match result {
            Ok(_) => {
                self.org.draft = None;
                match key {
                    Location::Area(id) => self.focus_area(Some(id)),
                    _ => self.choose_place(key),
                }
            }
            Err(e) => {
                if let Some(d) = &mut self.org.draft {
                    d.error = Some(match e {
                        Error::NameTaken => "That name is already in use.",
                        _ => "Couldn’t save. Try again.",
                    });
                }
            }
        }
    }

    pub fn cancel_place(&mut self) {
        if !self.pending {
            self.org.draft = None;
        }
    }
}

impl Home {
    pub fn grouped(&self) -> bool {
        self.task_view().grouped()
    }

    pub fn project_in_focus(&self) -> bool {
        self.org
            .project()
            .is_none_or(|p| self.org.includes(&p.area_id))
            && self
                .org
                .completed_project()
                .is_none_or(|p| self.org.includes(&p.area_id))
    }

    pub fn focus_area(&mut self, area: Option<String>) {
        if matches!(
            self.org.dialog.as_ref().map(|d| &d.action),
            Some(area::Action::Rename(_))
        ) {
            self.dismiss_area();
        }
        if self.editing() || self.pending || self.lift.is_some() {
            return;
        }
        if self.org.focus != area {
            self.kept.clear();
        }
        self.close();
        self.org.focus = area;
        self.journal.picked = None;
        if let Some(project) = &self.journal.project
            && self
                .project_label(project)
                .is_none_or(|(_, area)| !self.org.includes(area))
        {
            self.journal.project = None;
        }
        self.sync_conversation();
        if self.review.active {
            self.resume_review();
        }
        self.reconcile_filters();
        if !self.project_in_focus() {
            self.org.scope = None;
        }
    }

    pub fn focused_notes(&self) -> impl Iterator<Item = &gtd_core::NoteRecord> {
        self.journal
            .records
            .iter()
            .filter(|e| self.org.includes(&e.area_id))
    }

    pub fn move_task(&mut self, offer: gtd_core::task_view::MoveOffer, destination: Location) {
        self.org.picker = None;
        if destination == offer.expected {
            return;
        }
        if offer.requires_confirmation(&destination) {
            self.selection.replace(offer.task_id.clone());
            self.org.confirmation = Some((offer, destination));
            return;
        }
        self.submit(offer.task_id.clone(), offer.edit(destination));
    }

    pub fn confirm_move(&mut self) {
        let Some((offer, destination)) = self.org.confirmation.take() else {
            return;
        };
        if self.detail().is_some_and(|task| task.id == offer.task_id) {
            self.submit(offer.task_id.clone(), offer.edit(destination));
        }
    }
}
