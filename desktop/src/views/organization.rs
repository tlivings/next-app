use super::*;
use crate::organization::Picker;

pub(super) fn navigation(mut sidebar: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    sidebar = sidebar.child(
        row()
            .center_y()
            .child(
                disclosure(
                    "toggle-projects",
                    "Projects",
                    !s.controls.projects_collapsed,
                    t,
                    accent,
                )
                .grow(1.)
                .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                    tx.instant();
                    s.controls.projects_collapsed = !s.controls.projects_collapsed
                }),
            )
            .child(
                controls::tool("new-project", "New project", &icons::PLUS, false, t, accent)
                    .on_press(|s: &mut Home, tx: &mut rune::Tx| s.new_place(true, tx)),
            ),
    );
    if s.controls.projects_collapsed {
        return sidebar.scroll(ScrollSpec::default());
    }
    let mut projects = col()
        .gap(reorder::PROJECT_GAP)
        .data(reorder::Zone::Projects);
    for (index, p) in s
        .org
        .projects
        .iter()
        .filter(|p| s.org.includes(&p.area_id))
        .enumerate()
    {
        let target = Location::Project(p.id.clone());
        let mut link = place(
            &format!("project-{}", p.id),
            &p.name,
            area_caption(s, &p.area_id, &format!("sidebar-{}", p.id), t),
            p.count,
            s.org.scope.as_ref() == Some(&target),
            t,
            accent,
        )
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
            tx.instant();
            s.choose_place(target.clone())
        });
        if !s.data.ordering.project_only {
            link = reorder::draggable(link, p.id.clone(), true, t.text_secondary);
        }
        if let Some(lift) = &s.lift
            && lift.project
        {
            if lift.id == p.id {
                link = link.fill(t.card.mix(accent, 0.14));
            }
            link = lift.position(link, &p.id, index, accent);
        }
        projects = projects.child(link);
    }
    sidebar.child(projects).scroll(ScrollSpec::default())
}

pub(super) fn disclosure(key: &str, title: &str, open: bool, t: tok::Theme, accent: Color) -> El {
    let glyph = if open { &icons::DOWN } else { &icons::RIGHT };
    let action = if open { "Collapse" } else { "Expand" };
    row()
        .key(key)
        .expanded(open)
        .label(format!("{action} {title}"))
        .help(format!("{action} {title}"))
        .role("button")
        .focusable(true)
        .center_y()
        .gap(5.)
        .h(32.)
        .px(10.)
        .radius(7.)
        .hover(accent.alpha(0.08))
        .child(text(title).font(type_::LABEL).color(t.text_secondary))
        .child(rune::icon(glyph, 14.).color(t.text_secondary))
}

fn place(
    key: &str,
    name: &str,
    area: Option<El>,
    count: usize,
    selected: bool,
    t: tok::Theme,
    accent: Color,
) -> El {
    let mut title = col()
        .grow(1.)
        .min_w(0.)
        .gap(2.)
        .child(text(name).font(type_::BODY).color(t.text).truncate());
    let height = reorder::project_height(area.is_some());
    if let Some(area) = area {
        title = title.child(area);
    }
    row()
        .key(format!("place-{key}"))
        .role("button")
        .label(name)
        .help(name)
        .press(accent.alpha(0.15))
        .hover_motion(SELECTION, FEEDBACK)
        .focusable(true)
        .h(height)
        .px(12.)
        .gap(8.)
        .center_y()
        .radius(7.)
        .fill(if selected {
            t.text.alpha(0.085)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.09))
        .child(icons::glyph(
            &icons::FOLDER,
            if selected { accent } else { t.text_secondary },
        ))
        .child(title)
        .child(
            text(count.to_string())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}

pub(super) fn editor(s: &Home, t: tok::Theme, accent: Color) -> El {
    let d = s.org.draft.as_ref().unwrap();
    let mut form = col()
        .key("place-editor")
        .grow(1.)
        .min_w(0.)
        .padding(24.)
        .gap(16.)
        .child(
            text(if d.project { "New project" } else { "New area" })
                .font(type_::TITLE)
                .color(t.text),
        );
    if s.pending {
        return form.child(text("Saving…").color(t.text));
    }
    form = form.child(
        col()
            .padding(12.)
            .radius(8.)
            .fill(t.card)
            .border(1., t.text.alpha(0.14))
            .child(
                text_input(&d.name, type_::BODY)
                    .key("place-name")
                    .label("Name")
                    .single_line()
                    .placeholder("Name", t.text_secondary)
                    .color(t.text)
                    .w_full()
                    .h(24.)
                    .on_edit(|s: &mut Home| &mut s.org.draft.as_mut().unwrap().name),
            ),
    );
    if d.project && !s.org.areas.is_empty() {
        form = form.child(text("Area").font(type_::LABEL).color(t.text_secondary));
        let mut choices = col()
            .gap(4.)
            .scroll(ScrollSpec::default())
            .min_h(0.)
            .shrink();
        for (key, name) in std::iter::once((None, "No area")).chain(
            s.org
                .areas
                .iter()
                .map(|a| (Some(a.id.clone()), a.name.as_str())),
        ) {
            let selected = d.parent == key;
            choices = choices.child(
                choice(
                    &format!("parent-{}", key.as_deref().unwrap_or("")),
                    name,
                    selected,
                    t,
                    accent,
                )
                .on_press(move |s: &mut Home| s.org.draft.as_mut().unwrap().parent = key.clone()),
            );
        }
        form = form.child(choices);
    }
    if let Some(error) = d.error {
        form = form.child(text(error).color(t.text).font(type_::BODY))
    }
    form.child(
        row()
            .gap(8.)
            .child(el().grow(1.))
            .child(
                button(
                    "cancel-place",
                    "Cancel",
                    t.text_secondary,
                    Color::TRANSPARENT,
                )
                .on_press(Home::cancel_place),
            )
            .child(button("save-place", "Create", Color::WHITE, accent).on_press(Home::save_place)),
    )
}

pub(super) fn choice(key: &str, name: &str, selected: bool, t: tok::Theme, accent: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(name)
        .focusable(true)
        .h(32.)
        .px(10.)
        .gap(8.)
        .center_y()
        .radius(7.)
        .fill(if selected {
            accent.alpha(0.10)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.08))
        .child(text(if selected { "✓" } else { " " }).w(16.).color(accent))
        .child(
            text(name)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .font(type_::BODY)
                .color(t.text),
        )
}

pub(super) fn filing(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let view = s.task_view();
    let form = col().key("filing").gap(3.);
    if view.move_offer(task).is_none() {
        let form = form.child(
            text(s.org.path(&task.location()))
                .font(type_::BODY)
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
        return if view.projection(task).offers.toggle_next.is_some() {
            form.child(next_switch(s, task, t, accent))
        } else {
            form
        };
    }
    let project = task
        .project_id
        .as_deref()
        .and_then(|id| s.org.project_info(id));
    let mut form = form.child(
        field(
            "move-task",
            &icons::FOLDER,
            "Project",
            project.map_or("None", |p| p.0),
            t,
            accent,
        )
        .on_press(|s: &mut Home| s.org.picker = Some(Picker::Move)),
    );
    if !s.org.areas.is_empty() {
        let area = s
            .org
            .areas
            .iter()
            .find(|a| Some(&a.id) == task.area_id.as_ref())
            .map_or("None", |a| a.name.as_str());
        form = form.child(if s.task_view().area_offer(task).is_none() {
            field_row("inherited-area", &icons::GRID, "Area", area, t).child(
                text("via project")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
        } else {
            field("task-area", &icons::GRID, "Area", area, t, accent)
                .on_press(|s: &mut Home| s.org.picker = Some(Picker::Area))
        });
    }
    let value = match (&task.assigned_to, task.assignment_source.as_deref()) {
        (Some(name), Some(source @ ("Project" | "Area"))) => format!("{name} · {source}"),
        (Some(name), _) => name.clone(),
        _ => "Unassigned".into(),
    };
    form.child(
        field(
            "assign-task",
            &icons::ASSIGN,
            "Assigned to",
            &value,
            t,
            accent,
        )
        .on_press(Home::assign_selection),
    )
    .child(next_switch(s, task, t, accent))
}

fn next_switch(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let Some(toggle) = s
        .task_view()
        .projection(task)
        .offers
        .toggle_next
        .map(|o| o.edit())
    else {
        return el();
    };
    let id = task.id.clone();
    let next = task.next;
    row()
        .key("detail-next")
        .role("switch")
        .label("Next")
        .help(next_help(task, s.clock_ms))
        .checked(next)
        .focusable(true)
        .h(30.)
        .center_y()
        .gap(8.)
        .radius(6.)
        .hover(t.hover)
        .child(icons::glyph(
            &icons::NEXT,
            if next { accent } else { t.text_secondary },
        ))
        .child(
            text("Next")
                .grow(1.)
                .font(type_::BODY)
                .color(t.text_secondary),
        )
        .child(picker::switch(next, t, accent))
        .on_press(move |s: &mut Home| s.submit(id.clone(), toggle.clone()))
}

fn field(
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    value: &str,
    t: tok::Theme,
    accent: Color,
) -> El {
    field_row(key, icon, label, value, t)
        .role("button")
        .focusable(true)
        .hover(accent.alpha(0.08))
        .child(icons::glyph(&icons::SELECT, t.text_secondary))
}

fn field_row(key: &str, icon: &'static rune::Icon, label: &str, value: &str, t: tok::Theme) -> El {
    row()
        .key(key)
        .label(format!("{label}, {value}"))
        .h(30.)
        .center_y()
        .gap(8.)
        .radius(6.)
        .child(icons::glyph(icon, t.text_secondary))
        .child(
            text(label)
                .font(type_::BODY)
                .color(t.text_secondary)
                .grow(1.),
        )
        .child(
            text(value)
                .truncate()
                .min_w(0.)
                .shrink()
                .font(type_::BODY)
                .color(t.text),
        )
}

pub(super) fn destinations(
    mut panel: El,
    s: &Home,
    task: &gtd_core::Task,
    t: tok::Theme,
    accent: Color,
) -> El {
    let area_only = s.org.picker == Some(Picker::Area);
    let heading = |title: &str| text(title).font(type_::LABEL).color(t.text_secondary);
    let option = |key: &str, target: Location| {
        let current = task.location();
        let area_offer = s.task_view().area_offer(task);
        let move_offer = s.task_view().move_offer(task);
        let selected = if area_only {
            target == task.area_id.clone().map(Location::Area).unwrap_or_default()
        } else {
            target == current
        };
        let key_id = task.id.clone();
        let label = if area_only && target == Location::Unfiled {
            "No area".to_owned()
        } else {
            s.org.path(&target)
        };
        choice(key, &label, selected, t, accent).on_press(move |s: &mut Home| {
            if selected {
                s.org.picker = None;
                return;
            }
            if area_only {
                s.org.picker = None;
                let area = match &target {
                    Location::Area(id) => Some(id.clone()),
                    _ => None,
                };
                if let Some(offer) = area_offer {
                    s.submit(key_id.clone(), offer.edit(area));
                }
            } else if let Some(offer) = &move_offer {
                s.move_task(offer.clone(), target.clone());
            }
        })
    };
    panel = panel.child(
        row()
            .center_y()
            .child(heading(if area_only { "Area" } else { "Move to" }).grow(1.))
            .child(
                button("cancel-move", "Cancel", accent, Color::TRANSPARENT)
                    .px(4.)
                    .on_press(|s: &mut Home| s.org.picker = None),
            ),
    );
    let mut choices = col()
        .gap(4.)
        .child(option("move-unfiled", Location::Unfiled));
    if !area_only && !s.org.projects.is_empty() {
        choices = choices.child(heading("Projects"));
        for project in &s.org.projects {
            choices = choices.child(option(
                &format!("move-project-{}", project.id),
                Location::Project(project.id.clone()),
            ));
        }
    }
    if !s.org.areas.is_empty() {
        if !area_only {
            choices = choices.child(heading("Areas"));
        }
        for area in &s.org.areas {
            choices = choices.child(option(
                &format!("move-area-{}", area.id),
                Location::Area(area.id.clone()),
            ));
        }
    }
    panel.child(choices)
}

pub(super) fn confirm(
    panel: El,
    s: &Home,
    task: &gtd_core::Task,
    destination: &Location,
    t: tok::Theme,
    accent: Color,
) -> El {
    let message = format!(
        "Remove this task from {} and move it to {}?",
        s.org.name(&task.location()).unwrap_or("its project"),
        s.org.path(destination)
    );
    panel
        .child(
            text(message)
                .wrap_anywhere()
                .w_full()
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            button("confirm-move", "Remove and move", Color::WHITE, accent)
                .on_press(Home::confirm_move),
        )
        .child(
            button("cancel-move", "Cancel", t.text, Color::TRANSPARENT)
                .on_press(|s: &mut Home| s.org.confirmation = None),
        )
}
