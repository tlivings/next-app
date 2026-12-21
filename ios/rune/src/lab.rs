use rune::{
    App, AppSpec, Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text, text_input, tok,
};

#[derive(Default)]
pub struct Trial {
    editing: Option<usize>,
    title: TextEdit,
    saved: std::collections::HashMap<usize, String>,
}

impl Trial {
    fn close(&mut self, tx: &mut Tx) {
        self.editing = None;
        // Rune otherwise restores focus to the opener and reports its frame as
        // the whole viewport once it scrolls offscreen.
        tx.focus("heading", false);
    }

    fn save(&mut self, tx: &mut Tx) {
        if let Some(index) = self.editing {
            self.saved.insert(index, self.title.text.clone());
        }
        self.close(tx);
    }
}

fn view(s: &Trial, cx: &mut Cx<Trial>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    let [top, right, bottom, left] = cx.safe_area();
    let scale = cx.system_text_scale();
    let body = TextStyle::new(17. * scale, 500.);
    let mut list = col()
        .key("samples")
        .grow(1.)
        .min_h(0.)
        .gap(6.)
        .scroll(ScrollSpec::default());
    for index in 1..=200 {
        let title = s
            .saved
            .get(&index)
            .cloned()
            .unwrap_or_else(|| format!("Sample {index:03}"));
        list = list.child(
            row()
                .key(format!("sample-{index}"))
                .role("button")
                .label(&title)
                .focusable(true)
                .min_h(56. * scale.max(1.))
                .px(16.)
                .gap(14.)
                .items_center()
                .fill(t.card)
                .radius(14.)
                .child(
                    el().size(10., 10.)
                        .radius(5.)
                        .fill(tok::accent(index % 4, dark)),
                )
                .child(text(title).font(body).color(t.text).grow(1.).min_w(0.))
                .child(text("›").font(body).color(t.text_secondary))
                .on_press(move |s: &mut Trial| {
                    s.editing = Some(index);
                    s.title = TextEdit::default();
                    if let Some(value) = s.saved.get(&index) {
                        s.title.insert(value);
                    }
                }),
        );
    }
    let mut root = col()
        .w_full()
        .h_full()
        .pt(top + 12.)
        .pl(left + 16.)
        .pr(right + 16.)
        .pb(bottom)
        .gap(12.)
        .fill(t.bg)
        .child(
            text("Rune lab")
                .key("heading")
                .role("heading")
                .focusable(true)
                .font(TextStyle::new(27. * scale, 700.))
                .color(t.text),
        )
        .child(list);
    if let Some(index) = s.editing {
        let wide = cx.window_size().1 < 500.;
        let mut sheet = if wide { row().items_center() } else { col() }
            .key("sheet")
            .modal_tx(false, Trial::close)
            .a11y_modal()
            .fill(t.card)
            .radius(20.)
            .px(16.)
            .py(14.)
            .gap(12.);
        if !wide {
            sheet = sheet.child(
                text(format!("Sample {index:03}"))
                    .font(body)
                    .color(t.text_secondary),
            );
        }
        sheet = sheet
            .child(
                text_input(&s.title, body)
                    .grow(if wide { 1. } else { 0. })
                    .min_w(0.)
                    .key("title")
                    .label("Title")
                    .placeholder("Enter a title", t.text_secondary)
                    .color(t.text)
                    .caret(accent, accent.alpha(0.25))
                    .fill(t.bg)
                    .radius(10.)
                    .min_h(48.)
                    .px(12.)
                    .py(10.)
                    .on_edit(|s: &mut Trial| &mut s.title)
                    .on_submit(Trial::save),
            )
            .child(
                row()
                    .min_w(if wide { 180. } else { 0. })
                    .gap(12.)
                    .child(
                        el().key("cancel")
                            .role("button")
                            .label("Cancel")
                            .focusable(true)
                            .min_h(48.)
                            .grow(1.)
                            .center()
                            .child(text("Cancel").font(body).color(t.text))
                            .on_press(Trial::close),
                    )
                    .child(
                        el().key("save")
                            .role("button")
                            .label("Save")
                            .focusable(true)
                            .min_h(48.)
                            .grow(1.)
                            .center()
                            .fill(accent.alpha(0.16))
                            .radius(12.)
                            .child(text("Save").font(body).color(t.text))
                            .on_press(Trial::save),
                    ),
            );
        root = root.child(
            col()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .pl(left + 12.)
                .pr(right + 12.)
                .pb(bottom.max(cx.keyboard_inset()) + 8.)
                .fill(t.text.alpha(0.24))
                .child(el().grow(1.))
                .child(sheet),
        );
    }
    root
}

pub fn app() -> App<Trial> {
    App::new(AppSpec::new("Rune lab", (393., 852.), Trial::default, view))
}

/// Transfers one retained UIView to the UIKit scene on the main thread.
#[unsafe(no_mangle)]
pub extern "C" fn next_rune_view() -> *mut std::ffi::c_void {
    rune::ios::view_app(app())
}
