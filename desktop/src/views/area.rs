use super::*;
use crate::area::{Action, AreaDialog};
use gtd_core::AreaEdit;
use rune::Tx;

pub(super) fn selector(s: &Home, t: tok::Theme, accent: Color) -> El {
    if s.org.areas.is_empty() {
        return button("new-area", "+ New area", t.text_secondary, t.card)
            .on_press(|s: &mut Home, tx: &mut Tx| s.new_place(false, tx));
    }
    let name = s
        .org
        .areas
        .iter()
        .find(|a| Some(&a.id) == s.org.focus.as_ref())
        .map_or("Everything", |a| a.name.as_str());
    row()
        .key("area-selector")
        .role("button")
        .label(format!("Area, {name}"))
        .help("Focus on one area across views. Choose Everything to see the whole library.")
        .focusable(true)
        .center_y()
        .gap(9.)
        .px(10.)
        .h(35.)
        .radius(7.)
        .fill(t.card)
        .border(1., t.separator)
        .hover(accent.alpha(0.1))
        .child(icons::glyph(&icons::GRID, t.text))
        .child(
            text(name)
                .font(type_::TITLE)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .color(t.text),
        )
        .child(icons::glyph(&icons::SELECT, t.text_secondary))
        .on_press(choose)
}

pub(super) fn choose(s: &mut Home, tx: &mut Tx) {
    if !s.editing() && !s.pending {
        tx.blur();
        s.org.choosing_area = true;
    }
}

pub(super) fn choices(
    mut root: El,
    s: &Home,
    t: tok::Theme,
    accent: Color,
    (width, height): (f32, f32),
) -> El {
    let dragging = s.lift.is_some();
    let mut choices = col()
        .gap(2.)
        .padding(6.)
        .radius(10.)
        .w(218.)
        .fill(t.card)
        .border(1., t.separator)
        .shadow(4., 16., Color::BLACK.alpha(0.2));
    let first = if dragging {
        "Remove area"
    } else {
        "Everything"
    };
    let mut list = col().max_h(height - 168.).scroll(ScrollSpec::default());
    for (area, name) in std::iter::once((None, first)).chain(
        s.org
            .areas
            .iter()
            .map(|a| (Some(a.id.clone()), a.name.as_str())),
    ) {
        let key = area
            .as_ref()
            .map_or_else(|| "everything".into(), |id| format!("place-{id}"));
        let zone = reorder::Zone::Area(area.clone());
        let over = s.lift.as_ref().and_then(|l| l.target.as_ref()) == Some(&zone);
        let selected = !dragging && area == s.org.focus;
        let fg = if over { Color::WHITE } else { t.text };
        let mut tab = row()
            .key(key)
            .data(zone)
            .role("button")
            .label(name)
            .focusable(true)
            .center_y()
            .gap(6.)
            .h(32.)
            .px(8.)
            .radius(6.)
            .fill(if over { accent } else { Color::TRANSPARENT })
            .hover(accent.alpha(0.1))
            .child(text(if selected { "✓" } else { "" }).w(16.).color(accent))
            .child(
                text(name)
                    .font(type_::BODY)
                    .color(fg)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            );
        if !dragging && let Some(id) = area.clone() {
            let secondary = id.clone();
            tab = tab
                .on_secondary_press(move |s: &mut Home, _, tx| s.area_menu(&secondary, tx))
                .child(
                    button(
                        &format!("area-menu-{id}"),
                        "•••",
                        t.text_secondary,
                        Color::TRANSPARENT,
                    )
                    .px(4.)
                    .h(26.)
                    .label(format!("Manage {name}"))
                    .on_press(move |s: &mut Home, tx: &mut Tx| s.area_menu(&id, tx)),
                );
        }
        list = list.child(tab.on_press(move |s: &mut Home, tx: &mut Tx| {
            tx.instant();
            s.org.choosing_area = false;
            s.focus_area(area.clone())
        }));
    }
    choices = choices.child(list);
    if !dragging {
        root = root.child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .key("dismiss-areas")
                .on_press(|s: &mut Home| s.org.choosing_area = false),
        );
        choices = choices.child(el().h(1.).fill(t.separator)).child(
            button("new-area", "+ New area", accent, Color::TRANSPARENT).on_press(
                |s: &mut Home, tx: &mut Tx| {
                    s.org.choosing_area = false;
                    s.new_place(false, tx)
                },
            ),
        );
    }
    let left = if s.lift.as_ref().is_some_and(|l| l.project) {
        sidebar_width(s, width)
    } else {
        10.
    };
    root.child(choices.key("area-choices").absolute(left, 96.))
}

fn menu(t: tok::Theme, danger: Color) -> El {
    col()
        .key("area-actions")
        .w(166.)
        .padding(6.)
        .gap(2.)
        .fill(t.card)
        .radius(10.)
        .border(1., t.text.alpha(0.1))
        .shadow(5., 18., Color::BLACK.alpha(0.18))
        .anchored_fit("area-selector", rune::Side::Bottom, rune::Align::Center, 5.)
        .child(
            button(
                "assign-area",
                "Default assignee…",
                t.text,
                Color::TRANSPARENT,
            )
            .on_press(Home::assign_area),
        )
        .child(
            button("rename-area", "Rename Area", t.text, Color::TRANSPARENT)
                .on_press(Home::rename_area),
        )
        .child(
            button("delete-area", "Delete Area…", danger, Color::TRANSPARENT)
                .on_press(Home::preview_delete_area),
        )
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

pub(super) fn editor(field: &rune::TextEdit, pending: bool, t: tok::Theme, accent: Color) -> El {
    let mut tab = row()
        .key("editing-area")
        .h(30.)
        .w(210.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(7.)
        .fill(t.card)
        .border(1.5, accent);
    if pending {
        return tab.child(
            text(field.text.clone())
                .truncate()
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    tab = tab.child(
        text_input(field, type_::LABEL.lh(26.))
            .key("area-name")
            .label("Area name")
            .single_line()
            .grow(1.)
            .min_w(0.)
            .h(26.)
            .color(t.text)
            .on_edit(|s: &mut Home| {
                let dialog = s.org.dialog.as_mut().unwrap();
                let Action::Rename(name) = &mut dialog.action else {
                    unreachable!()
                };
                name
            })
            .on_input_change(|s: &mut Home, _| s.org.dialog.as_mut().unwrap().error = None),
    );
    tab.child(
        button("save-area-name", "✓", accent, Color::TRANSPARENT)
            .label("Save area name")
            .h(22.)
            .w(22.)
            .px(0.)
            .on_press(Home::save_area),
    )
}

pub(super) fn popup(
    root: El,
    dialog: &AreaDialog,
    pending: bool,
    (width, height): (f32, f32),
    t: tok::Theme,
) -> El {
    let danger = Color::srgb(0xd13239);
    let backdrop = el()
        .absolute(0., 26.)
        .w_full()
        .h(height - 26.)
        .key("dismiss-area")
        .on_press(Home::dismiss_area);
    if matches!(dialog.action, Action::Menu) {
        return root.child(backdrop).child(menu(t, danger));
    }
    if let Action::Rename(field) = &dialog.action {
        let root = root.child(backdrop).child(
            editor(field, pending, t, Color::srgb(0x096edb)).anchored_fit(
                "area-selector",
                rune::Side::Bottom,
                rune::Align::Center,
                6.,
            ),
        );
        return match dialog.error {
            None => root,
            Some(message) => root.child(
                row()
                    .key("area-error")
                    .padding(10.)
                    .radius(7.)
                    .fill(t.card)
                    .shadow(4., 12., Color::BLACK.alpha(0.12))
                    .anchored_fit("editing-area", rune::Side::Bottom, rune::Align::Center, 5.)
                    .child(text(message).font(type_::LABEL).color(danger)),
            ),
        };
    }
    let Action::Delete(AreaEdit::Delete { projects, tasks }) = &dialog.action else {
        unreachable!()
    };
    let impact = format!(
        "{} and {} will lose their area association. All projects, tasks and notes will be kept.",
        count(projects.len(), "project"),
        count(tasks.len(), "task")
    );
    let mut form = col()
        .key("area-dialog")
        .w(400.)
        .padding(20.)
        .gap(14.)
        .fill(t.card)
        .radius(12.)
        .shadow(6., 22., Color::BLACK.alpha(0.2))
        .child(
            text(format!("Delete “{}”?", dialog.name))
                .truncate()
                .font(type_::TITLE)
                .color(t.text),
        )
        .child(
            text(impact)
                .w_full()
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    if let Some(error) = dialog.error {
        form = form.child(text(error).font(type_::BODY).color(danger));
    }
    form = form.child(
        row()
            .center_y()
            .gap(8.)
            .child(el().grow(1.))
            .child(
                button(
                    "cancel-area",
                    "Cancel",
                    t.text_secondary,
                    Color::TRANSPARENT,
                )
                .on_press(Home::dismiss_area),
            )
            .child(
                button(
                    "confirm-area",
                    if pending { "Saving…" } else { "Delete Area" },
                    Color::WHITE,
                    danger,
                )
                .on_press(Home::save_area),
            ),
    );
    root.child(
        el().absolute(0., 0.)
            .w_full()
            .h_full()
            .fill(Color::BLACK.alpha(0.16)),
    )
    .child(backdrop)
    .child(form.absolute((width - 400.) / 2., (height - 180.) / 2.))
}
