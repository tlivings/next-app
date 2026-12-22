use super::*;
use gtd_core::replication::{ReplicaStatus, SyncHealth};

impl Style {
    pub(super) fn settings_page(&self, s: &Phone, sheet: &Sheet) -> El {
        let (name, content) = match sheet {
            Sheet::Settings => ("Settings", self.settings_overview(s)),
            Sheet::Appearance => ("Appearance", self.appearance(s)),
            Sheet::Policies => ("Task automation", self.automation(s)),
            Sheet::Sync { from_settings } => ("Sync", self.sync_details(s, *from_settings)),
            _ => unreachable!(),
        };
        let [top, right, bottom, left] = self.inset;
        let mut page = col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .key(format!("settings-{name}"))
            .modal_tx(false, Phone::back)
            .a11y_modal()
            .fill(self.t.bg)
            .pt(top + 6.)
            .pl(left + 20.)
            .pr(right + 20.)
            .pb(bottom.max(self.keyboard) + 6.)
            .gap(14.)
            .child(
                row()
                    .items_center()
                    .child(self.back())
                    .child(space())
                    .child(self.action(if matches!(sheet, Sheet::Policies) &&
                        (s.policy != s.host.read.policy || s.aging != s.host.read.aging) { "Cancel" } else { "Done" }, |s, tx| {
                        if !s.busy {
                            s.sheet = s.settings_return.take();
                            s.error = None;
                            tx.animated();
                        }
                    })),
            )
            .child(
                col()
                    .key(format!("settings-content-{name}"))
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .gap(20.)
                    .child(self.page_heading(name, match sheet {
                        Sheet::Appearance => &MOON,
                        Sheet::Policies => &ADJUST,
                        Sheet::Sync { .. } => &SYNC,
                        _ => &GEAR,
                    }))
                    .child(content)
                    .child(
                        s.error
                            .map_or_else(el, |message| self.settings_hint(message)),
                    ),
            );
        if matches!(sheet, Sheet::Policies) {
            page = page.child(self.automation_footer(s));
        }
        page
    }

    pub(super) fn settings_hint(&self, text: impl Into<String>) -> El {
        self.label(text, 15., 440., self.t.text_secondary)
            .wrap_anywhere()
    }

    pub(super) fn settings_group(&self, name: &str, rows: El) -> El {
        col()
            .gap(6.)
            .child(
                self.label(name, 15., 610., self.t.text_secondary)
                    .px(10.)
                    .wrap(),
            )
            .child(rows.fill(self.t.card).radius(18.).px(12.).py(4.))
    }

    fn settings_row(
        &self,
        name: &'static str,
        value: &str,
        glyph: &'static Icon,
        color: u32,
        action: impl Fn(&mut Phone, &mut Tx) + 'static,
    ) -> El {
        let label = if value.is_empty() {
            name.into()
        } else {
            format!("{name}, {value}")
        };
        button(name, &label, action)
            .gap(10.)
            .min_h(54.)
            .py(6.)
            .child(
                el().size(30., 30.)
                    .radius(8.)
                    .center()
                    .fill(Color::srgb(color))
                    .child(icon(glyph, 18.).color(Color::WHITE)),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(2.)
                    .child(self.label(name, 17., 500., self.t.text).wrap())
                    .child(if value.is_empty() {
                        el()
                    } else {
                        self.settings_hint(value)
                    }),
            )
            .child(icon(&RIGHT, 15.).color(self.t.text_secondary))
    }

    pub(super) fn settings_rule(&self) -> El {
        el().h(1.).fill(self.t.card_border)
    }

    fn alert_row(&self, s: &Phone, bit:u8, name:&'static str) -> El {
        let on=s.host.alert_mask & bit != 0;
        let line=row().items_center().min_h(52.).gap(8.)
            .child(self.label(name,17.,460.,self.t.text).wrap());
        line.child(space()).child(button(name,&format!("{name}, {}",if on {"On"} else {"Off"}),
            move |s,tx| {tx.instant();s.host.call(&format!("alert-toggle:{bit}"));})
            .center().min_w(48.).min_h(44.).a11y_selected(on).child(self.toggle_thumb(on)))
    }

    fn settings_overview(&self, s: &Phone) -> El {
        let h = &s.host;
        let mut device = col()
            .child(self.settings_row(
                "Appearance",
                appearance_label(&h.appearance),
                &MOON,
                0x5752c6,
                |s, tx| {
                    tx.animated();
                    s.sheet = Some(Sheet::Appearance);
                },
            ))
            .child(self.settings_rule());
        if h.replica && !h.project_only {
            device = device
                .child(self.label("Notifications", 17., 500., self.t.text).pt(10.))
                .child(self.settings_hint(&h.push_status).wrap().pb(8.));
            for (bit,label) in gtd_core::alerts::CATEGORIES {
                device = device.child(self.settings_rule()).child(self.alert_row(s,bit,label));
            }
            device = device.child(self.settings_rule())
                .child(self.action("Open iOS Settings",|s,_|s.host.call("settings")));
        } else if h.replica {
            device = device.child(self.settings_hint("Alerts require whole-library access.").wrap().py(10.));
        } else {
            device = device
                .child(self.label("Notifications", 17., 500., self.t.text).pt(10.))
                .child(self.settings_hint(&h.alerts))
                .child(self.alert_row(s,gtd_core::alerts::REMINDER,"Timed reminders"))
                .child(
                    self.settings_row("Open iOS Settings", "", &BELL, 0xcc3830, |s, _| {
                        s.host.call("settings");
                    }),
                );
            if h.alerts == "Alerts off" {
                device = device
                    .child(self.settings_rule())
                    .child(self.action("Enable reminders", |s, _| s.host.call("enable")));
            }
        }
        let mut content = col().gap(22.);
        if h.replica && !h.project_only {
            let handle = if h.alert_handle.is_empty() { "Set handle".to_owned() } else { format!("@{}", h.alert_handle) };
            content = content.child(self.settings_group("Identity",
                col().child(self.settings_row("My mention handle", &handle, &PERSON, 0x5752c6, |s,_| s.host.call("alert-handle")))));
        }
        content=content.child(self.settings_group("This iPhone",device));
        if h.read.can_edit_policies {
            content = content.child(self.settings_group(
                "Library",
                col().child(self.settings_row(
                    "Task automation",
                    "Remove from Next, move to Maybe later and auto-delete tasks",
                    &ADJUST,
                    0x0068d6,
                    |s, tx| {
                        tx.animated();
                        s.load_policies();
                        s.sheet = Some(Sheet::Policies);
                    },
                )),
            ));
        } else if h.project_only {
            content = content.child(self.settings_group("Library", self.settings_hint(
                "Task automation applies to the whole library. Open it on a device with whole-library owner access.").py(10.)));
        }
        content.child(self.settings_group(
            "Connection",
            col().child(
                self.settings_row("Sync", h.label(), &SYNC, 0x178348, |s, tx| {
                    tx.animated();
                    s.sheet = Some(Sheet::Sync {
                        from_settings: true,
                    });
                }),
            ),
        ))
    }

    fn appearance(&self, s: &Phone) -> El {
        let mut choices = col().gap(6.);
        for value in ["System", "Light", "Dark"] {
            choices = choices.child(self.choice(
                format!("appearance-{value}"),
                value,
                appearance_label(&s.host.appearance) == value,
                move |s, _| s.host.call(&format!("appearance:{value}")),
            ));
        }
        self.settings_group("This iPhone", choices)
    }

    fn sync_details(&self, s: &Phone, from_settings: bool) -> El {
        let h = &s.host;
        let mut status = col()
            .gap(10.)
            .py(8.)
            .child(self.label(h.label(), 20., 650., self.t.text).wrap());
        if h.replica {
            status = status.child(self.settings_hint(if h.project_only {
                "Shared project"
            } else {
                "Shared library"
            }));
            if !h.last_sync.is_empty() {
                status = status
                    .child(self.settings_hint(format!("Last successful sync · {}", h.last_sync)));
            }
            if let Some(ReplicaStatus::Ready(report)) = &h.read.replica {
                status = status.child(self.settings_hint(format!(
                    "{} pending · {} denied · {} conflicts · {} uncertain",
                    report.pending, report.denied, report.conflicts, report.uncertain
                )));
            }
        }
        if !h.status.is_empty() {
            status = status.child(self.settings_hint(&h.status));
        }
        let mut controls = col();
        if h.sync == Some(SyncHealth::Syncing) {
            controls = controls.child(self.action("Stop sync", |s, _| s.host.call("stop-sync")));
        } else if h.replica || !h.claim.is_empty() {
            let label = if h.replica && !h.status.is_empty() {
                "Retry sync"
            } else {
                "Sync now"
            };
            controls = controls.child(self.action(label, |s, _| s.sync_now()));
        } else {
            controls = controls.child(self.action("Scan pairing code", |s, _| s.host.call("scan")));
        }
        if h.replica {
            controls = controls
                .child(self.settings_rule())
                .child(self.action("On this iPhone", |s, _| s.host.call("local")));
        }
        let mut content = col()
            .gap(18.)
            .child(self.settings_group("This iPhone", status));
        if !h.claim.is_empty() && !h.replica {
            content = content.child(
                self.settings_group(
                    "Approval",
                    col()
                        .py(10.)
                        .child(self.label(&h.claim, 24., 650., self.blue).wrap()),
                ),
            );
        }
        content = content.child(self.settings_group("Connection", controls));
        if h.replica {
            content = content.child(
                self.settings_hint(
                    "Pull down at the top of any tab to sync the shared work you can access.",
                )
                .px(10.),
            );
        } else if h.claim.is_empty() {
            content = content.child(self.settings_hint("Scan the code in Settings on a trusted computer. Your private library stays on this iPhone.").px(10.));
        }
        for conflict in &h.read.conflicts {
            let local = conflict.proposed_title().map(str::to_owned).unwrap_or_else(|| conflict.draft_summary());
            let offer = ResolutionOffer {
                key: conflict.offers.keep.clone(), replacement: conflict.offers.replace.clone(),
                server: conflict.current_title.clone(), local: local.clone(),
            };
            content = content.child(self.choice(
                format!("resolve-{}", conflict.key.operation_id), &format!("Resolve · {local}"), false, move |s, _| {
                    s.resolved_title = TextEdit::new(&offer.local);
                    s.host.resolve_from_settings = from_settings;
                    s.sheet = Some(Sheet::Resolve(offer.clone()));
                },
            ));
        }
        content
    }
}

fn appearance_label(value: &str) -> &str {
    match value {
        "Light" | "Dark" => value,
        _ => "System",
    }
}
