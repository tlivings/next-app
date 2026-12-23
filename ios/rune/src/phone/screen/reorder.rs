use super::*;
use gtd_core::{MoveSource, Placement, ReorderView, SortMode, SortView};
use rune::DragPayload;

// Keep the ends of the insertion marker visible beside the floating row.
const LIFT_INSET: f32 = 8.;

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

pub(in crate::phone) struct RowDrag {
    source: String,
    indices: HashMap<String, usize>,
    step: f32,
    count: usize,
    target: Option<(String, Placement)>,
    grab: [f32; 2],
    released: Option<[f32; 2]>,
}

impl RowDrag {
    fn new(lift: &Lift, active: &rune::ActiveAppDragInfo) -> Self {
        let count = match &lift.source {
            MoveSource::One(_) => 1,
            MoveSource::Selection(ids) => ids.len(),
        };
        let [x, y] = active.grab_offset();
        let [dx, dy] = active.ghost_offset();
        Self {
            source: lift.key.clone(),
            indices: lift
                .visible
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, key)| (key, i))
                .collect(),
            step: active.source_size()[1] + 1., // Include the separator.
            count,
            target: None,
            grab: [x - dx, y - dy],
            released: None,
        }
    }

    fn destination(&self) -> usize {
        let from = self.indices[&self.source];
        let Some((anchor, side)) = &self.target else {
            return from;
        };
        let gap = self.indices[anchor] + usize::from(*side == Placement::After);
        gap - usize::from(gap > from)
    }

    fn shift(&self, key: &str) -> f32 {
        let Some(&index) = self.indices.get(key) else {
            return 0.;
        };
        let from = self.indices[&self.source];
        let to = self.destination();
        if from < index && index <= to {
            -self.step
        } else if to <= index && index < from {
            self.step
        } else {
            0.
        }
    }
}

fn placement(y: f32, height: f32) -> Placement {
    if y < height / 2. {
        Placement::Before
    } else {
        Placement::After
    }
}

fn slide_rows(tx: &mut Tx) {
    tx.animated();
    tx.motion_curve(Curve::tween(0.18, Easing::EASE_OUT));
}

impl Style {
    fn insertion_mark(&self, y: f32) -> El {
        row()
            .absolute(0., y - 4.)
            .w_full()
            .h(8.)
            .items_center()
            .inert()
            .child(el().size(8., 8.).radius(4.).fill(self.blue))
            .child(el().grow(1.).h(2.).fill(self.blue))
            .child(el().size(8., 8.).radius(4.).fill(self.blue))
    }

    fn lifted_row(&self, s: &Phone, key: &str, project: bool) -> El {
        let Some(data) = &s.data else { return el() };
        let content = if project {
            let Some(p) = data.projects.iter().find(|p| p.id == key) else {
                return el();
            };
            self.library_row("preview", &p.name, &FOLDER, Some(p.count), |_, _| {})
        } else {
            let Some(task) = s.task(key) else { return el() };
            self.task_line(s, data, &s.task_view(data), task, false)
        };
        let width = self.width - self.inset[1] - self.inset[3] - 36. - 2. * LIFT_INSET;
        let mut card = content
            .w(width)
            .radius(14.)
            .fill(self.t.card)
            .border(1., self.blue.alpha(0.42))
            .shadow(6., 16., Color::BLACK.alpha(0.22));
        if let Some(drag) = &s.row_drag
            && drag.count > 1
        {
            card = card.child(
                row()
                    .absolute(width - 70., -10.)
                    .center()
                    .h(24.)
                    .px(8.)
                    .radius(12.)
                    .fill(self.blue)
                    .child(self.label(format!("{} tasks", drag.count), 12., 650., Color::WHITE)),
            );
        }
        card
    }

    pub(super) fn drag_source(&self, row: El, key: &str, project: bool) -> El {
        let source = key.to_owned();
        let preview = source.clone();
        let style = *self;
        row.on_drag_payload(move |s: &Phone| s.lift(&source, project).map(DragPayload::new))
            .drag_preview(move |s: &Phone| style.lifted_row(s, &preview, project))
            // The task gesture starts on its title, after the completion control.
            .drag_ghost_offset(LIFT_INSET - if project { 0. } else { 44. }, -4.)
            .on_payload_drag_start(|s: &mut Phone, payload, tx| {
                let Some(lift) = payload.downcast_ref::<Lift>() else {
                    return;
                };
                let Some(active) = tx.active_app_drag() else {
                    return;
                };
                s.row_drag = Some(RowDrag::new(lift, &active));
                s.host.pull_start = None;
                tx.instant();
            })
            .on_payload_drag_end(|s: &mut Phone, _, tx| {
                if !s.busy {
                    s.row_drag = None;
                    slide_rows(tx);
                }
            })
    }

    pub(super) fn drop_slot(&self, s: &Phone, mut line: El, key: &str, project: bool) -> El {
        // Keep hit regions stationary as the contents slide under the finger.
        let mut slot = col().key(format!("slot-{key}"));
        if let Some(drag) = &s.row_drag {
            let multiple = drag.count > 1 || (project && s.arranging_projects);
            if key == drag.source
                && let Some([x, y]) = drag.released
            {
                line = line
                    .raise()
                    .offset(x, y)
                    .radius(14.)
                    .fill(self.t.card)
                    .shadow(6., 16., Color::BLACK.alpha(0.22));
            } else if key == drag.source {
                line = line.opacity(if multiple { 0.3 } else { 0. });
            }
            if multiple && drag.released.is_none() {
                if let Some((target, side)) = &drag.target
                    && target == key
                {
                    slot = slot.child(self.insertion_mark(if *side == Placement::Before {
                        0.
                    } else {
                        drag.step - 1.
                    }));
                }
            } else if !multiple {
                let shift = drag.shift(key);
                if drag.released.is_none() && drag.indices.get(key) == Some(&drag.destination()) {
                    slot = slot.child(
                        el().absolute(0., 0.)
                            .w_full()
                            .h_full()
                            .radius(12.)
                            .fill(self.blue.alpha(0.09))
                            .border(1., self.blue.alpha(0.24)),
                    );
                    if drag.target.is_some() {
                        slot = slot.child(self.insertion_mark(0.));
                    }
                }
                if shift != 0. {
                    line = line.fill(self.t.card).raise().offset(0., shift);
                }
            }
        }
        let target = key.to_owned();
        let marker = target.clone();
        let anchor = target.clone();
        slot.child(line)
            .accepts_payload(move |_: &Phone, p| {
                p.downcast_ref::<Lift>().is_some_and(|lift| {
                    (lift.view == SortView::Projects) == project && lift.accepts(&target)
                })
            })
            .on_payload_hover(move |s: &mut Phone, hover, tx| {
                let Some(drag) = &mut s.row_drag else { return };
                if s.busy {
                    return;
                }
                let next = hover.point().map(|p| (marker.clone(), placement(p.y, p.h)));
                if drag.target != next {
                    drag.target = next;
                    slide_rows(tx);
                } else {
                    tx.live_only();
                }
            })
            .on_payload_drop_as::<Phone, Lift>(move |s, lift, p, tx| {
                // A sync refresh can replace the displayed order while the finger is down.
                if !lift.accepts(&anchor) || s.lift(&lift.key, project).as_ref() != Some(lift) {
                    return;
                }
                let side = placement(p.y, p.h);
                if let Some(drag) = &mut s.row_drag {
                    drag.target = Some((anchor.clone(), side));
                    if drag.count == 1 && drag.destination() == drag.indices[&drag.source] {
                        return;
                    }
                    // Hand the preview back to the keyed row at the release point.
                    // The next snapshot animates that row into its saved position.
                    tx.read_layout(
                        format!("slot-{}", lift.key),
                        move |s: &mut Phone, rect, tx| {
                            if let Some([x, y, ..]) = rect
                                && let Some(drag) = &mut s.row_drag
                            {
                                drag.released = Some([
                                    p.window_x - x - drag.grab[0],
                                    p.window_y - y - drag.grab[1],
                                ]);
                                tx.instant();
                            }
                        },
                    );
                }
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
