use super::*;
use crate::sync::{Badge, Connection, Health};
use crate::{
    Preferences,
    preferences::{Rule, Scope},
};
use gtd_core::InactivityPolicy;

const DEVICE_CARD_INSET: f32 = 14.;

fn dot(connection: Connection, t: tok::Theme) -> El {
    let color = match connection {
        Connection::Connecting => t.text_secondary,
        Connection::Connected => Color::srgb(0x299866),
        Connection::Offline => Color::srgb(0xd58b21),
        Connection::Stopped => Color::srgb(0xd34d48),
    };
    el().size(7., 7.).radius(4.).fill(color)
}

fn main_device(h: &Health, t: tok::Theme) -> El {
    let name = if h.main == h.address.ip().to_string() {
        h.address.to_string()
    } else {
        format!("{} · {}", h.main, h.address)
    };
    col()
        .gap(7.)
        .key("main-device")
        .child(
            text(format!("Main device · {name}"))
                .font(rune::TextStyle::new(14., 600.))
                .color(t.text)
                .wrap_anywhere(),
        )
        .child(
            row()
                .center_y()
                .gap(7.)
                .child(dot(h.connection, t))
                .child(text(h.connection.label()).font(type_::LABEL).color(t.text)),
        )
        .child(
            super::pairing::caption(
                &format!(
                    "Last completed sync pass · {}",
                    h.last.as_deref().unwrap_or("None recorded")
                ),
                t,
            )
            .key("last-sync"),
        )
}

fn badge_label(badge: Badge) -> &'static str {
    match badge {
        Badge::Syncing => "Syncing",
        Badge::Synced => "Synced",
        Badge::NotSynced => "Not synced",
        Badge::Failed => "Sync failed",
    }
}

fn sync_icon(badge: Badge, accent: Color, dark: bool) -> El {
    use icons::glyph;
    match badge {
        Badge::Syncing => glyph(&icons::SYNC, accent)
            .key("syncing")
            .looping(rune::LoopSpec::rotation(2.0)),
        Badge::Synced => glyph(
            &icons::COMPLETE,
            Color::srgb(if dark { 0x51c997 } else { 0x18764e }),
        )
        .key("synced"),
        Badge::NotSynced => glyph(
            &icons::SYNC_WAIT,
            Color::srgb(if dark { 0xefb651 } else { 0xa36306 }),
        )
        .key("not-synced"),
        Badge::Failed => glyph(
            &icons::SYNC_ERROR,
            Color::srgb(if dark { 0xff7377 } else { 0xc03236 }),
        )
        .key("sync-failed"),
    }
}

fn visible_badge(s: &Home, cx: &Cx<Home>, h: &Health) -> Badge {
    const BACKGROUND_DELAY_MS: i64 = 150;
    let Some(started) = s.connection.started else {
        return h.badge;
    };
    let due = started + BACKGROUND_DELAY_MS;
    if h.connection == Connection::Connected && cx.unix_ms() < due {
        cx.wake_at_unix(due);
        return h.badge;
    }
    Badge::Syncing
}

pub(super) fn footer(s: &Home, cx: &Cx<Home>, t: tok::Theme, accent: Color, wide: bool) -> El {
    let footer = row().center_y().gap(4.).child(link(t, accent).grow(1.));
    let Some(h) = &s.connection.health else {
        return footer;
    };
    let stopped = h.connection == Connection::Stopped;
    if !stopped && s.replica().is_none() {
        return footer;
    }
    let badge = visible_badge(s, cx, h);
    let dot_color = if h.connection == Connection::Connected {
        Color::srgb(0x299866)
    } else {
        t.text_secondary
    };
    let mut indicator = row().center_y().gap(5.).child(
        el().size(7., 7.)
            .radius(4.)
            .fill(dot_color)
            .key("sync-indicator"),
    );
    if wide {
        indicator = indicator.child(
            text(h.main.clone())
                .max_w(54.)
                .truncate()
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    let label = format!(
        "{} · {} · {}",
        h.main,
        h.connection.label(),
        badge_label(badge)
    );
    let control = row()
        .h(34.)
        .px(7.)
        .center()
        .radius(7.)
        .child(indicator.child(sync_icon(
            badge,
            accent,
            crate::appearance::dark(s.appearance, cx.system_dark()),
        )));
    if stopped {
        return footer.child(control.key("sync-stopped").label(label));
    }
    footer.child(
        control
            .key("sync-now")
            .role("button")
            .label(format!("Sync now · {label}"))
            .focusable(true)
            .hover(accent.alpha(0.09))
            .on_press(Home::sync_now),
    )
}

fn link(t: tok::Theme, accent: Color) -> El {
    row()
        .key("settings")
        .role("button")
        .label("Settings")
        .focusable(true)
        .h(34.)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(7.)
        .hover(accent.alpha(0.09))
        .on_press(Home::open_preferences)
        .child(icons::glyph(&icons::SETTINGS, accent))
        .child(
            text("Settings")
                .font(rune::TextStyle::new(14., 400.))
                .color(t.text),
        )
}

pub(crate) fn page(state: &Preferences, cx: &mut Cx<Preferences>) -> El {
    let scope = state.scope;
    let dark = crate::appearance::dark(state.appearance.mode, cx.system_dark());
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    let compact = cx.window_size().0 < 460.;
    let inset = if compact { 14. } else { 22. };
    let selection = if dark { t.text.alpha(0.18) } else { t.card };
    let mut tabs = row()
        .padding(3.)
        .gap(2.)
        .radius(9.)
        .fill(t.text.alpha(0.075));
    for (target, key, label) in [
        (Scope::Device, "settings-device", "This device"),
        (Scope::Library, "settings-library", "Library"),
        (Scope::Agents, "settings-agents", "Agents"),
        (Scope::Sync, "settings-sync", "Sync"),
    ] {
        let selected = scope == target;
        let tab = button(
            key,
            label,
            if selected { t.text } else { t.text_secondary },
            if selected {
                selection
            } else {
                Color::TRANSPARENT
            },
        )
        .h(28.)
        .w(if matches!(target, Scope::Sync | Scope::Agents) {
            58.
        } else if compact {
            82.
        } else {
            94.
        })
        .px(3.)
        .radius(6.)
        .a11y_selected(selected)
        .focus_ring(1.5, 0., accent)
        .on_press(move |s: &mut Preferences| s.select(target));
        tabs = tabs.child(if selected {
            tab.shadow(1., 3., Color::BLACK.alpha(0.1))
        } else {
            tab
        });
    }
    let header = row()
        .px(inset)
        .key("settings-header")
        .pt(20.)
        .h(82.)
        .center_y()
        .window_drag_only()
        .child(
            text(if compact { "" } else { "Settings" })
                .font(rune::TextStyle::new(20., 650.))
                .grow(1.)
                .color(t.text),
        )
        .child(tabs);
    let mut body = col()
        .px(inset)
        .pb(16.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .scroll(ScrollSpec::default());
    if scope == Scope::Agents {
        body = body
            .key("agent-options")
            .child(super::onboarding::page(state, t, accent));
    } else if scope == Scope::Sync {
        body = body
            .key("sync-options")
            .child(super::pairing::page(state, t, accent));
    } else if scope == Scope::Library {
        body = body.key("library-options");
        if let Some(plan) = state.preview() {
            body = body.child(retention(state, plan, t));
        } else {
            body = body
                .child(section("Task automation", t))
                .child(task_settings(state, t, accent, compact));
        }
    } else {
        body = body
            .key("device-options")
            .gap(14.)
            .child(identity(state, t, accent))
            .child(alerts(state, t, accent));
        if !matches!(state.replica_status, Ok(None)) {
            body = body.child(replica_status(state, t, accent));
        }
        body = body
            .child(appearance(state, t, accent, selection))
            .child(quick_entry(&state.hotkey, t, accent));
        body = body.child(agents(state, t, accent, compact));
    }
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(header)
        .child(body)
        .child(actions(state, t, accent, inset))
}

fn appearance(state: &Preferences, t: tok::Theme, accent: Color, selection: Color) -> El {
    use rune::ColorScheme::{Dark, Light, System};
    let mut choices = row()
        .padding(3.)
        .gap(2.)
        .radius(9.)
        .fill(t.text.alpha(0.075));
    for (mode, key, label) in [
        (System, "appearance-system", "System"),
        (Light, "appearance-light", "Light"),
        (Dark, "appearance-dark", "Dark"),
    ] {
        let selected = state.appearance.mode == mode;
        choices = choices.child(
            button(
                key,
                label,
                if selected { t.text } else { t.text_secondary },
                if selected {
                    selection
                } else {
                    Color::TRANSPARENT
                },
            )
            .h(28.)
            .grow(1.)
            .radius(6.)
            .a11y_selected(selected)
            .focus_ring(1.5, 0., accent)
            .on_press(move |s: &mut Preferences| s.appearance.select(mode)),
        );
    }
    let mut card = col()
        .padding(DEVICE_CARD_INSET)
        .radius(10.)
        .fill(t.card)
        .child(section("Appearance", t))
        .child(choices);
    if state.appearance.failed {
        card = card.child(text("Couldn’t save appearance on this Mac.").color(t.text));
    }
    card
}

fn identity(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let field = row()
        .center_y()
        .w(184.)
        .min_w(0.)
        .shrink()
        .h(30.)
        .px(9.)
        .gap(2.)
        .radius(6.)
        .fill(t.bg)
        .child(text("@").font(type_::BODY).color(t.text_secondary))
        .child(
            text_input(&s.alert_handle, rune::TextStyle::new(14., 400.).lh(28.))
                .key("alert-handle")
                .label("Mention handle")
                .placeholder("handle", t.text_secondary)
                .single_line()
                .min_w(0.)
                .grow(1.)
                .color(t.text)
                .focus_ring(1., 1., accent)
                .on_edit(|s: &mut Preferences| &mut s.alert_handle)
                .on_submit(|_: &mut Preferences, tx| tx.blur())
                .on_focus_change(|s: &mut Preferences, focused, _| {
                    if !focused {
                        let enable = std::mem::take(&mut s.enable_mentions);
                        s.save_alerts(if enable && !s.alert_handle.text.trim().is_empty() {
                            gtd_core::alerts::MENTION
                        } else {
                            0
                        });
                    }
                }),
        );
    col()
        .key("identity-settings")
        .padding(DEVICE_CARD_INSET)
        .radius(10.)
        .fill(t.card)
        .child(section("Identity", t))
        .child(
            row()
                .center_y()
                .gap(12.)
                .child(
                    text("Mention handle")
                        .font(type_::BODY)
                        .color(t.text)
                        .grow(1.),
                )
                .child(field),
        )
}

fn alerts(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let mut card = col()
        .key("notification-settings")
        .padding(DEVICE_CARD_INSET)
        .radius(10.)
        .fill(t.card)
        .child(section("Notifications", t));
    for (bit, label) in gtd_core::alerts::CATEGORIES {
        let on = s.alerts.mask & bit != 0;
        let line = row()
            .key(format!("alerts-{bit}"))
            .role("switch")
            .checked(on)
            .label(label)
            .focusable(true)
            .center_y()
            .min_h(36.)
            .radius(5.)
            .focus_ring(1.5, 0., accent)
            .child(text(label).font(type_::BODY).color(t.text).grow(1.))
            .child(picker::switch(on, t, accent))
            .on_press(move |s: &mut Preferences, tx: &mut rune::Tx| {
                if bit == gtd_core::alerts::MENTION && !on && s.alert_handle.text.trim().is_empty()
                {
                    s.enable_mentions = true;
                    tx.focus_when_shown("alert-handle", false);
                } else {
                    s.save_alerts(bit);
                }
            });
        card = card.child(line);
        if bit != gtd_core::alerts::REMINDER {
            card = card.child(el().h(1.).fill(t.text_secondary.alpha(0.12)));
        }
    }
    let hint = match s.notification_permission {
        rune_notify::Permission::Denied => "Allow Next in System Settings → Notifications.",
        _ => "Keep Next running to receive alerts on this Mac.",
    };
    card.child(
        text(s.alert_status.unwrap_or(hint))
            .pt(6.)
            .font(rune::TextStyle::new(12., 400.))
            .color(t.text_secondary)
            .wrap_anywhere(),
    )
}

fn section(label: &str, t: tok::Theme) -> El {
    text(label)
        .font(rune::TextStyle::new(14., 600.))
        .color(t.text)
        .pb(8.)
}

fn quick_entry(hotkey: &crate::hotkey::Hotkey, t: tok::Theme, accent: Color) -> El {
    let mut card = col()
        .key("quick-entry-settings")
        .gap(8.)
        .padding(DEVICE_CARD_INSET)
        .radius(10.)
        .fill(t.card)
        .child(section("Quick entry", t));
    let mut controls = row()
        .center_y()
        .gap(8.)
        .child(
            text(hotkey.shortcut.menu_display())
                .font(type_::BODY)
                .grow(1.)
                .color(t.text),
        )
        .child(
            button(
                "record-shortcut",
                if hotkey.recording {
                    "Cancel"
                } else {
                    "Record shortcut"
                },
                accent,
                accent.alpha(0.08),
            )
            .on_press(|s: &mut Preferences| {
                let hotkey = &mut s.hotkey;
                hotkey.recording = !hotkey.recording;
            }),
        );
    if hotkey.recording {
        card = card.child(
            text("Press a shortcut, or Esc to cancel.")
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    } else {
        controls = controls.child(
            button("reset-shortcut", "Reset", accent, accent.alpha(0.08))
                .on_press(|s: &mut Preferences| s.hotkey.reset()),
        );
    }
    card = card.child(controls);
    if let Some(error) = hotkey.error {
        card = card.child(text(error).font(type_::BODY).color(t.text_secondary));
    }
    card
}

fn actions(s: &Preferences, t: tok::Theme, accent: Color, inset: f32) -> El {
    let mut bar = row()
        .key("inactivity-actions")
        .px(inset)
        .min_h(58.)
        .center_y()
        .gap(8.)
        .border_sides([1., 0., 0., 0.], t.separator);
    if s.scope != Scope::Library && s.dirty() {
        return bar
            .child(
                text("Unsaved library changes")
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .grow(1.)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(
                button(
                    "review-library",
                    "Review changes",
                    accent,
                    Color::TRANSPARENT,
                )
                .on_press(|s: &mut Preferences| s.select(Scope::Library)),
            );
    }
    if s.preview().is_some() {
        let deleting = enables_deletion(s);
        return bar
            .child(
                button(
                    "retention-confirm",
                    if deleting {
                        "Enable auto-delete"
                    } else {
                        "Keep indefinitely"
                    },
                    Color::WHITE,
                    if deleting {
                        Color::srgb(0xc33730)
                    } else {
                        accent
                    },
                )
                .on_press(Preferences::save),
            )
            .child(el().grow(1.))
            .child(
                button("retention-cancel", "Back", t.text, t.text.alpha(0.06))
                    .w(72.)
                    .on_press(Preferences::invalidate_preview),
            );
    }
    let dirty = s.dirty() && !s.pending;
    let label = if s.scope == Scope::Sync {
        &s.sync.message
    } else {
        s.status
            .unwrap_or(if dirty { "Unsaved changes" } else { "" })
    };
    bar = bar.child(
        text(label)
            .font(type_::LABEL)
            .color(t.text_secondary)
            .min_w(0.)
            .grow(1.)
            .wrap_anywhere(),
    );
    if dirty && s.scope == Scope::Library {
        bar = bar.child(
            button(
                "inactivity-reset",
                "Reset",
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .on_press(Preferences::reset),
        );
    }
    bar = bar.child(
        button(
            "settings-done",
            if dirty { "Cancel" } else { "Done" },
            t.text,
            t.text.alpha(0.065),
        )
        .on_press(|s: &mut Preferences, tx: &mut rune::Tx| {
            s.reset();
            tx.close_window();
        }),
    );
    if dirty && s.scope == Scope::Library {
        bar = bar.child(
            button("inactivity-save", "Save", Color::WHITE, accent)
                .w(72.)
                .on_press(Preferences::save),
        );
    }
    bar
}

fn task_settings(s: &Preferences, t: tok::Theme, accent: Color, compact: bool) -> El {
    let mut card = col().key("inactivity").radius(12.).px(14.).fill(t.card);
    if s.saved.is_none() {
        return if s.pending {
            card
        } else {
            card.child(
                button("inactivity-retry", "Retry", accent, accent.alpha(0.1))
                    .on_press(|s: &mut Preferences| s.select(Scope::Library)),
            )
        };
    }
    for (i, rule) in [Rule::Next, Rule::Later, Rule::Retention, Rule::Completed]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            card = card.child(el().h(1.).fill(t.separator));
        }
        card = card.child(interval(s, rule, t, accent, compact));
    }
    card
}

const DEFAULT_RETENTION: gtd_core::RetentionPolicy = gtd_core::RetentionPolicy {
    revision: 0,
    dropped: Some(gtd_core::RetentionPolicy::SUGGESTED_DROPPED_DAYS),
    completed: Some(gtd_core::RetentionPolicy::SUGGESTED_COMPLETED_DAYS),
};

fn day_count(n: u32) -> String {
    let unit = if n == 1 { "day" } else { "days" };
    format!("{n} {unit}")
}

fn day_field(
    s: &Preferences,
    rule: Rule,
    key: &'static str,
    label: &str,
    n: u32,
    t: tok::Theme,
    accent: Color,
) -> El {
    let style = rune::TextStyle::new(13., 550.).lh(30.);
    let field = format!("{key}-value");
    if let Some(edit) = &s.day_edit
        && edit.key == key
    {
        let original = edit.original;
        return text_input(&edit.input, style)
            .key(field)
            .single_line()
            .label(format!("{label} in days"))
            .w(68.)
            .px(6.)
            .color(t.text)
            .select_all_on_focus(true)
            .on_edit(|s: &mut Preferences| &mut s.day_edit.as_mut().unwrap().input)
            .on_input_change(move |s: &mut Preferences, _| {
                rule.input(s, key, original);
            })
            .on_submit(|_: &mut Preferences, tx| tx.blur())
            .on_focus_change(move |s: &mut Preferences, focused, _| {
                if !focused {
                    s.end_days(key);
                }
            });
    }
    row()
        .key(field.clone())
        .center()
        .w(68.)
        .h(30.)
        .role("button")
        .focusable(true)
        .label(format!("{label} after {}", day_count(n)))
        .hover(accent.alpha(0.08))
        .child(text(day_count(n)).font(style).color(t.text))
        .on_press(move |s: &mut Preferences, tx: &mut rune::Tx| {
            s.edit_days(key, n);
            tx.focus_when_shown(field.clone(), false);
        })
}

fn interval(s: &Preferences, rule: Rule, t: tok::Theme, accent: Color, compact: bool) -> El {
    let (key, label, detail) = match rule {
        Rule::Next => (
            "inactivity-next",
            "Remove from Next",
            "After the last task change. Reminders stay set.",
        ),
        Rule::Later => (
            "inactivity-later",
            "Move to Maybe Later",
            "After the last task change, unless a reminder is set.",
        ),
        Rule::Completed => (
            "completed-retention",
            "Auto-delete completed tasks",
            "Counts from completion. Deletes linked notes and results too.",
        ),
        Rule::Retention => (
            "retention",
            "Auto-delete dropped tasks",
            "Counts from Drop. Linked notes are deleted too.",
        ),
    };
    let days = rule.days(s.draft, s.retention_draft);
    let toggle = row()
        .key(format!("{key}-toggle"))
        .role("switch")
        .label(label)
        .checked(days.is_some())
        .focusable(true)
        .center_y()
        .gap(12.)
        .min_w(0.)
        .grow(1.)
        .radius(6.)
        .focus_ring(1.5, 1., accent)
        .child(picker::switch(days.is_some(), t, accent))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(3.)
                .child(
                    text(label)
                        .wrap_anywhere()
                        .font(rune::TextStyle::new(14., 550.))
                        .color(t.text),
                )
                .child(
                    text(detail)
                        .wrap_anywhere()
                        .font(rune::TextStyle::new(13., 400.).lh(17.))
                        .color(t.text_secondary),
                ),
        )
        .on_press(move |s: &mut Preferences, tx: &mut rune::Tx| {
            tx.instant();
            let value = if days.is_some() {
                None
            } else {
                s.saved
                    .and_then(|p| rule.days(p, s.saved_retention))
                    .or_else(|| rule.days(InactivityPolicy::default(), DEFAULT_RETENTION))
            };
            rule.set(s, value);
        });
    let mut line = if compact { col() } else { row().center_y() }
        .key(key)
        .min_h(68.)
        .py(10.)
        .gap(10.)
        .child(toggle);
    if let Some(n) = days {
        let step = |suffix, glyph, value| {
            button(
                &format!("{key}-{suffix}"),
                glyph,
                accent,
                Color::TRANSPARENT,
            )
            .px(0.)
            .size(32., 32.)
            .radius(6.)
            .focus_ring(1.5, 0., accent)
            .label(format!("{label} after {}", day_count(value)))
            .on_press(move |s: &mut Preferences, tx: &mut rune::Tx| {
                tx.instant();
                rule.set(s, Some(value));
            })
        };
        let controls = row()
            .center_y()
            .radius(8.)
            .border(1., t.separator)
            .child(step("minus", "−", (n - 1).max(1)))
            .child(el().w(1.).h(18.).fill(t.separator))
            .child(day_field(s, rule, key, label, n, t, accent))
            .child(el().w(1.).h(18.).fill(t.separator))
            .child(step("plus", "+", n.saturating_add(1)));
        line = line.child(if compact {
            row().pl(42.).child(controls)
        } else {
            controls
        });
    }
    if s.pending { line.inert() } else { line }
}

fn enables_deletion(s: &Preferences) -> bool {
    let old = s.saved_retention;
    let new = s.retention_draft;
    (new.dropped != old.dropped && new.dropped.is_some())
        || (new.completed != old.completed && new.completed.is_some())
}

fn retention(s: &Preferences, plan: &gtd_core::RetentionPreview, t: tok::Theme) -> El {
    let card = col()
        .key("retention")
        .radius(10.)
        .padding(14.)
        .gap(10.)
        .fill(t.card)
        .child(
            text("Review auto-delete")
                .font(rune::TextStyle::new(16., 600.))
                .color(t.text),
        );

    let mut review = card;
    let old = s.saved_retention;
    let new = s.retention_draft;
    for (kind, before, after, count, notes) in [
        (
            "completed",
            old.completed,
            new.completed,
            plan.completed_count(),
            plan.completed_note_count(),
        ),
        (
            "dropped",
            old.dropped,
            new.dropped,
            plan.count(),
            plan.note_count(),
        ),
    ] {
        if before == after {
            continue;
        }
        let message = if let Some(days) = after {
            let period = day_count(days);
            format!("Permanently delete tasks {period} after they’re {kind}, including all linked notes and results.

Existing {kind} tasks · {count}
Linked notes and results · {notes}")
        } else {
            format!("Keep {kind} tasks indefinitely. Cancel scheduled deletion for these tasks.")
        };
        review = review.child(
            text(message)
                .w_full()
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text),
        );
    }
    if enables_deletion(s) {
        review = review.child(
            text("Standalone notes are kept. Deletion can’t be undone.")
                .wrap_anywhere()
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    if plan.due() > 0 {
        review = review.child(
            text(format!("Due on the next check ({})", plan.due()))
                .font(type_::LABEL)
                .color(Color::srgb(0xd13239)),
        );
        for title in &plan.due_titles {
            review = review.child(text(title).font(type_::BODY).wrap_anywhere().color(t.text));
        }
    } else if enables_deletion(s) {
        review = review.child(
            text("Nothing is due for deletion now.")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    review
}

pub(super) fn replica_status(state: &Preferences, t: tok::Theme, accent: Color) -> El {
    use gtd_core::replication::{ReplicaStatus, sync::Mode};
    let message = match &state.replica_status {
        Ok(Some(ReplicaStatus::Ready(report))) => {
            let mut parts = vec![format!("{} pending", report.pending)];
            for (count, label) in [
                (report.conflicts, "in conflict"),
                (report.denied, "refused"),
                (report.uncertain, "awaiting confirmation"),
            ] {
                if count > 0 {
                    parts.push(format!("{count} {label}"));
                }
            }
            parts.join("  ·  ")
        }
        Ok(Some(ReplicaStatus::Unavailable(mode))) => match mode {
            Mode::Snapshot => "Waiting for a library snapshot.",
            Mode::Resolving { .. } => "Verifying the main device.",
            Mode::Restore => "Library history changed. Recovery is required.",
            Mode::Revoked => "This device’s access was revoked.",
            Mode::Ready => unreachable!(),
        }
        .to_owned(),
        Err(_) => "Couldn’t load sync status.".to_owned(),
        Ok(None) => return el(),
    };
    let mut panel = col()
        .key("replica-status")
        .gap(8.)
        .padding(DEVICE_CARD_INSET)
        .radius(12.)
        .fill(t.card);
    if let Some(h) = &state.sync.health {
        panel = panel.child(main_device(h, t));
    }
    panel.child(
        row()
            .center_y()
            .child(
                text(message)
                    .wrap_anywhere()
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .grow(1.),
            )
            .child(
                button(
                    "refresh-replica",
                    if state.loading_replica {
                        "Loading…"
                    } else {
                        "Refresh"
                    },
                    accent,
                    Color::TRANSPARENT,
                )
                .h(24.)
                .px(0.)
                .label("Refresh local sync status")
                .on_press(Preferences::refresh_replica),
            ),
    )
}

fn agents(state: &Preferences, t: tok::Theme, accent: Color, compact: bool) -> El {
    let mut header = row().center_y().gap(8.).child(
        text("Agent access")
            .font(rune::TextStyle::new(14., 600.))
            .color(t.text)
            .grow(1.),
    );
    if let Some(status) = state.access_status
        && !compact
        && status == "Access updated"
    {
        header = header.child(text(status).font(type_::LABEL).color(t.text_secondary));
    }
    let refresh = button(
        "agents-refresh",
        if state.loading_clients {
            "Loading…"
        } else {
            "Refresh"
        },
        accent,
        Color::TRANSPARENT,
    )
    .h(24.)
    .px(0.)
    .on_press(|s: &mut Preferences| s.agents(None));
    let mut body = col()
        .gap(8.)
        .child(header.pr(DEVICE_CARD_INSET).child(refresh));
    let Some(access) = &state.access else {
        return body.child(
            text(
                state
                    .access_status
                    .unwrap_or("Checking registered clients…"),
            )
            .wrap_anywhere()
            .font(type_::BODY)
            .color(t.text_secondary),
        );
    };
    let mut card = col().radius(12.).px(DEVICE_CARD_INSET).fill(t.card);
    let enabled = access.enabled;
    card = card.child(
        row()
            .key("mcp-enabled")
            .role("switch")
            .checked(enabled)
            .label("Allow MCP access")
            .focusable(true)
            .focus_ring(1.5, 0., accent)
            .center_y()
            .gap(12.)
            .py(14.)
            .child(picker::switch(enabled, t, accent))
            .child(
                text("Allow MCP access")
                    .font(rune::TextStyle::new(14., 550.))
                    .color(t.text),
            )
            .on_press(move |s: &mut Preferences| {
                s.agents(Some(gtd_core::agents::Change::SetEnabled(!enabled)))
            }),
    );
    if access.clients.is_empty() {
        let hint = if state.loading_clients {
            "Checking registered clients…"
        } else {
            "Register a client with the local MCP server to manage its project access here."
        };
        card = card.child(
            text(hint)
                .wrap_anywhere()
                .pb(14.)
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    }
    for (client, project) in &access.clients {
        card = card.child(el().h(1.).fill(t.separator));
        let details = col()
            .gap(3.)
            .grow(1.)
            .min_w(0.)
            .child(
                text(&client.name)
                    .wrap_anywhere()
                    .font(rune::TextStyle::new(15., 600.))
                    .color(t.text),
            )
            .child(
                text(project)
                    .wrap_anywhere()
                    .font(type_::BODY)
                    .color(t.text_secondary),
            );
        let line = if compact { col() } else { row().center_y() };
        let last = match &client.last_use {
            Some(stamp) => format!("Last used · {}", stamp.replace('_', " ")),
            None => "No tool calls yet".into(),
        };
        card = card.child(
            col()
                .py(14.)
                .gap(10.)
                .child(
                    line.gap(10.)
                        .child(details)
                        .child(access_picker(client, project, t, accent)),
                )
                .child(
                    text(last)
                        .font(type_::LABEL)
                        .wrap_anywhere()
                        .color(t.text_secondary),
                ),
        );
    }
    body = body.child(if state.loading_clients {
        card.inert()
    } else {
        card
    });
    if let Some(status) = state.access_status
        && (compact || status != "Access updated")
    {
        body = body.child(
            text(status)
                .font(type_::LABEL)
                .wrap_anywhere()
                .color(t.text),
        );
    }
    let hint = if enabled {
        "Read includes tasks, notes and history. Edit allows changes to any task in the project. Off blocks new calls. Changes save immediately. Reconnect after increasing access."
    } else {
        "MCP is paused for this library on this device. Project permissions stay saved and take effect when you resume access."
    };
    body.child(
        text(hint)
            .wrap_anywhere()
            .font(rune::TextStyle::new(13., 400.).lh(17.))
            .color(t.text_secondary),
    )
}

fn access_picker(
    client: &gtd_core::agents::Client,
    project: &str,
    t: tok::Theme,
    accent: Color,
) -> El {
    use gtd_core::agents::Permission::*;
    let mut picker = row()
        .padding(3.)
        .gap(2.)
        .radius(9.)
        .fill(t.text.alpha(0.075));
    let id = client.id;
    for (permission, label) in [(Off, "Off"), (Read, "Read"), (Edit, "Edit")] {
        let change = client.permission_offer(permission);
        let selected = change.is_none();
        let control = button(
            &format!("client-{id}-{label}"),
            label,
            if selected { Color::WHITE } else { t.text },
            if selected { accent } else { Color::TRANSPARENT },
        )
        .h(28.)
        .w(58.)
        .radius(6.)
        .label(format!("{} · {} · {label}", client.name, project))
        .a11y_selected(selected)
        .focus_ring(1.5, 0., accent)
        .on_press(move |s: &mut Preferences| {
            if let Some(command) = change {
                s.agents(Some(command))
            }
        });
        picker = picker.child(control);
    }
    row().child(picker)
}
