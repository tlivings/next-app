use super::*;
use gtd_core::ReviewDecision;

impl Style {
    pub(super) fn empty_next(&self, s: &Phone) -> El {
        let read = &s.host.read;
        let resume = s.review_starts.contains_key(&s.area)
            || read.reviews.iter().any(|w| w.area == s.area && !w.items.is_empty());
        let can_review = !s.host.project_only && (resume || read.available_review_scopes.contains(&s.area));
        let (label, hint, glyph) = if !can_review {
            ("Browse Library", "Choose a task to add to Next.", &BOOKS)
        } else if resume {
            ("Continue review", "Pick up where you left off.", &COMPASS)
        } else {
            ("Start review", "A quick review can help you choose what to do next.", &COMPASS)
        };
        let browse = |s: &mut Phone, tx: &mut Tx| s.switch_tab(Tab::All, true, tx);
        col().grow(1.).center().px(18.).py(22.).gap(6.)
            .child(el().size(54., 54.).center().radius(27.).fill(self.blue.alpha(0.10))
                .child(icon(&CHECK, 26.).color(self.blue)))
            .child(self.label("Nothing up next", 23., 650., self.t.text).mt(8.))
            .child(self.label(hint, 15., 450., self.t.text_secondary)
                .max_w(250.).wrap().align(rune::Align::Center))
            .child(button(label, label, move |s, tx| {
                if can_review {
                    s.switch_tab(Tab::Review, true, tx);
                    s.start_review();
                } else {
                    browse(s, tx);
                }
            }).mt(8.).px(18.).center().radius(24.).fill(self.blue)
                .child(icon(glyph, 18.).color(self.t.card))
                .child(self.label(label, 16., 600., self.t.card)))
            .children(can_review.then(|| self.action("Browse Library", browse)))
    }

    fn review_papers(&self) -> El {
        let sheet = || {
            col()
                .size(96., 67.)
                .radius(12.)
                .border(1., self.t.card_border)
        };
        let line = |width| {
            row()
                .items_center()
                .gap(8.)
                .child(el().size(10., 10.).radius(5.).border(1.8, self.blue))
                .child(
                    el().size(width, 4.)
                        .radius(2.)
                        .fill(self.t.text_secondary.alpha(0.38)),
                )
        };
        el().size(124., 94.)
            .child(
                sheet()
                    .absolute(7., 5.)
                    .rotate(-0.19)
                    .fill(self.blue.alpha(0.14)),
            )
            .child(sheet().absolute(16., 12.).rotate(-0.05).fill(self.t.card))
            .child(
                sheet()
                    .absolute(22., 18.)
                    .rotate(0.12)
                    .fill(self.t.card)
                    .shadow(2., 5., self.t.text.alpha(0.08))
                    .center()
                    .gap(9.)
                    .child(line(46.))
                    .child(line(36.)),
            )
    }

    pub(super) fn review(&self, s: &Phone, data: &TaskSnapshot, list: El) -> El {
        let window = s.host.read.reviews.iter().find(|w| w.area == s.area);
        let heading = self.page_heading("Review", &COMPASS);
        let mut content = list.gap(14.).pb(10.);
        if let Some(window) = window.filter(|w| !w.items.is_empty()) {
            let mut items = window
                .items
                .iter()
                .filter_map(|i| Some((i, s.task(&i.task_id)?)))
                .collect::<Vec<_>>();
            items.sort_by_key(|(i, _)| {
                s.review_order
                    .iter()
                    .position(|id| id == &i.task_id)
                    .unwrap_or(usize::MAX)
            });
            items.truncate(5);
            content = content.child(row().items_center().child(heading.grow(1.)).child(
                self.label(
                    format!("{} left", window.items.len()),
                    15.,
                    550.,
                    self.t.text_secondary,
                ),
            ));
            let selected = items
                .iter()
                .position(|(i, _)| Some(&i.task_id) == s.review_focus.as_ref())
                .unwrap_or(0);
            if !items.is_empty() {
                let (item, task) = items.remove(selected);
                let since = window.later_since_ms.get(&task.id);
                let days = data
                    .clock_ms
                    .saturating_sub(since.copied().unwrap_or(task.last_activity_ms))
                    .max(0)
                    / 86_400_000;
                let context = match (since, days) {
                    (Some(_), 0) => "Moved to Maybe Later today".into(),
                    (Some(_), 1) => "In Maybe Later for 1 day".into(),
                    (Some(_), _) => format!("In Maybe Later for {days} days"),
                    (None, _) => {
                        let when = match days {
                            0 => "today".into(),
                            1 => "1 day ago".into(),
                            _ => format!("{days} days ago"),
                        };
                        if task.maybe_later {
                            format!("Maybe Later · Last active {when}")
                        } else {
                            format!("Last active {when}")
                        }
                    }
                };
                let mut card = col()
                    .key(format!("candidate-{}", task.id))
                    .px(16.)
                    .py(15.)
                    .gap(12.)
                    .radius(21.)
                    .fill(self.t.card)
                    .border(1., self.t.card_border)
                    .shadow(2., 5., self.t.text.alpha(0.06))
                    .child(
                        row()
                            .items_center()
                            .gap(6.)
                            .child(icon(&FOLDER, 16.).color(self.t.text_secondary))
                            .child(
                                self.label(
                                    location(data, &task.location()),
                                    14.,
                                    500.,
                                    self.t.text_secondary,
                                )
                                .min_w(0.)
                                .wrap(),
                            ),
                    )
                    .child(
                        self.label(&task.title, 23., 650., self.t.text)
                            .wrap_anywhere()
                            .key("review-title")
                            .role("heading")
                            .focusable(true),
                    )
                    .child(self.label(context, 14., 450., self.t.text_secondary).wrap());
                if let Some(note) = s
                    .notes
                    .iter()
                    .filter(|n| {
                        !n.title_only
                            && n.task_id.as_ref() == Some(&task.id)
                            && !n.body.trim().is_empty()
                    })
                    .max_by_key(|n| n.updated_sequence)
                {
                    let key = note.id.clone();
                    let open = s.review_note_open.as_ref() == Some(&key);
                    let body = self
                        .label(&note.body, 15., 450., self.t.text_secondary)
                        .wrap_anywhere();
                    let preview = col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(6.)
                        .child(
                            row()
                                .items_center()
                                .gap(6.)
                                .child(icon(&NOTES, 15.).color(self.t.text_secondary))
                                .child(
                                    self.label("Latest note", 13., 600., self.t.text_secondary)
                                        .grow(1.),
                                )
                                .child(
                                    icon(if open { &DOWN } else { &RIGHT }, 13.)
                                        .color(self.t.text_secondary),
                                ),
                        )
                        .child(if open { body } else { body.max_lines(3) });
                    card = card.child(
                        button(
                            "review-note",
                            &format!("Latest note, {}", note.body),
                            move |s, _| {
                                s.review_note_open = if open { None } else { Some(key.clone()) };
                            },
                        )
                        .px(12.)
                        .py(10.)
                        .fill(self.t.bg)
                        .radius(12.)
                        .child(preview),
                    );
                    if open {
                        let subject = note.subject.clone();
                        card = card.child(self.action("Read notes", move |s, tx| {
                            s.topic = Some(subject.clone());
                            tx.scroll_to_bottom_instant("thread");
                        }));
                    }
                }
                let mut actions = row().items_center().flex_wrap().gap(4.);
                for (name, decision) in [
                    ("Keep", ReviewDecision::Keep),
                    ("Drop", ReviewDecision::Drop),
                    ("Send to Next", ReviewDecision::SendToNext),
                ] {
                    if let Some(command) = window.decision_offer(item, decision) {
                        let mut control = button(name, name, move |s, _| {
                            s.review_note_open = None;
                            s.review(command.clone());
                        })
                        .px(8.)
                        .center();
                        let color = match decision {
                            ReviewDecision::SendToNext => {
                                actions = actions.child(el().grow(1.));
                                control = control
                                    .fill(self.blue)
                                    .radius(12.)
                                    .child(icon(&UP, 16.).color(self.t.card));
                                self.t.card
                            }
                            ReviewDecision::Keep => self.t.text,
                            ReviewDecision::Drop => self.t.text_secondary,
                        };
                        actions = actions.child(control.child(self.label(name, 14., 600., color)));
                    }
                }
                content =
                    content.child(card.child(el().h(1.).fill(self.t.separator)).child(actions));
            }
            if !items.is_empty() {
                let mut queue = col().child(self.label(
                    "Also in this review",
                    16.,
                    650.,
                    self.t.text_secondary,
                ));
                for (_, task) in items {
                    let key = task.id.clone();
                    queue = queue
                        .child(
                            button(format!("review-{key}"), &task.title, move |s, tx| {
                                s.review_focus = Some(key.clone());
                                s.review_note_open = None;
                                tx.scroll_to_y(s.list_key(), 0.);
                            })
                            .py(9.)
                            .child(
                                col()
                                    .grow(1.)
                                    .min_w(0.)
                                    .gap(3.)
                                    .child(
                                        self.label(&task.title, 16., 600., self.t.text)
                                            .truncate(),
                                    )
                                    .child(
                                        self.label(
                                            location(data, &task.location()),
                                            13.,
                                            450.,
                                            self.t.text_secondary,
                                        )
                                        .wrap(),
                                    ),
                            )
                            .child(icon(&RIGHT, 14.).color(self.t.text_secondary)),
                        )
                        .child(el().h(1.).fill(self.t.separator));
                }
                content = content.child(queue);
            }
        } else {
            let mut start = col()
                .grow(1.)
                .center()
                .gap(12.)
                .child(self.review_papers())
                .child(heading);
            if let Some(state) = s.review_starts.get(&s.area) {
                let label = match state {
                    ReviewStart::Preparing => "Opening review…",
                    ReviewStart::WaitingForSync => "Waiting for your library to sync…",
                };
                start = start.child(self.label(label, 16., 450., self.t.text_secondary));
                if matches!(state, ReviewStart::WaitingForSync)
                    && s.host.sync != Some(gtd_core::replication::SyncHealth::Syncing)
                {
                    start = start.child(self.action("Sync now", |s, _| s.sync_now()));
                }
            } else if s.host.read.available_review_scopes.contains(&s.area) {
                start = start
                    .child(self.label(
                        "Revisit your tasks and choose",
                        16.,
                        450.,
                        self.t.text_secondary,
                    ))
                    .child(self.label("what belongs in Next.", 16., 450., self.t.text_secondary))
                    .child(
                        button("Start review", "Start review", |s, _| {
                            s.start_review()
                        })
                        .min_h(48.)
                        .px(21.)
                        .radius(24.)
                        .fill(self.blue)
                        .center()
                        .child(self.label("▶", 15., 650., self.t.card))
                        .child(self.label(
                            "Start review",
                            16.,
                            650.,
                            self.t.card,
                        )),
                    );
            } else {
                start =
                    start.child(self.label("Nothing to review", 17., 500., self.t.text_secondary));
            }
            content = content.child(start);
        }
        if let Some(window) = window {
            for pick in &window.picks {
                if let Some(command) = window.return_offer(pick)
                    && let Some(task) = s.task(&pick.task_id)
                {
                    let label = format!("Return {}", task.title);
                    content = content.child(
                        button(format!("return-{}", task.id), &label, move |s, _| {
                            s.review(command.clone())
                        })
                        .child(self.label(label, 16., 600., self.blue).wrap()),
                    );
                }
            }
        }
        content
    }

    pub(super) fn review_tools(&self, s: &Phone, mut tools: El) -> El {
        if let Some(window) = s.host.read.reviews.iter().find(|w| w.area == s.area) {
            let mut items = window
                .items
                .iter()
                .filter(|i| s.task(&i.task_id).is_some())
                .collect::<Vec<_>>();
            items.sort_by_key(|i| {
                s.review_order
                    .iter()
                    .position(|id| id == &i.task_id)
                    .unwrap_or(usize::MAX)
            });
            for (label, shuffle) in [("Show others", false), ("Shuffle", true)] {
                if items.len() > if shuffle { 1 } else { 5 } {
                    let order = items
                        .iter()
                        .map(|item| item.task_id.clone())
                        .collect::<Vec<_>>();
                    tools = tools.child(self.tool_icon(
                        label,
                        if shuffle { &SHUFFLE } else { &ALL },
                        move |s, tx| {
                            let mut order = order.clone();
                            if shuffle {
                                for i in (1..order.len()).rev() {
                                    order.swap(
                                        i,
                                        getrandom::u64().expect("system random source") as usize
                                            % (i + 1),
                                    );
                                }
                            } else {
                                order.rotate_left(5);
                            }
                            s.review_order = order;
                            s.review_focus = None;
                            s.review_note_open = None;
                            tx.scroll_to_y(s.list_key(), 0.);
                        },
                    ));
                }
            }
        }
        if let Some(command) = s
            .host
            .read
            .reviews
            .iter()
            .find(|w| w.area == s.area)
            .and_then(|w| w.undo_offer())
        {
            tools = tools.child(self.tool_icon("Undo decision", &UNDO, move |s, _| {
                s.review(command.clone())
            }));
        }
        tools
    }
}
