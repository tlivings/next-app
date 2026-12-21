use super::*;
use crate::{Preferences, sync::Action};
use gtd_core::replication::Resolution;
use gtd_sync::{DeviceAction, pairing_code};
use rune::TextEdit;

pub(super) fn caption(label: &str, t: tok::Theme) -> El {
    text(label)
        .font(type_::LABEL)
        .color(t.text_secondary)
        .wrap_anywhere()
}

pub(super) fn card(title: &str, t: tok::Theme) -> El {
    col().gap(9.).padding(14.).radius(12.).fill(t.card).child(
        text(title)
            .font(rune::TextStyle::new(14., 600.))
            .color(t.text)
            .wrap_anywhere(),
    )
}

pub(super) fn field(input: &TextEdit, key: &str, label: &str, t: tok::Theme) -> El {
    text_input(input, type_::BODY.lh(32.))
        .key(key)
        .label(label)
        .single_line()
        .placeholder(label, t.text_secondary)
        .min_w(0.)
        .h(34.)
        .px(9.)
        .radius(7.)
        .color(t.text)
        .fill(t.text.alpha(0.055))
}

pub(super) fn page(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let mut body = col().gap(12.);
    let panel = &s.sync;
    let info = &panel.info;
    if !matches!(s.replica_status, Ok(None)) {
        if let Some(c) = info.conflicts.first() {
            body = body.child(dispute(s, c, t, accent));
        }
        body = body.child(preferences::replica_status(s, t, accent));
        if info.whole {
            body = body.child(devices(s, t, accent));
        }
        if info.selected {
            body = body.child(
                button(
                    "original-library",
                    "Use original library on relaunch",
                    accent,
                    accent.alpha(0.08),
                )
                .on_press(|s: &mut Preferences| s.sync_action(Action::Select(false))),
            );
        }
        return body;
    }
    let header = row()
        .key("sync-header")
        .center_y()
        .child(
            text("Device sync")
                .font(type_::TITLE)
                .color(t.text)
                .grow(1.),
        )
        .child(
            button("refresh-sync", "Refresh", accent, Color::TRANSPARENT)
                .on_press(Preferences::refresh_replica),
        );
    body = body.child(header);
    if let Some((peer, project)) = &info.pending {
        let peer = peer.clone();
        body = body.child(
            card(&format!("Approve access to {project}?"), t)
                .key("approval")
                .child(caption(
                    "Compare the full key with the joining device. Approve only if both match.",
                    t,
                ))
                .child(
                    text(peer.clone())
                        .font(type_::LABEL)
                        .wrap_anywhere()
                        .color(t.text),
                )
                .child(
                    field(&panel.agent, "sync-agent", "Optional agent handle", t)
                        .on_edit(|s: &mut Preferences| &mut s.sync.agent),
                )
                .child(caption(
                    "Leave blank for owner only. An agent also needs a local MCP key.",
                    t,
                ))
                .child(
                    button("approve-peer", "Keys match · Approve", Color::WHITE, accent).on_press(
                        move |s: &mut Preferences| {
                            s.sync_action(Action::Approve(peer.clone(), s.sync.agent.text.clone()))
                        },
                    ),
                ),
        );
    } else if let Some(ticket) = &info.invitation {
        let image = invitation_image(ticket, t);
        let ticket = ticket.clone();
        body=body.child(card("One-time invitation",t).key("invitation")
            .child(caption("Scan to request access to this project. Compare the joining device’s key before approving.",t))
            .child(button("copy-invite","Copy invitation",Color::WHITE,accent).on_press(move |s:&mut Preferences,tx:&mut rune::Tx|{
                let _=tx.copy_secret(ticket.clone(),std::time::Duration::from_secs(300));
                s.sync.message="Invitation sent to the clipboard.".into();
            }))
            .child(image));
    }
    for (peer, project) in &info.peers {
        let key = peer.clone();
        let confirm = panel.confirm.as_ref() == Some(peer);
        let mut device = card(&format!("Paired · {project}"), t)
            .key(format!("peer-{peer}"))
            .child(caption(peer, t));
        if confirm {
            device = device.child(caption(
                "On reconnect, this device will lose the project and any unsent changes.",
                t,
            ));
        }
        body = body.child(
            device.child(
                button(
                    &format!("revoke-{peer}"),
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
                        s.sync_action(Action::Revoke(key.clone()))
                    } else {
                        s.sync.confirm = Some(key.clone())
                    }
                }),
            ),
        );
    }
    if let Some(address) = info.listening {
        let paused = info.paused;
        body = body.child(
            row()
                .key("hosting")
                .gap(6.)
                .center_y()
                .child(
                    caption(
                        &format!("{} · {address}", if paused { "Paused" } else { "Hosting" }),
                        t,
                    )
                    .grow(1.)
                    .min_w(0.),
                )
                .child(
                    button(
                        "toggle-host",
                        if paused {
                            "Resume hosting"
                        } else {
                            "Pause hosting"
                        },
                        accent,
                        Color::TRANSPARENT,
                    )
                    .on_press(move |s: &mut Preferences| {
                        s.sync_action(Action::Hosting(address, !paused))
                    }),
                ),
        );
    }
    if info.pending.is_none() && info.invitation.is_none() {
        body = body.child(col().key("join-project").child(join(s, t, accent)));
        if !info.paused && !panel.joining && info.waiting.is_none() && !info.joined {
            if !panel.sharing {
                body = body.child(devices(s, t, accent));
            }
            if panel.devices.invitation.is_none() && panel.devices.pending.is_none() {
                body = body.child(
                    button(
                        "show-project",
                        if panel.sharing {
                            "Hide project sharing"
                        } else {
                            "Share just one project"
                        },
                        accent,
                        Color::TRANSPARENT,
                    )
                    .on_press(|s: &mut Preferences| s.sync.sharing = !s.sync.sharing),
                );
                if panel.sharing {
                    body = body.child(host(s, t, accent).key("share-project"));
                }
            }
        }
    }
    body
}

fn host(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let info = &s.sync.info;
    let mut view = card("Share a project", t);
    if info.projects.is_empty() {
        return view.child(caption("Create a project to invite another device.", t));
    }
    if info.listening.is_none() {
        view = view
            .child(caption(
                "Optional address override. Leave blank to use the local network.",
                t,
            ))
            .child(
                field(&s.sync.address, "sync-address", "Automatic", t)
                    .on_edit(|s: &mut Preferences| &mut s.sync.address),
            );
    }
    for (id, name) in &info.projects {
        let project = id.clone();
        view = view.child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    text(name)
                        .font(type_::BODY)
                        .grow(1.)
                        .min_w(0.)
                        .wrap_anywhere()
                        .color(t.text),
                )
                .child(
                    button(
                        &format!("invite-{id}"),
                        "Invite",
                        accent,
                        accent.alpha(0.09),
                    )
                    .on_press(move |s: &mut Preferences| {
                        let address = s
                            .sync
                            .info
                            .listening
                            .map(|a| a.to_string())
                            .unwrap_or_else(|| s.sync.address.text.clone());
                        s.sync_action(Action::Invite(project.clone(), address));
                    }),
                ),
        );
    }
    view
}

fn join(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let panel = &s.sync;
    if panel.info.joined {
        if panel.info.selected {
            return button(
                "restart-joined",
                "Restart Next and open library",
                Color::WHITE,
                accent,
            )
            .on_press(|_: &mut Preferences, tx: &mut rune::Tx| tx.request_relaunch());
        }
        return button(
            "select-joined",
            "Open paired library on relaunch",
            accent,
            accent.alpha(0.08),
        )
        .on_press(|s: &mut Preferences| s.sync_action(Action::Select(true)));
    }
    let mut view = card("Join another device", t);
    if let Some(key) = &panel.info.waiting {
        view = view
            .child(caption(
                if panel.info.joining_whole {
                    "Match this code on your other device, then finish after approval."
                } else {
                    "Verify this key on the main device, then finish after approval."
                },
                t,
            ))
            .child(
                text(if panel.info.joining_whole {
                    pairing_code(key)
                } else {
                    key.clone()
                })
                .font(type_::LABEL)
                .wrap_anywhere()
                .color(t.text),
            )
            .child(
                button("finish-pair", "Finish pairing", Color::WHITE, accent)
                    .on_press(|s: &mut Preferences| s.sync_action(Action::Finish)),
            );
    }
    if panel.joining {
        view = view
            .child(caption(
                "Paste an invitation from your other device. Your original library stays separate.",
                t,
            ))
            .child(
                field(&panel.ticket, "sync-ticket", "Paste invitation", t)
                    .on_edit(|s: &mut Preferences| &mut s.sync.ticket),
            );
        if let Ok(host) = gtd_sync::Device::invitation(panel.ticket.text.trim().as_bytes()) {
            view = view
                .child(caption(
                    &if host.project.is_empty() {
                        format!("Whole library · {}", host.address)
                    } else {
                        format!("Project {} · {}", host.project, host.address)
                    },
                    t,
                ))
                .child(
                    button("claim-invite", "Request access", Color::WHITE, accent).on_press(
                        |s: &mut Preferences| {
                            s.sync_action(Action::Join(s.sync.ticket.text.trim().into()))
                        },
                    ),
                );
        }
    }
    view.child(
        button(
            "join-toggle",
            if panel.joining {
                "Cancel"
            } else {
                "Use invitation"
            },
            accent,
            Color::TRANSPARENT,
        )
        .on_press(|s: &mut Preferences| {
            s.sync.joining = !s.sync.joining;
            s.sync.ticket = TextEdit::new("");
        }),
    )
}

fn dispute(
    s: &Preferences,
    c: &gtd_core::replication::Conflict,
    t: tok::Theme,
    accent: Color,
) -> El {
    let mut view = card(&format!("Review conflict · {}", c.key.actor), t);
    let key = c.offers.keep.clone();
    if let (Some(offer), Some(draft)) = (c.offers.replace.clone(), c.proposed_title()) {
        let main = &offer.expected;
        view = view
            .child(caption("Main device", t))
            .child(text(main).font(type_::BODY).wrap_anywhere().color(t.text))
            .child(caption("Local draft", t))
            .child(text(draft).font(type_::BODY).wrap_anywhere().color(t.text));
        if let Some((editing, expected, input)) = &s.sync.merge
            && editing == &key
            && expected == main
        {
            view = view
                .child(
                    field(input, "merge-title", "Resolved title", t)
                        .on_edit(|s: &mut Preferences| &mut s.sync.merge.as_mut().unwrap().2),
                )
                .child(
                    button("apply-title", "Save resolved title", Color::WHITE, accent).on_press(
                        move |s: &mut Preferences| {
                            let Some((key, expected, input)) = s.sync.merge.as_ref() else {
                                return;
                            };
                            if key == &offer.key && expected == &offer.expected {
                                s.sync_action(Action::Resolve(
                                    key.clone(),
                                    offer.command(crate::id(), input.text.clone()),
                                ));
                            }
                        },
                    ),
                );
        } else {
            let edit = (key.clone(), main.clone(), draft.to_string());
            view = view.child(
                button("edit-merge", "Use or edit draft", Color::WHITE, accent).on_press(
                    move |s: &mut Preferences| {
                        s.sync.merge =
                            Some((edit.0.clone(), edit.1.clone(), TextEdit::new(&edit.2)));
                    },
                ),
            );
        }
    } else {
        let draft = c
            .proposed_title()
            .map(str::to_owned)
            .unwrap_or_else(|| c.draft_summary());
        view = view.child(caption(&draft, t)).child(caption(
            "Save any text you want to reapply before keeping the main version.",
            t,
        ));
    }
    view.child(
        button("keep-main", "Keep main version", accent, accent.alpha(0.08)).on_press(
            move |s: &mut Preferences| {
                s.sync_action(Action::Resolve(key.clone(), Resolution::KeepServer))
            },
        ),
    )
}

pub(crate) fn invitation_pixels(ticket: &str) -> gtd_sync::Result<rune::Pixels> {
    let qr = gtd_sync::invitation_qr(ticket)?;
    const BORDER: usize = 4;
    const SCALE: usize = 6;
    let side = (qr.width() + 2 * BORDER) * SCALE;
    let mut pixels = vec![255; side * side * 4];
    for (i, color) in qr.to_colors().into_iter().enumerate() {
        if color.select(false, true) {
            continue;
        }
        let x = (i % qr.width() + BORDER) * SCALE;
        let y = (i / qr.width() + BORDER) * SCALE;
        for row in y..y + SCALE {
            for col in x..x + SCALE {
                let start = (row * side + col) * 4;
                pixels[start..start + 3].fill(0);
            }
        }
    }
    Ok(rune::Pixels::from_rgba(side as u32, side as u32, pixels))
}

fn invitation_image(ticket: &str, t: tok::Theme) -> El {
    rune::memo("invitation-qr", ticket, || {
        let Ok(pixels) = invitation_pixels(ticket) else {
            return caption(
                "Code unavailable. Check the invitation or create a new one.",
                t,
            );
        };
        let size = pixels.size().0 as f32 / 3.;
        col().size(size, size).pixels(&pixels).inert()
    })
}

fn devices(s: &Preferences, t: tok::Theme, accent: Color) -> El {
    let d = &s.sync.devices;
    let mut panel = card("Sync my whole library", t).key("owner-devices");
    if let Some((peer, approve)) = d.approve_offer() {
        panel=panel.child(caption("Compare the code on the new device. Approval grants all projects, private notes and agent management.",t))
            .child(text(pairing_code(peer)).color(t.text).font(type_::TITLE))
            .child(button("approve-owner","Codes match · Approve",Color::WHITE,accent)
                .on_press(move|s:&mut Preferences|s.sync_action(Action::Devices(approve.clone()))));
    } else if let Some(ticket) = d.invitation.clone() {
        panel=panel.child(caption("Scan with your iPhone within five minutes. It will connect directly to your main device. Compare codes here before approving.",t))
            .child(button("copy-owner","Copy invitation",Color::WHITE,accent)
                .on_press(move|s:&mut Preferences,tx:&mut rune::Tx|{
                    let _=tx.copy_secret(ticket.clone(),std::time::Duration::from_secs(300));
                    s.sync.message="Copied. Waiting for the other device.".into();
                }));
    } else {
        panel=panel.child(caption("Add another device you own. It will have access to every project, private notes and agent settings.",t))
            .child(row().gap(6.)
                .child(button("add-owner","Add device",Color::WHITE,accent)
                    .on_press(|s:&mut Preferences|s.sync_action(Action::AddDevice(s.sync.address.text.clone()))))
                .child(refresh_devices(accent)));
    }
    if let Some(cancel) = d.cancel_offer() {
        panel = panel.child(
            row().gap(6.).child(refresh_devices(accent)).child(
                button(
                    "cancel-owner",
                    "Cancel",
                    t.text_secondary,
                    Color::TRANSPARENT,
                )
                .on_press(move |s: &mut Preferences| {
                    s.sync_action(Action::Devices(cancel.clone()))
                }),
            ),
        );
    }
    if let Some(ticket) = &d.invitation {
        panel = panel.child(invitation_image(ticket, t));
    }
    for (peer, offer) in d.revoke_offers() {
        let peer = peer.to_owned();
        let confirm = s.sync.confirm.as_ref() == Some(&peer);
        panel = panel.child(
            row()
                .center_y()
                .child(caption(&pairing_code(&peer), t).grow(1.))
                .child(
                    button(
                        &format!("remove-owner-{peer}"),
                        if confirm { "Confirm removal" } else { "Remove" },
                        Color::srgb(0xc33730),
                        Color::TRANSPARENT,
                    )
                    .on_press(move |s: &mut Preferences| {
                        if confirm {
                            s.sync_action(Action::Devices(offer.clone()))
                        } else {
                            s.sync.confirm = Some(peer.clone())
                        }
                    }),
                ),
        );
    }
    panel
}

fn refresh_devices(accent: Color) -> El {
    button(
        "refresh-devices",
        "Check devices",
        accent,
        Color::TRANSPARENT,
    )
    .on_press(|s: &mut Preferences| s.sync_action(Action::Devices(DeviceAction::List)))
}
