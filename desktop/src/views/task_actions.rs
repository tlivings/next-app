use super::*;
use crate::task_actions::TaskAction;

const MENU_WIDTH: f32 = 224.;

fn menu(card: El, task: &gtd_core::Task, s: &Home, t: tok::Theme) -> El {
    let item = |key: &str, label: &str, color| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .h(30.)
            .px(9.)
            .center_y()
            .radius(5.)
            .hover(t.hover)
            .press(t.text.alpha(0.12))
            .hover_motion(SELECTION, FEEDBACK)
            .child(text(label.to_owned()).font(type_::BODY).color(color))
    };
    let submit = |edit: Edit| {
        let id = task.id.clone();
        move |s: &mut Home| {
            s.dismiss_task_action();
            s.submit(id.clone(), edit.clone());
        }
    };
    let separator = || el().h(1.).fill(t.separator);
    let mut menu = card.key("task-menu").w(MENU_WIDTH).padding(6.).gap(2.);
    for (key, label, format) in crate::copy::ACTIONS {
        menu =
            menu.child(item(key, label, t.text).on_press(
                move |s: &mut Home, tx: &mut rune::Tx| s.copy_selection(format, false, tx),
            ));
    }
    menu = menu.child(separator());
    let offers = s.task_view().projection(task).offers;
    if let Some(offer) = offers.settle {
        let settle = |make_next| submit(offer.edit(make_next));
        let id = task.id.clone();
        menu = menu
            .child(item("dismiss-reminder", "Dismiss reminder", t.text).on_press(settle(false)))
            .child(item("remind-later", "Remind later…", t.text).on_press(
                move |s: &mut Home, tx: &mut rune::Tx| {
                    s.dismiss_task_action();
                    s.select(id.clone(), tx);
                    s.remind_later();
                },
            ));
        if !task.next {
            menu =
                menu.child(item("reminder-make-next", "Make Next", t.text).on_press(settle(true)));
        }
        menu = menu.child(separator());
    }
    if let Some(saved) = offers.restore {
        menu = menu
            .child(item("restore-task", "Restore", t.text).on_press(submit(saved.edit())))
            .child(separator());
    } else if let (Some(later), Some(drop_task)) = (offers.toggle_later, offers.drop_task) {
        menu = menu.child(item("rename-task", "Rename", t.text).on_press(Home::rename_from_menu));
        let key = task.id.clone();
        menu = menu.child(
            item("convert-note", "Convert to Note", t.text)
                .help("Keep the title and notes. Remove the task and cancel its reminder.")
                .on_press(move |s: &mut Home| {
                    if let Some(task) = s.task_by_id(&key) {
                        s.convert(gtd_core::Conversion::note(
                            crate::id(),
                            task,
                            &s.journal.records,
                        ));
                    }
                }),
        );
        let label = if task.maybe_later {
            "Restore"
        } else if task.reminder_ms.is_some() {
            "Maybe Later (clears reminder)"
        } else {
            "Move to Maybe Later"
        };
        menu = menu
            .child(
                item("maybe-later", label, t.text)
                    .help(if task.maybe_later {
                        "Return to All tasks"
                    } else {
                        "Shelving removes this task from Next and clears its reminder."
                    })
                    .on_press(submit(later.edit())),
            )
            .child(
                item("drop-task", "Drop task", t.text)
                    .help("Move to Dropped and pause reminders. Cleanup follows Library settings.")
                    .on_press(submit(drop_task.edit())),
            )
            .child(separator());
    }
    menu.child(item("delete-task", "Delete…", Color::srgb(0xd13239)).on_press(Home::preview_delete))
}

pub(super) fn popup(
    root: El,
    action: &TaskAction,
    s: &Home,
    (width, height): (f32, f32),
    t: tok::Theme,
) -> El {
    let danger = Color::srgb(0xd13239);
    let mut backdrop = el()
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .key("dismiss-task-action")
        .on_press(Home::dismiss_task_action);
    let card = col()
        .fill(t.card)
        .radius(10.)
        .border(1., t.separator)
        .shadow(5., 18., Color::BLACK.alpha(0.18));
    let popup = match action {
        TaskAction::Menu { id, point } => {
            let Some(task) = s.action_target(id) else {
                return root;
            };
            let menu = menu(card, task, s, t)
                .max_h(height - 64.)
                .scroll(ScrollSpec::default());
            match point {
                Some((x, y)) => {
                    menu.absolute(x.min(width - MENU_WIDTH - 6.), y.min(height - 390.).max(0.))
                }
                None => menu.anchored_fit("task-actions", rune::Side::Bottom, rune::Align::End, 5.),
            }
        }
        TaskAction::Confirm { .. } | TaskAction::BulkDelete(_) => {
            backdrop = backdrop.fill(Color::BLACK.alpha(0.16));
            let (heading, scope) = deletion_summary(action);
            card.key("delete-confirmation")
                .w(400.)
                .absolute((width - 400.) / 2., (height - 190.) / 2.)
                .padding(20.)
                .gap(14.)
                .child(text(heading).font(type_::TITLE).color(t.text).truncate())
                .child(
                    text(format!("{scope} This can’t be undone."))
                        .font(type_::BODY)
                        .color(t.text)
                        .w_full()
                        .wrap_anywhere(),
                )
                .child(
                    row()
                        .gap(8.)
                        .justify_end()
                        .child(
                            button("cancel-delete", "Cancel", t.text, Color::TRANSPARENT)
                                .on_press(Home::dismiss_task_action),
                        )
                        .child(
                            button(
                                "confirm-delete",
                                if s.pending {
                                    "Deleting…"
                                } else {
                                    "Delete permanently"
                                },
                                Color::WHITE,
                                danger,
                            )
                            .on_press(Home::confirm_delete),
                        ),
                )
        }
    };
    root.child(backdrop).child(popup)
}

pub(super) fn trash(key: &str, label: &str, t: tok::Theme) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .center()
        .size(30., 32.)
        .radius(6.)
        .hover(t.hover)
        .child(icons::glyph(&icons::TRASH, t.text_secondary))
}

fn deletion_summary(action: &TaskAction) -> (String, String) {
    use gtd_core::Deletion;
    match action {
        TaskAction::Menu { .. } => unreachable!(),
        TaskAction::Confirm { title, command } => {
            let scope=match command{
                Deletion::Note{..}=>"This note, its corrections and any unsaved edits will be permanently deleted. Tasks are kept.".into(),
                Deletion::Task(task)=>task_scope(task.notes.len()),
            };
            (format!("Delete “{title}”?"), scope)
        }
        TaskAction::BulkDelete(items) => {
            let count = items.len();
            if matches!(items.first(), Some(Deletion::Note { .. })) {
                let label = if count == 1 { "note" } else { "notes" };
                return (
                    format!("Delete {count} {label}?"),
                    "Corrections will also be deleted. Tasks are kept.".into(),
                );
            }
            let linked = items
                .iter()
                .map(|item| match item {
                    Deletion::Task(task) => task.notes.len(),
                    _ => 0,
                })
                .sum();
            let label = if count == 1 { "task" } else { "tasks" };
            (format!("Delete {count} {label}?"), task_scope(linked))
        }
    }
}

fn task_scope(linked: usize) -> String {
    match linked {
        0 => "No linked notes will be deleted.".into(),
        1 => "One linked note will also be deleted.".into(),
        n => format!("{n} linked notes will also be deleted."),
    }
}
