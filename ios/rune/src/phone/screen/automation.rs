use super::*;
use crate::phone::policies::Rule;

impl Style {
    pub(super) fn automation(&self, s: &Phone) -> El {
        let group = |title: &str, first, second| {
            col()
                .gap(8.)
                .child(self.label(title, 15., 610., self.t.text_secondary).pl(4.))
                .child(
                    col()
                        .px(14.)
                        .radius(18.)
                        .fill(self.t.card)
                        .child(self.automation_row(s, first))
                        .child(self.settings_rule())
                        .child(self.automation_row(s, second)),
                )
        };
        col()
            .gap(20.)
            .child(group("After inactivity", Rule::Next, Rule::Later))
            .child(group("Auto-delete", Rule::Completed, Rule::Dropped))
            .child(
                self.settings_hint(
                    "Auto-delete includes linked notes and results. Standalone notes are kept.",
                )
                .px(4.),
            )
    }

    fn automation_row(&self, s: &Phone, rule: Rule) -> El {
        let days = rule.days(s.aging, s.policy);
        let enabled = days.is_some();
        let (glyph, title, off, suffix) = match rule {
            Rule::Next => (&UP, "Remove from Next", "Stay in Next", "without a change"),
            Rule::Later => (
                &TRAY,
                "Move to Maybe later",
                "Keep in All tasks",
                "inactive · skips reminders",
            ),
            Rule::Completed => (
                &CHECK,
                "Completed tasks",
                "Keep indefinitely",
                "after completion",
            ),
            Rule::Dropped => (
                &CLOSE,
                "Dropped tasks",
                "Keep indefinitely",
                "after dropping",
            ),
        };
        let color = if enabled {
            self.blue
        } else {
            self.t.text_secondary
        };
        let name = rule.name();
        let details = col()
            .gap(3.)
            .grow(1.)
            .min_w(0.)
            .child(self.label(title, 17., 590., self.t.text).wrap());
        let details = if let Some(n) = days {
            let summary = format!("{n} {} {suffix}", if n == 1 { "day" } else { "days" });
            button(
                format!("edit-days-{name}"),
                &format!("Edit {name} interval, {summary}"),
                move |s, tx| {
                    s.editing_rule = Some(rule);
                    tx.focus_when_shown(format!("{name} in days"), false);
                },
            )
            .grow(1.)
            .min_w(0.)
            .child(details.child(self.label(summary, 14., 480., self.blue).wrap()))
        } else {
            details.child(self.label(off, 14., 450., self.t.text_secondary).wrap())
        };
        let toggle = button(name, name, move |s, tx| {
            tx.blur();
            tx.instant();
            s.editing_rule = None;
            rule.toggle(s);
        })
        .min_w(48.)
        .center()
        .a11y_selected(enabled)
        .disabled(s.busy)
        .child(self.toggle_thumb(enabled));
        let main = row()
            .min_h(76.)
            .py(8.)
            .gap(10.)
            .items_center()
            .child(
                el().size(34., 34.)
                    .radius(10.)
                    .center()
                    .fill(color.alpha(0.10))
                    .child(icon(glyph, 19.).color(color)),
            )
            .child(details)
            .child(toggle);
        let mut content = col().child(main);
        if enabled && s.editing_rule == Some(rule) {
            let key = format!("{name} in days");
            let step = |label, increase| {
                button(format!("{name}-{label}"), label, move |s, _| {
                    rule.step(s, increase)
                })
                .size(44., 44.)
                .center()
                .child(self.label(
                    if increase { "+" } else { "−" },
                    23.,
                    500.,
                    self.blue,
                ))
            };
            content = content.child(
                row()
                    .gap(6.)
                    .items_center()
                    .pb(10.)
                    .child(self.label("After", 15., 500., self.t.text_secondary))
                    .child(
                        text_input(
                            &s.policy_days[rule as usize],
                            TextStyle::new(17. * self.scale, 600.),
                        )
                        .key(key.clone())
                        .label(key)
                        .single_line()
                        .select_all_on_focus(true)
                        .min_h(44.)
                        .w(70.)
                        .px(9.)
                        .py(10.)
                        .radius(10.)
                        .fill(self.t.bg)
                        .color(self.t.text)
                        .on_edit(move |s: &mut Phone| &mut s.policy_days[rule as usize])
                        .on_input_change(move |s: &mut Phone, _| rule.edit(s))
                        .on_submit(|_: &mut Phone, tx| tx.blur()),
                    )
                    .child(self.label("days", 15., 500., self.t.text_secondary))
                    .child(space())
                    .child(
                        row()
                            .items_center()
                            .radius(10.)
                            .fill(self.t.bg)
                            .child(step("Decrease days", false))
                            .child(el().w(1.).h(18.).fill(self.t.separator))
                            .child(step("Increase days", true)),
                    ),
            );
            if rule.parsed(s).is_none() {
                content = content.child(
                    self.settings_hint("Enter a whole number of days greater than zero.")
                        .pb(8.),
                );
            }
        }
        content
    }

    pub(super) fn automation_footer(&self, s: &Phone) -> El {
        let valid = Rule::ALL
            .iter()
            .all(|rule| rule.days(s.aging, s.policy).is_none() || rule.parsed(s).is_some());
        if valid && s.aging == s.host.read.aging && s.policy == s.host.read.policy {
            return el();
        }
        let can_review = valid && !s.busy && s.host.read.can_edit_policies;
        row()
            .gap(12.)
            .items_center()
            .py(4.)
            .child(
                self.action("Reset changes", |s, tx| {
                    tx.blur();
                    s.load_policies();
                })
                .disabled(s.busy),
            )
            .child(
                button("Preview changes", "Preview changes", |s, tx| {
                    tx.blur();
                    tx.instant();
                    if s.policy == s.host.read.policy {
                        s.sheet = Some(Sheet::Preview(None));
                    } else {
                        s.busy = true;
                        s.send(Request::Preview(s.policy));
                    }
                })
                .grow(1.)
                .min_h(48.)
                .center()
                .radius(14.)
                .disabled(!can_review)
                .fill(if can_review {
                    self.blue
                } else {
                    self.t.control_off
                })
                .child(self.label("Review changes", 16., 650., Color::WHITE)),
            )
    }
}
