//! Visible character spans, independent of byte counts, shaping and soft wraps.
use egui::*;
use std::{ops::Range, sync::Arc};

pub type Links = Vec<(Range<usize>, Arc<str>)>;

pub fn web(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !host.is_empty()
        && !host.starts_with(':')
        && !host.contains('@')
        && !url.contains(['\\', '"', '<', '>'])
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

// Keep balanced parentheses in paths. Trim prose punctuation outside the URL.
pub fn bare(s: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut offset = 0;
    std::iter::from_fn(move || {
        while let Some(rel) = s[offset..].find(['h', 'H']) {
            let start = offset + rel;
            offset = start + 1;
            let tail = &s[start..];
            if !(tail
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                || tail
                    .get(..7)
                    .is_some_and(|p| p.eq_ignore_ascii_case("http://")))
                || s[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            {
                continue;
            }
            let mut depth = 0;
            let end = tail
                .find(|c: char| {
                    if c == '(' {
                        depth += 1;
                    }
                    if c == ')' {
                        depth -= 1;
                    }
                    depth < 0
                        || c.is_whitespace()
                        || c.is_control()
                        || "<>\"\\\u{60}，。！？；：、（）【】《》“”‘’｜…".contains(c)
                })
                .unwrap_or(tail.len());
            offset = start + end;
            let url = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', ']', '}']);
            if web(url) {
                return Some(start..start + url.len());
            }
        }
        None
    })
}

fn hit<'a>(g: &Galley, pos: Vec2, links: &'a Links, first: usize) -> Option<&'a Arc<str>> {
    let r = g.rows.partition_point(|row| row.rect.bottom() <= pos.y);
    let row = g.rows.get(r)?;
    if !row.rect.contains(pos.to_pos2()) {
        return None;
    }
    // Insertion cursors round to the nearest edge, which misses half the last letter.
    let col = row.glyphs.partition_point(|glyph| glyph.max_x() <= pos.x);
    let glyph = row.glyphs.get(col)?;
    if pos.x < glyph.pos.x
        || g.job.sections[glyph.section_index as usize]
            .format
            .underline
            .is_empty()
    {
        return None;
    }
    let index = first
        + col
        + g.rows[..r]
            .iter()
            .map(|row| row.char_count_including_newline())
            .sum::<usize>();
    let (range, url) = links.get(links.partition_point(|(span, _)| span.end <= index))?;
    range.contains(&index).then_some(url)
}

// Observe clicks without adding an overlapping widget that would steal text selection.
pub fn interact(ui: &Ui, g: &Galley, origin: Pos2, links: &Links, first: usize) {
    if links.is_empty() || !ui.is_enabled() {
        return;
    }
    let Some(pos) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    if !ui.rect_contains_pointer(Rect::from_min_size(origin, g.size())) {
        return;
    }
    let Some(url) = hit(g, pos - origin, links, first) else {
        return;
    };
    let ctx = ui.ctx();
    let key = Id::new("pressed-web-link");
    let (pressed, clicked, dragging, modified) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_clicked()
                && !i.pointer.button_double_clicked(PointerButton::Primary)
                && !i.pointer.button_triple_clicked(PointerButton::Primary),
            i.pointer.is_decidedly_dragging(),
            !i.modifiers.is_none(),
        )
    });
    if modified || dragging || !ui.input(|i| i.focused) {
        return;
    }
    ctx.set_cursor_icon(CursorIcon::PointingHand);
    if pressed {
        ctx.data_mut(|d| d.insert_temp(key, (url.clone(), pos)));
    }
    if clicked {
        let down = ctx.data_mut(|d| d.remove_temp::<(Arc<str>, Pos2)>(key));
        if down.is_some_and(|(target, start)| target == *url && start.distance(pos) <= 3.) {
            ctx.open_url(OpenUrl::new_tab(url.as_ref()));
        }
    } else if ui.input(|i| !i.pointer.any_down() && i.pointer.is_still()) {
        egui::show_tooltip_at_pointer(ctx, ui.layer_id(), ui.id().with("link-preview"), |ui| {
            ui.set_max_width(390.);
            ui.label(url.as_ref());
        });
    }
}

pub fn begin_frame(ctx: &Context) {
    if ctx.input(|i| !i.focused || i.pointer.primary_pressed() || i.pointer.is_decidedly_dragging())
    {
        ctx.data_mut(|d| d.remove::<(Arc<str>, Pos2)>(Id::new("pressed-web-link")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_web_and_no_shell_or_file_targets() {
        for s in [
            "file:///C:/notes",
            "javascript:alert(1)",
            "foo.md",
            "https:///a",
            "http://",
            "https://host\nmore",
            "https://user@host",
            "https://x/\"foo",
            "https://a\\b",
        ] {
            assert!(!web(s), "{s}");
        }
        let text = "网址（https://example.org/文档_(A)?x=3&y=2#页），HTTP://example.org. 完";
        assert_eq!(
            bare(text).map(|r| &text[r]).collect::<Vec<_>>(),
            [
                "https://example.org/文档_(A)?x=3&y=2#页",
                "HTTP://example.org"
            ]
        );
    }
}
