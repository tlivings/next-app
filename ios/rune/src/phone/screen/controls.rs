use super::super::policies::Rule;
use super::*;
use gtd_core::replication::Resolution;

fn period(value: Option<u32>) -> String {
    match value {
        None => "Off".into(),
        Some(1) => "1 day".into(),
        Some(n) => format!("{n} days"),
    }
}

impl Style {
    pub(super) fn controls(&self, s: &Phone, sheet: &Sheet) -> El {
        let mut list = col().gap(8.);
        let message = |text: String| self.label(text, 16., 450., self.t.text).wrap_anywhere();
        match sheet {
            Sheet::Resolve(offer) => {
                let ResolutionOffer { key, replacement, server, local } = offer.clone();
                let keep = key.clone();
                list = list
                    .child(self.settings_group(
                        "Authority",
                        col().py(8.).child(
                            message(
                                server.clone().unwrap_or_else(|| {
                                    "Keep the main device’s version.".into()
                                }),
                            ),
                        ),
                    ))
                    .child(self.settings_group(
                        "This iPhone",
                        col().py(8.).child(message(local.clone())),
                    ))
                    .child(self.action(
                        if server.is_some() {
                            "Keep authority title"
                        } else {
                            "Keep main version"
                        },
                        move |s, _| {
                            s.busy = true;
                            s.send(Request::Resolve(keep.clone(), Resolution::KeepServer))
                        },
                    ));
                if let Some(replace) = replacement {
                    let op = id();
                    list = list
                        .child(
                            text_input(
                                &s.resolved_title,
                                TextStyle::new(17. * self.scale, 450.),
                            )
                            .key("resolved-title")
                            .label("Resolved title")
                            .single_line()
                            .min_h(44.)
                            .px(10.)
                            .radius(8.)
                            .fill(self.t.card)
                            .color(self.t.text)
                            .on_edit(|s: &mut Phone| &mut s.resolved_title),
                        )
                        .child(
                            self.action("Save resolved title", move |s, tx| {
                                tx.blur();
                                s.busy = true;
                                s.send(Request::Resolve(
                                    key.clone(),
                                    replace.command(op.clone(), s.resolved_title.text.clone()),
                                ))
                            })
                            .disabled(s.busy || s.resolved_title.text.trim().is_empty()),
                        );
                }
            }
            Sheet::Delete(name, delete) => {
                let delete = delete.clone();
                list = list
                    .child(message(format!(
                        "Permanently delete {name}? This cannot be undone."
                    )))
                    .child(self.action("Delete permanently", move |s, _| {
                        s.write(TaskWrite::Delete(delete.clone()).into())
                    }));
            }
            Sheet::Preview(preview) => {
                let changed = s.policy != s.host.read.policy;
                for rule in Rule::ALL {
                    let before = rule.days(s.host.read.aging, s.host.read.policy);
                    let after = rule.days(s.aging, s.policy);
                    if before != after {
                        list = list.child(
                            col()
                                .gap(6.)
                                .padding(14.)
                                .radius(14.)
                                .fill(self.t.card)
                                .child(self.label(rule.name(), 16., 600., self.t.text).wrap())
                                .child(
                                    self.label(
                                        format!("{} → {}", period(before), period(after)),
                                        16.,
                                        500.,
                                        self.blue,
                                    )
                                    .wrap(),
                                ),
                        );
                    }
                }
                if changed {
                    let Some(plan) = preview else {
                        return list.child(
                            self.settings_hint("Review the current cleanup settings again."),
                        );
                    };
                    for (kind, before, after, tasks, notes) in [
                        (
                            "Dropped",
                            s.host.read.policy.dropped,
                            s.policy.dropped,
                            plan.count(),
                            plan.note_count(),
                        ),
                        (
                            "Completed",
                            s.host.read.policy.completed,
                            s.policy.completed,
                            plan.completed_count(),
                            plan.completed_note_count(),
                        ),
                    ] {
                        if before != after {
                            list = list.child(message(if after.is_some() {
                                format!(
                                    "{kind} tasks · {tasks}\nLinked notes and results · {notes}"
                                )
                            } else {
                                format!("{kind} tasks will be kept indefinitely.")
                            }));
                        }
                    }
                    list = list.child(self.settings_hint(format!(
                        "Due for permanent deletion at the next cleanup: {}.",
                        plan.due()
                    )));
                    for name in &plan.due_titles {
                        list = list.child(message(name.clone()));
                    }
                }
                if changed || s.aging != s.host.read.aging {
                    let retention = preview
                        .clone()
                        .and_then(|plan| plan.confirmation(s.policy, id));
                    if !s.host.read.can_edit_policies
                        || (changed && retention.is_none())
                        || s.aging.revision != s.host.read.aging.revision
                        || s.policy.revision != s.host.read.policy.revision
                    {
                        return list.child(self.settings_hint("Settings changed. Go back and reset changes to review the current values."));
                    }
                    let command = LibraryWrite::Policies(
                        s.aging.save_offer(id()),
                        if changed { retention } else { None },
                    );
                    list = list.child(
                        button("Apply library policies", "Apply changes", move |s, _| {
                            s.write(command.clone())
                        })
                        .min_h(48.)
                        .center()
                        .radius(14.)
                        .fill(self.blue)
                        .disabled(s.busy)
                        .child(self.label(
                            "Apply changes",
                            16.,
                            650.,
                            Color::WHITE,
                        )),
                    );
                } else {
                    list = list.child(message("No changes".into()));
                }
            }
            _ => {}
        }
        list
    }
}
