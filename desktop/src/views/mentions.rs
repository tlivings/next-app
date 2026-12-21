use super::*;
use gtd_core::Participant;
use rune::{TextEdit, Tx};

fn token(input: &TextEdit) -> Option<(usize, usize, &str)> {
    let before = input.text.get(..input.focus)?;
    let start = before.rfind('@')?;
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    if before[..start].ends_with(|c| part(c) || c == '@' || c == '.')
        || !before[start + 1..].chars().all(part)
    {
        return None;
    }
    let end = input.text[input.focus..]
        .find(|c| !part(c))
        .map_or(input.text.len(), |i| input.focus + i);
    Some((start, end, &before[start + 1..]))
}

fn complete(input: &mut TextEdit, handle: &str) {
    let Some((start, end, _)) = token(input) else {
        return;
    };
    let suffix = if end == input.text.len() { " " } else { "" };
    let value = format!("@{handle}{suffix}");
    let mut text = input.text.clone();
    text.replace_range(start..end, &value);
    *input = TextEdit::new(text);
    let cursor = start + value.len();
    input.set_selection(cursor, cursor);
}

pub(super) fn suggestions<S: 'static>(
    mut parent: El,
    people: &[Participant],
    input: &TextEdit,
    field: fn(&mut S) -> &mut TextEdit,
    key: &'static str,
    accent: Color,
    changed: fn(&mut S),
) -> El {
    let Some((_, _, prefix)) = token(input) else {
        return parent;
    };
    for (i, p) in people
        .iter()
        .filter(|p| p.matches(prefix))
        .take(2)
        .enumerate()
    {
        let handle = p.handle.clone();
        parent = parent.child(
            button(
                &format!("suggest-{key}-{i}"),
                &format!("@{handle}"),
                accent,
                accent.alpha(0.08),
            )
            .on_press(move |s: &mut S, tx: &mut Tx| {
                complete(field(s), &handle);
                changed(s);
                tx.focus(key, false);
            }),
        );
    }
    parent
}

pub(super) fn links(mut parent: El, handles: &[String], accent: Color) -> El {
    for handle in handles {
        let query = format!("@{handle}");
        parent = parent.child(
            button(
                &format!("mentions-{handle}"),
                &query,
                accent,
                accent.alpha(0.08),
            )
            .on_press(move |s: &mut Home, tx: &mut Tx| {
                s.open_search(tx);
                s.find.input = TextEdit::new(query.clone());
                s.search_changed(tx);
            }),
        );
    }
    parent
}
