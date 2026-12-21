use super::{
    pairing::{caption, card, field},
    *,
};
use crate::{
    Preferences,
    preferences::{Confirmation, Onboarding},
};
use gtd_core::agents::{Directory, LIBRARY_SCOPE, Manage, Permission};

fn scope(d: &Directory, id: &str, edit: bool) -> String {
    let project = if id == LIBRARY_SCOPE {
        "Entire library"
    } else {
        d.projects
            .iter()
            .find(|p| p.0 == id)
            .map(|p| p.1.as_str())
            .unwrap_or("Closed project")
    };
    format!("{} · {project}", if edit { "Edit" } else { "Read only" })
}

pub(super) fn page(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let p = &s.onboarding;
    let mut body = col().gap(10.).child(
        row()
            .center_y()
            .child(
                text("Agents on main device")
                    .font(type_::TITLE)
                    .color(t.text)
                    .grow(1.),
            )
            .child(
                button("agents-reload", "Refresh", accent, Color::TRANSPARENT)
                    .on_press(|s: &mut Preferences| s.manage_agents(Manage::List)),
            ),
    );
    if !p.message.is_empty() {
        body = body.child(caption(&p.message, t).key("agents-message"));
    }
    use crate::codex::Status;
    if s.listener != Status::Off {
        body = body.child(
            caption(&format!("Codex on this Mac · {}", s.listener.label()), t).key("codex-status"),
        );
        if s.listener == Status::Review {
            body = body.child(
                button(
                    "codex-reviewed",
                    "Reviewed · skip this question and resume",
                    accent,
                    accent.alpha(0.08),
                )
                .on_press(Preferences::acknowledge_codex),
            );
        }
        if p.directory
            .as_ref()
            .is_none_or(|d| !d.clients.iter().any(|c| c.codex_notifications))
        {
            body = body.child(
                button(
                    "codex-stop-local",
                    "Stop on this Mac",
                    accent,
                    accent.alpha(0.08),
                )
                .on_press(Preferences::stop_codex),
            );
        }
    }
    let Some(d) = &p.directory else { return body };
    if d.clients
        .iter()
        .any(|client| client.assignment_events || client.codex_notifications)
    {
        body = body.child(
            button(
                "stop-all-assignment-events",
                "Stop assignment events for all agents",
                Color::srgb(0xc33730),
                Color::TRANSPARENT,
            )
            .on_press(|s: &mut Preferences| s.manage_agents(Manage::StopAssignmentEvents)),
        );
    }
    if !d.enabled {
        body = body.child(caption("Agent access is paused on the main device.", t));
    } else if let (Some(ticket), Some(prompt)) = (&d.ticket, d.invitation_prompt()) {
        let mut copied = card("Invitation copied", t)
            .key("agent-created")
            .child(caption(
                "Paste privately. Approve the returned code within five minutes of creation.",
                t,
            ));
        for (key, label, value) in [
            ("copy-agent", "Copy with instructions", prompt),
            (
                "copy-agent-data",
                "Copy invitation data only",
                ticket.clone(),
            ),
        ] {
            copied = copied.child(button(key, label, Color::WHITE, accent).on_press(
                move |s: &mut Preferences, tx: &mut rune::Tx| {
                    let _ = tx.copy_secret(value.clone(), std::time::Duration::from_secs(300));
                    s.onboarding.message = "Invitation copied. Keep it private.".into();
                },
            ));
        }
        body = body.child(copied);
    } else if d.endpoint.is_none() {
        body = body.child(caption(
            "Start the agent gateway on the main device to invite an agent.",
            t,
        ));
    }
    let now = crate::now_ms();
    for inv in d.pending.iter().filter(|i| i.expires > now) {
        let id = inv.id.clone();
        let cancel = id.clone();
        let whole = inv.project == LIBRARY_SCOPE;
        let mut item = card(
            &format!("@{} · {}", inv.handle, scope(d, &inv.project, inv.edit)),
            t,
        )
        .key(format!("pending-{}", inv.id));
        if let Some(offer) = d.approval_offer(inv, now) {
            if matches!(&p.confirmation, Confirmation::Verify(key) if key == &id) {
                item = item
                    .child(caption(
                        if whole { "Includes private notes, unfiled tasks and all current and future projects. Verify the code directly with the agent." } else { "Get the code directly from the intended agent before approving." },
                        t,
                    ))
                    .child(
                        field(&p.code, "agent-code", "Verification code", t)
                            .on_edit(|s: &mut Preferences| &mut s.onboarding.code),
                    )
                    .child(
                        button("approve-agent", if whole { "Approve entire library" } else { "Approve access" }, Color::WHITE, accent).on_press(
                            move |s: &mut Preferences| {
                                s.manage_agents(offer.command(s.onboarding.code.text.clone()));
                            },
                        ),
                    );
            } else {
                item = item.child(
                    button(
                        &format!("verify-{}", inv.handle),
                        "Verify agent",
                        accent,
                        accent.alpha(0.08),
                    )
                    .on_press(move |s: &mut Preferences| {
                        s.onboarding.confirm(Confirmation::Verify(id.clone()));
                    }),
                );
            }
        } else {
            item = item.child(caption(
                if inv.claimed {
                    "Approval paused"
                } else {
                    "Waiting for agent"
                },
                t,
            ));
        }
        body = body.child(
            item.child(
                button(
                    &format!("cancel-{}", inv.handle),
                    "Cancel invitation",
                    t.text_secondary,
                    Color::TRANSPARENT,
                )
                .on_press(move |s: &mut Preferences| {
                    s.manage_agents(Manage::Cancel(cancel.clone()))
                }),
            ),
        );
    }
    for c in &d.clients {
        let id = c.id;
        let revoke = c.revoke_offer();
        let events = c.assignment_events_offer();
        let confirm = p.confirmation == Confirmation::Revoke(id);
        let mut client = card(
            &format!("@{}", if c.registered_codex { "codex" } else { &c.name }),
            t,
        )
        .key(format!("connected-{}", c.id))
        .child(caption(
            &scope(d, &c.project, c.permission == Permission::Edit),
            t,
        ))
        .child(caption(c.last_use.as_deref().unwrap_or("No calls yet"), t));
        if !c.registered_codex {
            client = client
                .child(caption(
                    "Share direct assignments of individual tasks with this agent.",
                    t,
                ))
                .child(
                    button(
                        &format!("assignment-events-{id}"),
                        if c.assignment_events {
                            "Stop assignment events"
                        } else {
                            "Enable assignment events"
                        },
                        accent,
                        accent.alpha(0.08),
                    )
                    .on_press(move |s: &mut Preferences| s.manage_agents(events.clone())),
                );
        }
        if let Some(offer) = c.codex_notifications_offer() {
            if c.codex_notifications && s.listener == Status::Off {
                client = client.child(caption(
                    "Off on this Mac. Turn notifications off and on again here to listen on this Mac.",
                    t,
                ));
            }
            let label = if c.codex_notifications {
                "Turn off Codex notifications"
            } else {
                "Turn on Codex notifications"
            };
            client = client.child(caption(
                "While Next is open on this Mac, assigning one task can start a Codex chat. It uses one turn to ask whether to begin, then waits.",
                t,
            ))
                .child(button(
                    &format!("codex-notifications-{id}"),
                    label,
                    accent, accent.alpha(0.08),
                ).on_press(move |s: &mut Preferences| s.manage_agents(offer.clone())));
        }
        if c.registered_codex {
            body = body.child(client);
            continue;
        }
        body = body.child(
            client.child(
                button(
                    &format!("revoke-agent-{id}"),
                    if confirm {
                        "Confirm revocation"
                    } else {
                        "Revoke access"
                    },
                    Color::srgb(0xc33730),
                    Color::TRANSPARENT,
                )
                .on_press(move |s: &mut Preferences| {
                    if confirm {
                        s.manage_agents(revoke.clone())
                    } else {
                        s.onboarding.confirm(Confirmation::Revoke(id))
                    }
                }),
            ),
        );
    }
    if d.can_invite() && p.confirmation == Confirmation::Idle {
        body = body.child(form(p, d, t, accent));
    }
    body
}

fn form(p: &Onboarding, d: &Directory, t: tok::Theme, accent: Color) -> El {
    let whole = p.project.as_deref() == Some(LIBRARY_SCOPE);
    let mut choices = row().gap(6.);
    for (library, label, key) in [
        (false, "One project", "agent-single"),
        (true, "Entire library", "agent-library"),
    ] {
        let selected = whole == library;
        choices = choices.child(
            button(
                key,
                label,
                if selected { Color::WHITE } else { accent },
                if selected { accent } else { accent.alpha(0.08) },
            )
            .grow(1.)
            .a11y_selected(selected)
            .on_press(move |s: &mut Preferences| {
                s.onboarding.choose_library(library);
            }),
        );
    }
    let mut form = card("Invite an agent", t)
        .key("invite-form")
        .child(
            field(&p.handle, "agent-handle", "New agent handle", t)
                .on_edit(|s: &mut Preferences| &mut s.onboarding.handle),
        )
        .child(choices);
    if let Some(check) = d.connection_check() {
        form = form.child(button("agent-check", "Copy connectivity check", accent, accent.alpha(0.08))
            .on_press(move |s: &mut Preferences, tx: &mut rune::Tx| {
                tx.copy(check.clone());
                s.onboarding.message = "Paste this check with the agent before creating an invitation. No secret included.".into();
            }));
    }
    if !whole {
        for (id, name) in &d.projects {
            let id = id.clone();
            let selected = p.project.as_ref() == Some(&id);
            form = form.child(
                button(
                    &format!("agent-project-{id}"),
                    name,
                    if selected { Color::WHITE } else { accent },
                    if selected { accent } else { accent.alpha(0.08) },
                )
                .a11y_selected(selected)
                .on_press(move |s: &mut Preferences| s.onboarding.project = Some(id.clone())),
            );
        }
    }
    let mut modes = row().gap(6.);
    for (edit, label, key) in [
        (false, "Read only", "agent-read"),
        (true, "Edit", "agent-edit"),
    ] {
        let selected = p.edit == edit;
        modes = modes.child(
            button(
                key,
                label,
                if selected { Color::WHITE } else { accent },
                if selected { accent } else { accent.alpha(0.08) },
            )
            .grow(1.)
            .a11y_selected(selected)
            .on_press(move |s: &mut Preferences| s.onboarding.edit = edit),
        );
    }
    form = form.child(modes).child(caption(
        if whole && p.edit {
            "Can read private notes and edit tasks across all current and future projects, including unfiled tasks."
        } else if whole {
            "Can read private notes, unfiled tasks and all current and future projects."
        } else if p.edit {
            "Can read and change any task in this project."
        } else {
            "Can read tasks, notes and history in this project."
        },
        t,
    ));
    if let Some(offer) = p
        .project
        .as_deref()
        .and_then(|project| d.invite_offer(project))
    {
        form = form.child(
            button(
                "invite-agent",
                "Create and copy invitation",
                Color::WHITE,
                accent,
            )
            .on_press(move |s: &mut Preferences| {
                let handle = s.onboarding.handle.text.clone();
                let edit = s.onboarding.edit;
                s.manage_agents(offer.command(handle, edit));
            }),
        );
    }
    form
}
