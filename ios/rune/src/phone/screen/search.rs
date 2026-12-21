use super::*;
use gtd_core::{SearchGroup, SearchKind};
use std::cmp::Reverse;

impl Style {
    pub(super) fn search_field(&self, s: &Phone) -> El {
        row()
            .items_center()
            .gap(8.)
            .min_h(48.)
            .pl(12.)
            .pr(4.)
            .fill(self.t.card)
            .border(1., self.t.card_border)
            .radius(14.)
            .child(icon(&FIND, 18.).color(self.t.text_secondary))
            .child(
                text_input(&s.query, TextStyle::new(17. * self.scale, 400.))
                    .key("query")
                    .label("Search tasks")
                    .single_line()
                    .align_y(rune::Align::Center)
                    .placeholder("Search your library", self.t.text_secondary)
                    .color(self.t.text)
                    .on_edit(|s: &mut Phone| &mut s.query)
                    .on_input_change(|s: &mut Phone, tx| {
                        tx.scroll_to_y(s.list_key(), 0.);
                        s.search(50)
                    })
                    .on_submit(|_: &mut Phone, tx| tx.blur())
                    .min_h(46.)
                    .min_w(0.)
                    .grow(1.),
            )
            .children((!s.query.text.is_empty()).then(|| {
                button("Clear", "Clear", |s, tx| {
                    s.query = TextEdit::default();
                    tx.scroll_to_y(s.list_key(), 0.);
                    s.search(50);
                    tx.blur();
                })
                .size(44., 44.)
                .shrink_by(0.)
                .center()
                .child(icon(&CLOSE, 17.).color(self.t.text_secondary))
            }))
    }

    pub(super) fn search_results(&self, s: &Phone, data: &TaskSnapshot) -> El {
        if s.query.text.trim().is_empty() {
            return self.recent_tasks(s, data);
        }
        let Some(page) = &s.results else {
            return self
                .label(
                    if s.error.is_some() {
                        "Search unavailable"
                    } else {
                        "Searching…"
                    },
                    16.,
                    400.,
                    self.t.text_secondary,
                )
                .py(12.);
        };
        let mut rows = col().gap(6.);
        if page.hits.is_empty() {
            return rows.child(
                self.label("No matches", 17., 500., self.t.text_secondary)
                    .py(12.),
            );
        }
        let view = s.task_view(data);
        for (group, title) in [
            (SearchGroup::Projects, "Projects"),
            (SearchGroup::Tasks, "Tasks"),
            (SearchGroup::Notes, "Notes"),
            (SearchGroup::Completed, "Completed"),
        ] {
            let hits = page.hits.iter().filter(|hit| hit.group == group);
            let count = hits.clone().count();
            if count == 0 {
                continue;
            }
            rows = rows.child(
                row()
                    .items_center()
                    .gap(8.)
                    .pt(10.)
                    .child(self.label(title, 18., 650., self.t.text).role("heading"))
                    .child(self.label(count.to_string(), 14., 500., self.t.text_secondary)),
            );
            for hit in hits {
                let (kind, symbol, name) = match hit.kind {
                    SearchKind::Task => ("Task", &TASK, hit.title.as_ref()),
                    SearchKind::Note => {
                        ("Note", &NOTES, hit.excerpt.as_ref().or(hit.title.as_ref()))
                    }
                    SearchKind::Project => ("Project", &FOLDER, hit.title.as_ref()),
                    _ => continue,
                };
                let Some(name) = name else { continue };
                let id = hit.id.clone();
                let target = hit.kind;
                let subtitle = match target {
                    SearchKind::Note => hit.author.as_deref(),
                    _ => hit.project.as_deref().or(hit.area.as_deref()),
                };
                let task = (target == SearchKind::Task).then(|| s.task(&id)).flatten();
                let status_icon = if task.is_some_and(|task| task.completed_ms.is_some()) {
                    self.completion_mark(true)
                } else {
                    icon(symbol, 20.).color(self.t.text_secondary)
                };
                rows = rows.child(self.search_row(
                    format!("hit-{kind}-{id}"),
                    name,
                    subtitle,
                    status_icon,
                    task.and_then(|task| self.completion_control(&view, task, &view.projection(task).offers)),
                    move |s, tx| {
                        tx.instant();
                        tx.blur();
                        match target {
                            SearchKind::Note => {
                                s.open_note_result(&id, tx);
                            }
                            SearchKind::Project => {
                                s.open_project(Tab::Search, Location::Project(id.clone()), tx)
                            }
                            SearchKind::Task => {
                                tx.animated();
                                s.detail = Some(id.clone());
                            }
                            SearchKind::Activity => {}
                        }
                    },
                ));
            }
        }
        if page.more {
            let limit = page.hits.len() + 50;
            rows = rows.child(self.action("Show more", move |s, _| s.search(limit)));
        }
        rows
    }

    fn recent_tasks(&self, s: &Phone, data: &TaskSnapshot) -> El {
        const LIMIT: usize = 4;
        let mut view = data.view(List::All);
        view.focus = s.area.as_deref();
        let mut recent = Vec::<&Task>::with_capacity(LIMIT);
        for task in view.rows(List::All) {
            let order = |task: &Task| Reverse((task.created_ms, task.activity_sequence));
            let index = recent.partition_point(|before| order(before) <= order(task));
            if index < LIMIT {
                if recent.len() == LIMIT {
                    recent.pop();
                }
                recent.insert(index, task);
            }
        }
        if recent.is_empty() {
            return self
                .label("No recent tasks", 17., 500., self.t.text_secondary)
                .py(12.);
        }
        let mut rows = col().gap(6.).child(
            self.label("Recent", 18., 650., self.t.text)
                .role("heading")
                .pt(10.),
        );
        let task_view = s.task_view(data);
        for task in recent {
            let id = task.id.clone();
            let place = location(data, &task.location());
            rows = rows.child(self.search_row(
                format!("recent-{id}"),
                &task.title,
                Some(&place),
                icon(&TASK, 20.).color(self.t.text_secondary),
                self.completion_control(&task_view, task, &task_view.projection(task).offers),
                move |s, tx| {
                    tx.animated();
                    tx.blur();
                    s.detail = Some(id.clone());
                },
            ));
        }
        rows
    }

    fn search_row(
        &self,
        key: String,
        name: &str,
        subtitle: Option<&str>,
        status_icon: El,
        control: Option<El>,
        action: impl Fn(&mut Phone, &mut Tx) + 'static,
    ) -> El {
        let show_icon = control.is_none();
        row()
            .items_center()
            .pl(2.)
            .fill(self.t.bg)
            .radius(12.)
            .children(control)
            .child(
                button(key, name, action)
                    .grow(1.)
                    .min_w(0.)
                    .min_h(54.)
                    .gap(8.)
                    .py(9.)
                    .pr(10.)
                    .children(show_icon.then(|| {
                        el().size(44., 44.).shrink_by(0.).center().child(status_icon)
                    }))
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .gap(4.)
                            .child(
                                self.label(name, 15.5, 520., self.t.text)
                                    .truncate(),
                            )
                            .children(subtitle.map(|label| {
                                self.label(label, 14., 450., self.t.text_secondary)
                                    .max_lines(1)
                            })),
                    )
                    .child(icon(&RIGHT, 15.).color(self.t.text_secondary)),
            )
    }
}
