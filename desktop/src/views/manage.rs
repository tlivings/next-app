use super::*;
use crate::manage::{Dialog, Target};

pub(super) fn popup(
    root: El,
    s: &Home,
    d: &Dialog,
    (width, height): (f32, f32),
    t: tok::Theme,
    accent: Color,
) -> El {
    let w = 384.;
    let recent = s
        .people
        .iter()
        .filter(|p| !p.agent || !d.target.people_only())
        .filter(|p| p.matches(d.input.text.trim()))
        .collect::<Vec<_>>();
    let h = match d.target {
        Target::Rename(..) | Target::Participant(_) => 180.,
        Target::Move(_) => 312.,
        _ => 228. + 32. * recent.len().min(3) as f32,
    }
    .min(height - 24.);
    let mut panel = col()
        .key("management")
        .absolute((width - w) / 2., (height - h) / 2.)
        .w(w)
        .h(h)
        .padding(18.)
        .gap(10.)
        .radius(14.)
        .fill(t.card)
        .border(1., t.separator)
        .shadow(8., 24., Color::BLACK.alpha(0.18))
        .child(text(&d.heading).font(type_::TITLE).truncate().color(t.text));
    let moving = matches!(d.target, Target::Move(_));
    let rename = matches!(d.target, Target::Rename(..) | Target::Participant(_));
    let mut choices = col()
        .min_h(0.)
        .grow(1.)
        .shrink()
        .scroll(ScrollSpec::default());
    if moving {
        let targets = std::iter::once(Location::Unfiled)
            .chain(
                s.org
                    .projects
                    .iter()
                    .map(|p| Location::Project(p.id.clone())),
            )
            .chain(s.org.areas.iter().map(|a| Location::Area(a.id.clone())));
        for (i, location) in targets.enumerate() {
            let name = s.org.path(&location);
            choices = choices.child(
                button(
                    &format!("destination-{i}"),
                    &name,
                    t.text,
                    Color::TRANSPARENT,
                )
                .on_press(move |s: &mut Home| s.move_to(location.clone())),
            );
        }
    } else {
        panel = panel.child(
            text_input(&d.input, type_::BODY)
                .single_line()
                .key("management-input")
                .label(&d.heading)
                .placeholder(
                    if rename {
                        "Name"
                    } else if d.target.people_only() {
                        "Person only"
                    } else {
                        "Name or agent"
                    },
                    t.text_secondary,
                )
                .px(10.)
                .pt(7.)
                .h(34.)
                .radius(7.)
                .color(t.text)
                .border(1., accent)
                .on_submit(|s: &mut Home, _| s.save_management(false))
                .on_edit(|s: &mut Home| &mut s.management.as_mut().unwrap().input),
        );
        if !rename {
            let label = match d.target {
                Target::Default(Location::Area(_), _) => "Clear area default",
                Target::Default(..) => "Use area default",
                _ => "Use project or area default",
            };
            choices = choices.child(
                button("inherit", label, accent, Color::TRANSPARENT)
                    .on_press(|s: &mut Home| s.save_management(true)),
            );
            if !matches!(d.target, Target::Default(Location::Area(_), _)) {
                choices = choices.child(
                    button("unassign", "Leave unassigned", t.text, Color::TRANSPARENT).on_press(
                        |s: &mut Home| {
                            s.management.as_mut().unwrap().input.clear();
                            s.save_management(false);
                        },
                    ),
                );
            }
            for (i, person) in recent.into_iter().enumerate() {
                let value = format!("@{}", person.handle);
                let p = person.clone();
                let label = if person.agent {
                    format!("{}  {value} · Agent", person.name)
                } else {
                    format!("{}  {value}", person.name)
                };
                choices = choices.child(
                    row()
                        .center_y()
                        .child(
                            button(&format!("recent-{i}"), &label, t.text, Color::TRANSPARENT)
                                .min_w(0.)
                                .shrink()
                                .on_press(move |s: &mut Home| {
                                    s.management.as_mut().unwrap().input =
                                        rune::TextEdit::new(&value);
                                    s.save_management(false);
                                }),
                        )
                        .child(el().grow(1.))
                        .child(
                            button(
                                &format!("rename-person-{i}"),
                                "Rename",
                                accent,
                                Color::TRANSPARENT,
                            )
                            .on_press(
                                move |s: &mut Home, tx: &mut rune::Tx| {
                                    s.rename_participant(p.clone(), tx)
                                },
                            ),
                        ),
                );
            }
        }
    }
    panel = panel.child(choices);
    if let Some(message) = d.error {
        panel = panel.child(
            text(message)
                .key("management-error")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    let mut footer = row().gap(8.).child(el().grow(1.)).child(
        button("cancel-management", "Cancel", t.text, Color::TRANSPARENT)
            .on_press(|s: &mut Home| s.management = None),
    );
    if !moving {
        footer = footer.child(
            button("save-management", "Save", Color::WHITE, accent)
                .on_press(|s: &mut Home| s.save_management(false)),
        );
    }
    let panel = panel.child(footer);
    el().w_full()
        .h_full()
        .child(root.inert())
        .child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .fill(Color::BLACK.alpha(0.18)),
        )
        .child(if s.pending { panel.inert() } else { panel })
}
