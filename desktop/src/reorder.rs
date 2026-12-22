use super::{Home, Location, Request};
use gtd_core::{MoveSource, Placement, ReorderView, SortMode, SortView};
use rune::{Color, Cursor, Drag, El, Phase};

pub const HEIGHT: f32 = 64.;
pub const GAP: f32 = 0.;
const STEP: f32 = HEIGHT + GAP;
const CLICK_SLOP: f32 = 4.;
const SWITCH_MARGIN: f32 = 3.;
pub const PROJECT_GAP: f32 = 2.;

pub fn project_height(has_area: bool) -> f32 {
    if has_area { 44. } else { 32. }
}

#[derive(Clone, PartialEq)]
pub enum Zone {
    List,
    Projects,
    Area(Option<String>),
}

pub struct Lift {
    pub project: bool,
    pub target: Option<Zone>,
    pub id: String,
    from: usize,
    to: usize,
    dy: f32,
    rows: Vec<String>,
    range: std::ops::Range<usize>,
    offsets: Vec<f32>,
    step: f32,
    pub show_areas: bool,
    pub selection: Vec<String>,
    side: Placement,
}

impl Home {
    pub fn sort_view(&self) -> Option<SortView> {
        self.view().sort_view()
    }

    pub fn choose_sort(&mut self, mode: SortMode) {
        self.controls.menu = None;
        if let Some(view) = self.sort_view()
            && self.data.ordering.mode(&view) != mode
        {
            self.request_order(Request::Sort(view, mode));
        }
    }

    fn request_order(&mut self, request: Request) {
        self.pending = self.worker.send(request).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.")
        }
    }

    fn reorder(
        &mut self,
        view: SortView,
        source: MoveSource,
        anchor: String,
        side: Placement,
        visible: Vec<String>,
    ) {
        let sidebar = view == SortView::Projects;
        let filtered = self.org.focus.is_some()
            || self.data.ordering.project_only
            || (!sidebar
                && (self.settings().active()
                    || (self.org.project().is_some() && !self.sections.later_open)));
        let input = ReorderView {
            operation_id: super::id(),
            source,
            anchor,
            side,
            visible: if filtered { visible } else { vec![] },
            mode: if sidebar {
                SortMode::Custom
            } else {
                self.data.ordering.mode(&view)
            },
            grouped: !sidebar && self.grouped(),
            view,
        };
        self.request_order(Request::Reorder(input));
    }

    pub fn move_row(&mut self, from: usize, to: usize) {
        let side = if from < to {
            Placement::After
        } else {
            Placement::Before
        };
        self.move_rows(from, to, side, vec![]);
    }

    fn move_rows(&mut self, from: usize, to: usize, side: Placement, selection: Vec<String>) {
        let Some(view) = self.sort_view() else { return };
        if self.pending || from == to || !self.row_range(from).contains(&to) {
            return;
        }
        let rows: Vec<_> = self.visible().collect();
        let first = rows[from];
        let target = rows[to];
        if selection.contains(&target.id) || !self.task_view().can_reorder_with(first, target) {
            return;
        }
        let source = if selection.is_empty() {
            MoveSource::One(first.id.clone())
        } else {
            MoveSource::Selection(selection)
        };
        let visible = rows
            .iter()
            .filter(|t| {
                t.completed_ms.is_none()
                    && (!self.data.ordering.project_only || t.project_id == first.project_id)
            })
            .map(|t| t.id.clone())
            .collect();
        self.reorder(view, source, target.id.clone(), side, visible);
    }

    fn row_range(&self, from: usize) -> std::ops::Range<usize> {
        let rows: Vec<_> = self.visible().collect();
        let source = rows[from];
        let view = self.task_view();
        let same = |t: &&gtd_core::Task| view.same_section(source, t);
        let first = rows.iter().position(same).unwrap_or(from);
        first..first + rows[first..].iter().take_while(|t| same(t)).count()
    }

    fn lift_row(&self, key: &str, project: bool) -> Option<Lift> {
        let mut selection = vec![];
        let (rows, steps): (Vec<_>, Vec<_>) = if project {
            self.org
                .projects
                .iter()
                .filter(|p| self.org.includes(&p.area_id))
                .map(|p| {
                    let caption = self.org.focus.is_none() && p.area_id.is_some();
                    (p.id.clone(), project_height(caption) + PROJECT_GAP)
                })
                .unzip()
        } else {
            self.sort_view()?;
            self.visible().map(|t| (t.id.clone(), STEP)).unzip()
        };
        let from = rows.iter().position(|id| id == key)?;
        let range = if project {
            0..rows.len()
        } else {
            self.row_range(from)
        };
        if !project && self.selection.bulk() && self.selection.ids.contains(key) {
            let rows: Vec<_> = self.visible().collect();
            selection = rows[range.clone()]
                .iter()
                .filter(|t| {
                    self.selection.ids.contains(&t.id)
                        && (!self.data.ordering.project_only
                            || t.project_id == rows[from].project_id)
                })
                .map(|t| t.id.clone())
                .collect();
            if selection.len() != self.selection.ids.len() {
                return None;
            }
        }
        // Each crossed row makes room for the lifted row, including its gap.
        let mut offsets = vec![0.; rows.len()];
        for i in (range.start..from).rev() {
            offsets[i] = offsets[i + 1] - steps[i];
        }
        for i in from + 1..range.end {
            offsets[i] = offsets[i - 1] + steps[i];
        }
        Some(Lift {
            id: key.into(),
            project,
            target: None,
            from,
            to: from,
            dy: 0.,
            rows,
            range,
            offsets,
            step: steps[from],
            show_areas: false,
            selection,
            side: Placement::Before,
        })
    }

    pub fn reconcile_drag(&mut self) {
        let Some(lift) = &self.lift else { return };
        if self.pending
            || !self.lift_row(&lift.id, lift.project).is_some_and(|next| {
                next.rows == lift.rows
                    && next.range == lift.range
                    && next.offsets == lift.offsets
                    && next.step == lift.step
                    && next.selection == lift.selection
            })
        {
            self.lift = None;
        }
    }

    fn drag(&mut self, key: &str, project: bool, d: &mut Drag, tx: &mut rune::Tx) {
        if d.cancelled() || self.pending || self.editing() {
            tx.instant();
            self.lift = None;
            return;
        }
        if d.phase == Phase::Down {
            return;
        }
        if d.data == 0. {
            if d.phase == Phase::Up || d.dx.abs().max(d.dy.abs()) <= CLICK_SLOP {
                return;
            }
            d.data = 1.;
            self.lift = self.lift_row(key, project);
        }
        let Some(lift) = &mut self.lift else { return };
        if d.dx.abs() > d.dy.abs() {
            lift.show_areas = true;
        }
        tx.instant();
        let [x, y] = d.window_point();
        let end = d.phase == Phase::Up;
        let dy = d.dy;
        let pointer = d.start_y + dy;
        tx.element_at(x, y, move |s: &mut Home, hit, tx| {
            tx.instant();
            let target = hit.and_then(|p| p.data::<Zone>().cloned());
            s.update_drag(target, dy, pointer, end);
        });
    }

    fn update_drag(&mut self, target: Option<Zone>, dy: f32, pointer: f32, end: bool) {
        let Some(mut lift) = self.lift.take() else {
            return;
        };
        let inside = matches!(
            (&target, lift.project),
            (Some(Zone::List), false) | (Some(Zone::Projects), true)
        );
        if !inside {
            lift.show_areas = true;
        }
        lift.target = target;
        if inside {
            let range = &lift.range;
            let start = lift.from as f32;
            if lift.selection.is_empty() {
                lift.follow_pointer(dy);
            } else {
                let y = start * STEP + pointer;
                let index = (y / STEP).floor().max(0.) as usize;
                lift.to = index.clamp(range.start, range.end - 1);
                let offset = y - (lift.to as f32 + 0.5) * STEP;
                lift.side = if offset > 0. || (offset == 0. && dy > 0.) {
                    Placement::After
                } else {
                    Placement::Before
                };
                if self
                    .visible()
                    .nth(lift.to)
                    .is_some_and(|t| lift.selection.contains(&t.id) || t.completed_ms.is_some())
                {
                    lift.to = lift.from;
                }
            }
        }
        if !end {
            self.lift = Some(lift);
            return;
        }
        match lift.target {
            Some(Zone::Projects) if lift.project && lift.from != lift.to => {
                self.reorder(
                    SortView::Projects,
                    MoveSource::One(lift.id.clone()),
                    lift.rows[lift.to].clone(),
                    lift.side,
                    lift.rows.clone(),
                );
            }
            Some(Zone::Area(area)) if lift.project => return self.drop_project(lift.id, area),
            Some(Zone::Area(area)) if lift.selection.is_empty() => {
                let Some(task) = self
                    .data
                    .tasks
                    .iter()
                    .chain(&self.data.later_tasks)
                    .find(|t| t.id == lift.id)
                else {
                    return;
                };
                if task.area_id == area {
                    return;
                }
                let Some(offer) = self.task_view().move_offer(task) else {
                    return;
                };
                return self.move_task(offer, area.map(Location::Area).unwrap_or_default());
            }
            Some(Zone::List) if !lift.project => {
                self.move_rows(lift.from, lift.to, lift.side, lift.selection.clone());
            }
            _ => {}
        }
        if self.pending {
            lift.dy = lift.offsets[lift.to];
            self.lift = Some(lift);
        }
    }

    pub fn drop_project(&mut self, project_id: String, destination: Option<String>) {
        let Some(p) = self.org.projects.iter().find(|p| p.id == project_id) else {
            return;
        };
        if p.area_id == destination {
            return;
        }
        let cmd = gtd_core::SetProjectArea {
            operation_id: super::id(),
            project_id,
            expected: p.area_id.clone(),
            destination,
        };
        self.pending = self.worker.send(Request::ProjectArea(cmd)).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.")
        }
    }
}

static GRIP: rune::Icon = rune::Icon {
    name: "reorder-grip",
    view: 12.,
    body: r#"<path d="M4 2h.1M8 2h.1M4 6h.1M8 6h.1M4 10h.1M8 10h.1" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>"#,
};

pub fn draggable(item: El, id: String, project: bool, tint: Color) -> El {
    let grip = rune::row()
        .absolute(0., 0.)
        .w(13.)
        .h_full()
        .center()
        .cursor(Cursor::Grab)
        .group_opacity(0., 1.)
        .child(rune::icon(&GRIP, 12.).color(tint));
    item.hover_group()
        .child(grip)
        .click_slop(CLICK_SLOP)
        .on_drag(move |s: &mut Home, d, tx| s.drag(&id, project, d, tx))
}

impl Lift {
    fn follow_pointer(&mut self, dy: f32) {
        let range = &self.range;
        let offsets = &self.offsets;
        self.dy = dy.clamp(offsets[range.start], offsets[range.end - 1]);
        let boundary = |i: usize| (offsets[i] + offsets[i + 1]) * 0.5;
        while self.to + 1 < range.end && self.dy > boundary(self.to) + SWITCH_MARGIN {
            self.to += 1;
        }
        while self.to > range.start && self.dy < boundary(self.to - 1) - SWITCH_MARGIN {
            self.to -= 1;
        }
        self.side = if self.from < self.to {
            Placement::After
        } else {
            Placement::Before
        };
    }

    pub fn position(&self, item: El, id: &str, index: usize, accent: Color) -> El {
        if !self.selection.is_empty() {
            if self.to == self.from || index != self.to {
                return item;
            }
            let after = self.side == Placement::After;
            let y = if after { HEIGHT - 2. } else { 0. };
            return item
                .raise()
                .child(
                    rune::el()
                        .key("drop-line")
                        .absolute(0., y)
                        .h(2.)
                        .w_full()
                        .fill(accent)
                        .inert(),
                )
                .child(
                    rune::row()
                        .absolute(14., y - 11.)
                        .h(22.)
                        .px(9.)
                        .radius(11.)
                        .center()
                        .fill(accent)
                        .child(
                            rune::text(format!("{} tasks", self.selection.len()))
                                .font(rune::tok::type_::LABEL)
                                .color(Color::WHITE),
                        )
                        .inert(),
                );
        }
        if id == self.id {
            return item
                .raise()
                .offset(0., self.dy)
                .cursor(Cursor::Grabbing)
                .border(1.5, accent)
                .shadow(5., 14., Color::BLACK.alpha(0.23));
        }
        if self.from < index && index <= self.to {
            return item.offset(0., -self.step);
        }
        if self.to <= index && index < self.from {
            return item.offset(0., self.step);
        }
        item
    }
}
