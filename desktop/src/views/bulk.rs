use super::*;
use rune::{Mods, Tx};

pub(super) fn shortcuts(item: El, id: &str) -> El {
    [Mods::CMD, Mods::SHIFT, Mods::CMD | Mods::SHIFT]
        .into_iter()
        .fold(item, |item, mods| {
            let key = id.to_owned();
            item.on_press_with(mods, move |s: &mut Home, tx: &mut Tx| {
                s.pick(&key, mods, tx)
            })
        })
}

pub(super) fn selectable(item: El, id: &str, s: &Home, t: tok::Theme, accent: Color) -> El {
    let selected = s.selection.ids.contains(id);
    let target = id.to_owned();
    let item = shortcuts(item, id)
        .focusable(true)
        .a11y_selected(selected)
        .press(accent.alpha(0.12))
        .hover_motion(SELECTION, FEEDBACK)
        .press_motion(SELECTION, FEEDBACK)
        .focus_ring(1.5, -1., accent)
        .on_secondary_press(move |s: &mut Home, point, tx| {
            s.task_menu(target.clone(), point.x, point.y, tx)
        });
    if selected {
        let edge = el()
            .key(format!("selection-edge-{id}"))
            .absolute(0., 0.)
            .w(3.)
            .h_full()
            .py(14.)
            .child(el().grow(1.).w(3.).radius(1.5).fill(accent))
            .inert();
        let tint = if t.card == Color::WHITE { 0.13 } else { 0.065 };
        item.fill(t.card.mix(accent, tint))
            .hover(t.card.mix(accent, tint + 0.035))
            .child(appear(edge, Transition::opacity(), SELECTION))
    } else {
        item.fill(t.card).hover(t.hover)
    }
}

pub(super) fn inspector(s: &Home, t: tok::Theme, accent: Color, width: f32) -> El {
    let noun = if s.journal.browsing { "notes" } else { "tasks" };
    let heading = row()
        .h(56.)
        .center_y()
        .window_drag_only()
        .child(
            text(format!("{} {noun} selected", s.selection.ids.len()))
                .font(type_::TITLE)
                .color(t.text)
                .grow(1.),
        )
        .child(
            button(
                "close-selection",
                "Close",
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .px(4.)
            .on_press(Home::close),
        );
    let panel = col()
        .key("selection-details")
        .w(width)
        .h_full()
        .fill(t.bg)
        .border_sides(
            [0., 0., 0., if s.journal.browsing { 1. } else { 0. }],
            t.separator,
        )
        .px(16.)
        .gap(10.)
        .child(heading);
    let panel = if !s.journal.browsing && s.sort_view().is_some() {
        panel.child(
            text("Drag selected tasks together within a group.")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
    } else {
        panel
    };
    let actions = col()
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .fill(t.card)
        .radius(10.)
        .padding(6.)
        .gap(4.);
    let actions = actions_for_selection(actions, s, t, accent, true);
    panel.child(if s.pending { actions.inert() } else { actions })
}

pub(super) fn menu(menu: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    actions_for_selection(menu, s, t, accent, false)
}

fn actions_for_selection(mut menu: El, s: &Home, t: tok::Theme, accent: Color, panel: bool) -> El {
    let item = |key: &str, label: &str, color, icon: Option<&'static rune::Icon>| {
        let mut action = row()
            .key(if panel {
                format!("panel-{key}")
            } else {
                key.to_owned()
            })
            .role("button")
            .focusable(true)
            .label(label)
            .h(if panel { 38. } else { 32. })
            .px(9.)
            .radius(6.)
            .hover(t.hover)
            .center_y()
            .gap(10.);
        if panel && let Some(icon) = icon {
            action = action.child(icons::glyph(icon, color));
        }
        action.child(text(label.to_owned()).font(type_::BODY).color(color))
    };
    if !panel {
        menu =
            menu.child(item("select-all", "Select all", accent, None).on_press(Home::select_all));
        if s.selection.ids.is_empty() {
            return menu;
        }
        menu = menu
            .child(
                item("clear-selection", "Deselect all", t.text, None).on_press(|s: &mut Home| {
                    s.close();
                    s.controls.menu = None;
                }),
            )
            .child(el().h(1.).fill(t.separator));
    }
    for (key, label, format) in crate::copy::ACTIONS {
        if s.journal.browsing && format == gtd_core::copy::Format::WithNotes {
            continue;
        }
        menu = menu.child(
            item(key, label, t.text, None)
                .on_press(move |s: &mut Home, tx: &mut Tx| s.copy_selection(format, false, tx)),
        );
    }
    menu = menu.child(el().h(1.).fill(t.separator));
    if !s.journal.browsing {
        let offers = s.task_view().selection_offers(&s.selected_tasks());
        if offers.edit.is_some() {
            menu = menu
                .child(
                    item("bulk-assign", "Assign…", t.text, Some(&icons::ASSIGN))
                        .on_press(Home::assign_selection),
                )
                .child(
                    item("bulk-move", "Move to…", t.text, Some(&icons::FOLDER))
                        .on_press(Home::move_selection),
                );
        }
        let later = if offers
            .later
            .as_ref()
            .is_some_and(|offer| offer.returns_from_later())
        {
            "Return to All tasks"
        } else {
            "Maybe Later"
        };
        let has_actions = offers.make_next.is_some();
        for (offer, key, label, icon) in [
            (offers.restore, "bulk-restore", "Restore", &icons::RESTORE),
            (offers.later, "bulk-later", later, &icons::LATER),
            (
                offers.complete,
                "bulk-complete",
                "Complete",
                &icons::COMPLETE,
            ),
            (offers.drop_tasks, "bulk-drop", "Drop", &icons::DROPPED),
            (offers.make_next, "bulk-next", "Make Next", &icons::NEXT),
            (
                offers.remove_next,
                "bulk-remove-next",
                "Remove from Next",
                &icons::RESTORE,
            ),
        ] {
            if let Some(offer) = offer {
                menu = menu.child(
                    item(key, label, t.text, Some(icon))
                        .on_press(move |s: &mut Home| s.edit_selected(&offer)),
                );
            }
        }
        if has_actions {
            menu = menu.child(el().h(1.).fill(t.separator));
        }
    }
    menu.child(
        item(
            "bulk-delete",
            "Delete…",
            Color::srgb(0xd13239),
            Some(&icons::TRASH),
        )
        .on_press(Home::preview_selected),
    )
}
