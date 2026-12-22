use super::*;
use gtd_core::task_view::{Facet, Filter, NoteStatus};

impl Phone {
    pub(super) fn toggle_filter(&mut self, filter: Filter) {
        if let Some(i) = self.filters.iter().position(|f| *f == filter) {
            self.filters.remove(i);
        } else {
            self.filters.push(filter);
        }
    }
}

fn title(note: &NoteRecord) -> String {
    note.subject_title
        .as_deref()
        .or(note.task_title.as_deref())
        .or_else(|| note.body.lines().next())
        .unwrap_or("Conversation")
        .to_owned()
}

pub(super) fn author(note: &NoteRecord) -> &str {
    if matches!(note.actor.as_str(), "owner" | "local-owner") {
        "You"
    } else {
        note.author_key()
    }
}

impl Style {
    pub(super) fn thread_scroll(&self, body: El) -> El {
        body.on_scroll_tail_gap_if(0., |s: &mut Phone, below| {
            let changed = s.thread_below != below;
            s.thread_below = below;
            changed
        })
    }

    pub(super) fn mark_all_seen(&self, commands: Vec<TaskWrite>) -> El {
        button("Mark all as seen", "Mark all as seen", move |s, _| s.batch(commands.clone()))
            .min_w(0.)
            .shrink()
            .child(icon(&CHECK, 16.).color(self.blue))
            .child(self.label("Mark all as seen", 14., 500., self.blue).wrap().shrink())
    }

    fn thread_actions(&self, s: &Phone, commands: Vec<TaskWrite>, has_notes: bool) -> Option<El> {
        let jump = has_notes && s.thread_below;
        let bulk = commands.len() > 1;
        if !jump && !bulk {
            return None;
        }
        let mut bar = row().items_center().gap(8.);
        if bulk {
            bar = bar.child(self.mark_all_seen(commands));
        }
        if jump {
            let mut newest = button("Jump to newest", "Jump to newest", |_, tx| {
                tx.scroll_to_bottom_instant("thread");
            }).min_w(44.).center().child(icon(&DOWN, 18.).color(self.t.text_secondary));
            if !bulk {
                newest = newest.child(self.label("Jump to newest", 14., 500., self.t.text_secondary).wrap());
            }
            bar = bar.child(space()).child(newest);
        }
        Some(bar)
    }

    pub(super) fn note_filters(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut view = data.view(List::All);
        view.focus = s.area.as_deref();
        let mut list = col().gap(6.);
        for (name, facet) in [
            ("When", Facet::NoteDate),
            ("Linked task", Facet::Status),
            ("Author", Facet::Author),
            ("Mentions", Facet::Mention),
            ("Projects", Facet::Project),
        ] {
            let options = view.note_options(
                facet,
                s.notes
                    .iter()
                    .filter(|n| s.area.is_none() || s.area == n.area_id),
            );
            if options.is_empty() {
                continue;
            }
            list = list.child(self.label(name, 16., 650., self.t.text));
            for filter in options {
                let label = match &filter {
                    Filter::Author(a) if a == "local-owner" || a == "owner" => "You",
                    Filter::Author(a) | Filter::Mention(a) => a.as_str(),
                    Filter::Project(id) => data
                        .projects
                        .iter()
                        .find(|p| &p.id == id)
                        .map(|p| p.name.as_str())
                        .or_else(|| {
                            data.completed
                                .iter()
                                .find(|p| &p.id == id)
                                .map(|p| p.name.as_str())
                        })
                        .unwrap_or("Closed project"),
                    Filter::NoProject => "No project",
                    Filter::NoteDay(true) => "Today",
                    Filter::NoteDay(false) => "Yesterday",
                    Filter::Status(status) => match status {
                        NoteStatus::Open => "Open",
                        NoteStatus::Later => "Maybe later",
                        NoteStatus::Completed => "Completed",
                        NoteStatus::Dropped => "Dropped",
                    },
                    _ => continue,
                }
                .to_owned();
                list = list.child(self.choice(
                    format!("notes-{filter:?}"),
                    &label,
                    s.filters.contains(&filter),
                    move |s, _| s.toggle_filter(filter.clone()),
                ));
            }
        }
        list
    }
    pub(super) fn conversations(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut view = data.view(List::All);
        view.filters = &s.filters;
        let project = |n: &NoteRecord| {
            data.projects
                .iter()
                .find(|p| Some(&p.id) == n.project_id.as_ref())
                .map_or("", |p| p.name.as_str())
        };
        let query = s.notes_query.text.trim().to_lowercase();
        let groups = s.order.groups(
            s.notes
                .iter()
                .filter(|n| s.area.is_none() || s.area == n.area_id),
            project,
        );
        let matching = groups
            .iter()
            .filter_map(|group| {
                let entries = group
                    .iter()
                    .copied()
                    .filter(|note| {
                        view.matches_note(
                            note,
                            note.task_id.as_ref().and_then(|id| s.task(id)),
                            project(note),
                            &query,
                        )
                    })
                    .collect::<Vec<_>>();
                let first = *group.last()?;
                (!entries.is_empty()).then_some((group, entries, first))
            })
            .collect::<Vec<_>>();
        let mut list = col();
        if let Some(selection) = &s.notes_selection {
            let subjects: std::collections::HashSet<_> = matching
                .iter()
                .map(|(_, _, first)| first.subject.clone())
                .collect();
            if subjects != *selection {
                list = list.child(self.action("Select all matches", move |s, tx| {
                    tx.instant();
                    s.notes_selection = Some(subjects.clone());
                }));
            }
            for (label, markdown, full) in [
                ("Copy matches", false, false),
                ("Copy matches as Markdown", true, false),
                ("Copy entire conversations", false, true),
            ] {
                let output = matching
                    .iter()
                    .filter(|(_, _, first)| selection.contains(&first.subject))
                    .map(|(group, entries, first)| {
                        let format = if markdown {
                            gtd_core::copy::Format::Markdown
                        } else {
                            gtd_core::copy::Format::Plain
                        };
                        gtd_core::copy::conversation(
                            if full { group } else { entries },
                            Some(&title(first)),
                            format,
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if !output.is_empty() {
                    list = list.child(
                        self.action(label, move |s, _| s.host.call(&format!("copy:{output}"))),
                    );
                }
            }
        }
        if matching.is_empty() {
            let unfiltered = s.filters.is_empty() && query.is_empty();
            list = list.child(
                col()
                    .py(22.)
                    .gap(7.)
                    .child(
                        self.label(
                            if unfiltered {
                                "No notes yet"
                            } else {
                                "No matching notes"
                            },
                            20.,
                            650.,
                            self.t.text,
                        )
                        .wrap(),
                    )
                    .child(if unfiltered {
                        self.label(
                            "Start a conversation in a task, or use + to write a note.",
                            16.,
                            440.,
                            self.t.text_secondary,
                        )
                        .wrap()
                    } else {
                        self.action("Clear filters", |s, tx| {
                            s.filters.clear();
                            s.notes_query = TextEdit::default();
                            tx.blur();
                        })
                    }),
            );
        }
        for (_, entries, first) in matching {
            let latest = entries.iter().copied().find(|note| !note.title_only).unwrap_or(entries[0]);
            let name = title(first);
            let subject = latest.subject.clone();
            let preview_entry = (!latest.title_only).then(|| latest.id.clone());
            let mut preview = col().grow(1.).min_w(0.).gap(5.);
            if !latest.title_only {
                preview = preview.child(
                    self.label(
                        format!("{} · {}", author(latest), latest.local_time),
                        13.,
                        520.,
                        self.t.text_secondary,
                    )
                    .wrap(),
                );
            }
            preview = preview.child(
                self.label(name.clone(), 16., 600., self.t.text).truncate(),
            );
            if !latest.title_only && latest.body.trim() != name {
                preview = preview.child(
                    self.label(latest.body.clone(), 16., 420., self.t.text)
                        .wrap_anywhere()
                        .max_lines(3),
                );
            }
            let context = [
                latest
                    .task_id
                    .as_deref()
                    .and_then(|id| s.task(id))
                    .and_then(|task| match NoteStatus::of(task) {
                        NoteStatus::Completed => Some("Completed"),
                        NoteStatus::Dropped => Some("Dropped"),
                        NoteStatus::Later => Some("Maybe later"),
                        NoteStatus::Open => None,
                    })
                    .map(str::to_owned),
                Some(project(latest).to_owned()).filter(|name| !name.is_empty()),
                latest
                    .area_id
                    .as_deref()
                    .filter(|_| s.area.is_none())
                    .map(|id| area(data, Some(id))),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            if !context.is_empty() {
                preview =
                    preview.child(self.label(context, 13., 500., self.t.text_secondary).wrap());
            }
            let selected = s
                .notes_selection
                .as_ref()
                .is_some_and(|keys| keys.contains(&latest.subject));
            list = list
                .child(
                    button(format!("group-{:?}", subject), &name, move |s, tx| {
                        tx.instant();
                        if let Some(selection) = &mut s.notes_selection {
                            if !selection.remove(&subject) {
                                selection.insert(subject.clone());
                            }
                            return;
                        }
                        tx.blur();
                        tx.animated();
                        if let Some(id) = &preview_entry {
                            s.open_note_result(id, tx);
                        } else {
                            s.topic = Some(subject.clone());
                            tx.scroll_to_bottom_instant("thread");
                        }
                    })
                    .a11y_selected(selected)
                    .py(12.)
                    .gap(10.)
                    .child(if s.notes_selection.is_some() {
                        if selected {
                            icon(&CHECK, 20.).color(self.blue)
                        } else {
                            icon(&TASK, 20.).color(self.t.text_secondary)
                        }
                    } else {
                        el()
                    })
                    .child(preview)
                    .child(if s.notes_selection.is_none() {
                        icon(&RIGHT, 15.).color(self.t.text_secondary)
                    } else {
                        el()
                    }),
                )
                .child(el().h(1.).fill(self.t.card_border));
        }
        list
    }

    pub(super) fn note_count_heading(&self, count: usize) -> El {
        let label = gtd_core::task_view::task_note_count_label(count);
        self.label(label, 14., 500., self.t.text_secondary).ml(DETAIL_INSET)
    }

    pub(super) fn entries(&self, s: &Phone, heading: El) -> (El, Option<El>) {
        let subject = s.subject();
        let unseen = match subject.as_ref() {
            Some(NoteSubject::Task(key)) => s.data.as_ref().and_then(|data| data.data.unseen.get(key)),
            _ => None,
        };
        let mut commands = Vec::new();
        let mut list = col().gap(8.).child(heading);
        let mut history = col().fill(self.t.card).radius(16.);
        let mut has_notes = false;
        for note in s.notes.iter().rev().filter(|n| !n.title_only && Some(&n.subject) == subject.as_ref()) {
            if has_notes { history = history.child(el().h(1.).ml(14.).mr(14.).fill(self.t.separator)); }
            has_notes = true;
            let key = note.id.clone();
            let open = button(format!("entry-{key}"), &note.body, move |s, tx| {
                s.entry = Some(key.clone());
                s.sheet = Some(Sheet::Reader);
                tx.blur();
            })
            .grow(1.)
            .min_w(0.)
            .py(12.)
            .pl(14.)
            .child(col().min_w(0.).grow(1.).gap(6.)
                .child(self.label(format!("{}  ·  {}", author(note), note.local_time),
                    13., 550., self.t.text_secondary).wrap())
                .child(self.label(note.body.clone(), 16., 400., self.t.text)
                    .wrap_anywhere().max_lines(3)));
            let mut card = row().child(open);
            if s.detail.is_some() && s.entry.as_ref() == Some(&note.id) {
                card = card.fill(self.blue.alpha(0.075)).radius(10.);
            }
            if let Some(event) = unseen.and_then(|events| events.iter().find(|event| {
                event.sequence == note.sequence || event.sequence == note.updated_sequence
            })) {
                let command = library::update(event.task_id.clone(), event.mark_seen());
                commands.push(command.clone());
                let label = format!("Mark note as seen: {}", note.body);
                card = card.child(button(format!("seen-note-{}", note.id), &label, move |s, _| {
                    s.write(command.clone().into());
                }).size(44., 44.).shrink_by(0.).center()
                    .child(icon(&CHECK, 17.).color(self.blue)));
            } else {
                card = card.pr(14.);
            }
            history = history.child(card);
        }
        if has_notes { list = list.child(history); }
        (list, self.thread_actions(s, commands, has_notes))
    }

    pub(super) fn composer(&self, s: &Phone) -> El {
        let empty = TextEdit::default();
        let Some(subject) = s.subject() else { return el() };
        let input = s.threads.input(&subject).unwrap_or(&empty);
        row()
            .items_center()
            .gap(8.)
            .child(
                text_input(input, TextStyle::new(17. * self.scale, 400.))
                    .key("reply")
                    .label("Message")
                    .placeholder(if matches!(subject, NoteSubject::Project(_)) {
                        "Add a project note…"
                    } else {
                        "Write a note…"
                    }, self.t.text_secondary)
                    .color(self.t.text)
                    .min_h(48.)
                    .max_h(112.)
                    .grow(1.)
                    .min_w(0.)
                    .fill(self.t.card)
                    .radius(20.)
                    .px(14.)
                    .py(12.)
                    .on_edit(move |s: &mut Phone| s.reply_input(subject.clone()))
                    .on_input_change(|s: &mut Phone, _| s.checkpoint_notes())
                    .on_submit(Phone::reply),
            )
            .child(
                button("send-message", "Send", Phone::reply)
                    .disabled(input.text.trim().is_empty())
                    .size(44., 44.)
                    .radius(22.)
                    .center()
                    .fill(if input.text.trim().is_empty() {
                        self.t.control_off
                    } else {
                        self.blue
                    })
                    .child(icon(&UP, 22.).color(self.t.card)),
            )
    }

    pub(super) fn conversation(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let project = match (&s.topic, s.project()) {
            (Some(NoteSubject::Project(id)), Some(Location::Project(scope))) if id == scope =>
                data.projects.iter().find(|p| &p.id == id),
            _ => None,
        };
        let heading = if matches!(s.topic, Some(NoteSubject::Project(_))) {
            let count = s.notes.iter().filter(|n| !n.title_only && Some(&n.subject) == s.topic.as_ref()).count();
            self.note_count_heading(count)
        } else {
            self.label("Notes", 19., 650., self.t.text)
        };
        let (entries, actions) = self.entries(s, heading);
        let [top, right, bottom, left] = self.inset;
        let name = match &s.topic {
            Some(NoteSubject::Project(id)) => location(data, &Location::Project(id.clone())),
            _ => s.notes.iter().rev()
                .find(|n| Some(&n.subject) == s.topic.as_ref())
                .map(title)
                .unwrap_or_else(|| "Notes".into()),
        };
        let page = col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .key("conversation")
            .on_mount(page_mounted)
            .modal_tx(false, Phone::back)
            .a11y_modal()
            .pt(top + 6.)
            .pl(left + 18.)
            .pr(right + 18.)
            .pb(bottom.max(self.keyboard) + 6.)
            .gap(12.)
            .fill(self.t.bg)
            .child(
                row()
                    .items_center()
                    .gap(12.)
                    .child(self.back())
                    .children(project.is_none().then(||
                        self.label(name, 19., 650., self.t.text)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ))
                    .child(space())
                    .child(self.actions())
                    .child(self.activity_button(s, data))
                    .child(self.view_settings_button()),
            );
        // Anchor navigation targets while the conversation slides into view.
        let content = col()
            .key("conversation-content")
            .grow(1.)
            .min_h(0.)
            .gap(12.)
            .transition(slide(Edge::Trailing))
            .transition_motion(page_motion(), page_motion())
            .child(
                if let Some(NoteSubject::Task(key)) = &s.topic
                    && let Some(task) = s.task(key)
                {
                    let key = key.clone();
                    let status = if task.completed_ms.is_some() {
                        "Completed"
                    } else if task.dropped.is_some() {
                        "Dropped"
                    } else if task.maybe_later {
                        "Maybe later"
                    } else if task.next {
                        "Next"
                    } else {
                        "Active"
                    };
                    button("open-task", "Open task", move |s, _| {
                        s.return_topic = s.topic.take();
                        s.detail = Some(key.clone());
                    })
                    .px(12.)
                    .radius(12.)
                    .fill(self.t.card)
                    .child(
                        self.label(
                            format!(
                                "{} · {} · {}",
                                status,
                                location(data, &task.location()),
                                area(data, task.area_id.as_deref())
                            ),
                            15.,
                            550.,
                            self.blue,
                        )
                        .wrap(),
                    )
                    .child(icon(&RIGHT, 16.).color(self.blue))
                } else {
                    el()
                },
            )
            .child(
                self.thread_scroll(
                    col()
                        .key("thread")
                        .min_h(0.)
                        .grow(1.)
                        .gap(16.)
                        .scroll(ScrollSpec::default())
                        .children(project.map(|p| self.project_details(s, data, p)))
                        .child(entries),
                ),
            )
            .children(actions)
            .child(self.composer(s));
        page.child(content)
    }
}
