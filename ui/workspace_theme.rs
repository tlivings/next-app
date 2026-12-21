use rune::{Color, tok};

pub fn palette(dark: bool) -> (tok::Theme, Color) {
    let mut t = tok::theme(dark);
    t.bg = Color::srgb(if dark { 0x1a1b1e } else { 0xf6f7f9 });
    t.card = if dark { Color::srgb(0x1e1f23) } else { Color::WHITE };
    t.text_secondary = Color::srgb(if dark { 0xafb3bb } else { 0x595f69 });
    t.separator = t.text.alpha(if dark { 0.06 } else { 0.075 });
    (t, Color::srgb(if dark { 0x58adff } else { 0x0065cd }))
}
