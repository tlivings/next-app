use super::*;
use gtd_core::{MoveSource, Placement, ReorderView, SortMode, SortView};
use rune::DragPayload;

pub(super) fn task_slots(view: &gtd_core::task_view::TaskView<'_>, anchor: &Task) -> Vec<String> {
    view.visible()
        .filter(|t| view.can_reorder_with(anchor, t))
        .map(|t| t.id.clone())
        .collect()
}

pub(super) fn project_order(
    key: &str,
    anchor: &str,
    side: Placement,
    visible: &[String],
) -> LibraryWrite {
    LibraryWrite::ReorderView(ReorderView {
        operation_id: id(),
        view: SortView::Projects,
        source: MoveSource::One(key.into()),
        anchor: anchor.into(),
        side,
        visible: visible.to_vec(),
        mode: SortMode::Custom,
        grouped: false,
    })
}

#[derive(PartialEq)]
struct Lift {
    key: String,
    view: SortView,
    mode: SortMode,
    source: MoveSource,
    visible: Vec<String>,
}

impl Lift {
    fn accepts(&self, key: &str) -> bool {
        self.visible.iter().any(|id| id == key)
            && match &self.source {
                MoveSource::One(id) => id != key,
                MoveSource::Selection(ids) => !ids.iter().any(|id| id == key),
            }
    }
}

impl Phone {
    fn lift(&self, key: &str, project: bool) -> Option<Lift> {
        if self.busy || self.sheet.is_some() || self.detail.is_some() {
            return None;
        }
        let data = self.data.as_ref()?;
        if project {
            if self.host.project_only || !self.library_home() {
                return None;
            }
            let visible: Vec<_> = data
                .projects
                .iter()
                .filter(|p| self.area.is_none() || p.area_id == self.area)
                .map(|p| p.id.clone())
                .collect();
            return visible.iter().any(|id| id == key).then(|| Lift {
                key: key.into(),
                view: SortView::Projects,
                mode: SortMode::Custom,
                source: MoveSource::One(key.into()),
                visible,
            });
        }
        let view = self.task_view(data);
        let order = view.view().sort_view()?;
        let task = self.task(key)?;
        let visible = task_slots(&view, task);
        if !visible.iter().any(|id| id == key) {
            return None;
        }
        let source = if let Some(ids) = self.selected_ids().filter(|ids| ids.contains(key)) {
            let rows: Vec<_> = visible
                .iter()
                .filter(|id| ids.contains(*id))
                .cloned()
                .collect();
            if rows.len() != ids.len() {
                return None;
            }
            MoveSource::Selection(rows)
        } else {
            MoveSource::One(key.into())
        };
        Some(Lift {
            key: key.into(),
            mode: view.data.ordering.mode(&order),
            view: order,
            source,
            visible,
        })
    }
}

impl Style {
    pub(super) fn reorderable(
        &self,
        s: &Phone,
        mut row: El,
        key: &str,
        title: &str,
        project: bool,
    ) -> El {
        if let Some((target, y)) = &s.drop_marker
            && target == key
        {
            row = row.child(
                el().absolute(0., *y)
                    .w_full()
                    .h(3.)
                    .radius(1.5)
                    .fill(self.blue),
            );
        }
        let source = key.to_owned();
        let target = source.clone();
        let marker = source.clone();
        let anchor = source.clone();
        row.on_drag_payload(move |s: &Phone| s.lift(&source, project).map(DragPayload::new))
            .drag_preview_label(title)
            .accepts_payload(move |_: &Phone, p| {
                p.downcast_ref::<Lift>().is_some_and(|lift| {
                    (lift.view == SortView::Projects) == project && lift.accepts(&target)
                })
            })
            .on_payload_hover(move |s: &mut Phone, hover, tx| {
                tx.instant();
                s.drop_marker = hover
                    .point()
                    .map(|p| (marker.clone(), if p.y < p.h / 2. { 0. } else { p.h - 3. }));
            })
            .on_payload_drag_start(|s: &mut Phone, _, _| {
                s.dragging_row = true;
                s.host.pull_start = None;
            })
            .on_payload_drag_end(|s: &mut Phone, _, _| {
                s.dragging_row = false;
                s.drop_marker = None;
            })
            .on_payload_drop_as::<Phone, Lift>(move |s, lift, p, _| {
                // A sync refresh can replace the displayed order while the finger is down.
                if !lift.accepts(&anchor) || s.lift(&lift.key, project).as_ref() != Some(lift) {
                    return;
                }
                let side = if p.y < p.h / 2. {
                    Placement::Before
                } else {
                    Placement::After
                };
                if project {
                    s.write(project_order(&lift.key, &anchor, side, &lift.visible));
                } else if let Some(data) = &s.data
                    && let Some(task) = s.task(&anchor)
                    && let Some(write) =
                        library::reorder(&s.task_view(data), lift.source.clone(), task, side)
                {
                    s.write(write);
                }
            })
    }
}
