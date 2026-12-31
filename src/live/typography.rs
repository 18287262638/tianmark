//! Layout stays in source character order. Soft wraps must never become editable bytes.
use crate::theme::*;
use egui::{text::LayoutJob, *};
use std::sync::{Arc, Weak};

// Keep preedit outside Markdown and the undo log. Windows can emit an empty
// preedit immediately before committing the candidate in the same frame.

#[derive(Clone)]
struct Preedit {
    owner: Id,
    text: String,
}
fn key() -> Id {
    Id::new("document-preedit")
}

pub(crate) fn prepare_ime(ctx: &Context, owner: Option<Id>) -> bool {
    let id = key();
    if owner.is_some() && !ctx.input(|i| i.focused) {
        // A delayed preedit after deactivation must not become ordinary text.
        ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, Event::Ime(ImeEvent::Preedit(_))))
        });
    }
    let Some(owner) = owner.filter(|_| ctx.input(|i| i.focused)) else {
        ctx.data_mut(|d| d.remove::<Preedit>(id));
        return false;
    };
    let mut preview = ctx
        .data_mut(|d| {
            let value = d.get_temp::<Preedit>(id);
            d.remove::<Preedit>(id);
            value
        })
        .filter(|v| v.owner == owner)
        .map_or_else(String::new, |v| v.text);
    ctx.input_mut(|i| {
        let mut composing = !preview.is_empty();
        let mut committed = false;
        i.events.retain_mut(|event| match event {
            Event::Ime(ImeEvent::Preedit(value)) => {
                preview = std::mem::take(value);
                composing |= !preview.is_empty();
                false
            }
            Event::Ime(ImeEvent::Commit(value)) => {
                preview.clear();
                committed = true;
                if value.is_empty() || matches!(value.as_str(), "\n" | "\r") {
                    return false;
                }
                *event = Event::Text(std::mem::take(value));
                true
            }
            Event::Ime(ImeEvent::Disabled) => {
                preview.clear();
                false
            }
            Event::Ime(ImeEvent::Enabled) => false,
            Event::PointerButton { pressed: true, .. } => {
                preview.clear();
                true
            }
            Event::WindowFocused(false) => {
                preview.clear();
                true
            }
            _ => true,
        });
        if composing || committed {
            i.events.retain(|event| match event {
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => {
                    preview.clear();
                    false
                }
                Event::Key {
                    pressed: true,
                    key:
                        Key::Enter
                        | Key::Tab
                        | Key::Space
                        | Key::Backspace
                        | Key::Delete
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::Home
                        | Key::End,
                    ..
                } => false,
                _ => true,
            });
        }
    });
    if preview.is_empty() {
        return false;
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            Preedit {
                owner,
                text: preview,
            },
        )
    });
    true
}

// Center the caret without changing egui's x or soft-wrap affinity.
pub(crate) fn caret_rect(
    _ctx: &Context,
    galley: &Galley,
    cursor: &epaint::text::cursor::Cursor,
    size: f32,
) -> Rect {
    let line = galley.pos_from_cursor(cursor);
    let mut center = line.center();
    let mut height = (size * 1.05).min(line.height());
    if let Some(row) = galley.rows.get(cursor.rcursor.row) {
        if let Some(glyph) = row
            .glyphs
            .get(cursor.rcursor.column)
            .or_else(|| row.glyphs.last())
        {
            let em = galley.job.sections[glyph.section_index as usize]
                .format
                .font_id
                .size;
            // Skip invisible table placeholders and oversized image rows.
            if em > 1. && line.height() < em * 3.2 {
                center.y = glyph.pos.y - glyph.font_impl_ascent + glyph.font_impl_height * 0.5;
                height = (em * 1.05).min(line.height());
            }
        }
    }
    Rect::from_center_size(center, vec2(0., height))
}

// A temporary replacement in display characters. Keep the real TextEdit
// state (including selection direction and wrap affinity) for commit or cancel.
#[derive(Clone)]
pub(super) struct Preview {
    owner: Id,
    text: String,
    pub range: super::Span,
}

impl Preview {
    pub fn current(ctx: &Context, owner: Id, range: super::Span) -> Option<Self> {
        let p = ctx
            .data(|d| d.get_temp::<Preedit>(key()))
            .filter(|p| p.owner == owner)?;
        // A commit and the next preedit can arrive together. Let the real
        // widget consume the edit before laying out the next composition.
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Text(_) | Event::Cut | Event::Paste(_)))
        }) {
            ctx.request_repaint();
            return None;
        }
        Some(Self {
            owner,
            text: p.text,
            range,
        })
    }

    pub fn map(&self, index: usize) -> Option<usize> {
        if index < self.range.start {
            Some(index)
        } else if index >= self.range.end {
            Some(index - self.range.len() + self.text.chars().count())
        } else {
            None
        }
    }

    // Work on the styled job, so surrounding runs, table placeholders and
    // literal punctuation in the preedit never go through Markdown parsing.
    pub fn insert(&self, job: &mut LayoutJob, size: f32) {
        let start = super::byte(&job.text, self.range.start);
        let end = super::byte(&job.text, self.range.end);
        let sections = std::mem::take(&mut job.sections);
        let original = std::mem::take(&mut job.text);
        let mut style = super::Face::default().style(size);
        for s in &sections {
            let r = &s.byte_range;
            if r.start < start {
                job.append(
                    &original[r.start..r.end.min(start)],
                    s.leading_space,
                    s.format.clone(),
                );
            }
            if r.contains(&start) || (r.end == start && !original[..start].ends_with('\n')) {
                let f = &s.format;
                if f.font_id.size > 1.
                    && f.font_id.family != crate::math::family(false)
                    && f.font_id.family != crate::math::family(true)
                    && f.line_height
                        .is_none_or(|h| h >= size && h < f.font_id.size * 3.2)
                {
                    style = f.clone();
                }
            }
        }
        style.underline = Stroke::new(1_f32, style.color);
        job.append(&self.text, 0., style);
        for s in sections {
            let r = s.byte_range;
            if r.end > end {
                job.append(
                    &original[r.start.max(end)..r.end],
                    s.leading_space,
                    s.format,
                );
            }
        }
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        galley: Arc<Galley>,
        min_size: Vec2,
        size: f32,
    ) -> text_edit::TextEditOutput {
        let (_, rect) = ui.allocate_space(min_size.max(galley.size()));
        let response = ui
            .interact(rect, self.owner, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Text);
        ui.painter().galley(rect.min, galley.clone(), ink());
        crate::emoji::paint(ui.painter(), ui.ctx(), &galley, rect.min);
        let start = galley.from_ccursor(text::CCursor {
            index: self.range.start,
            prefer_next_row: true,
        });
        let end = galley.from_ccursor(text::CCursor::new(
            self.range.start + self.text.chars().count(),
        ));
        let mut anchor = caret_rect(ui.ctx(), &galley, &start, size).translate(rect.min.to_vec2());
        let caret = caret_rect(ui.ctx(), &galley, &end, size).translate(rect.min.to_vec2());
        if response.has_focus() {
            // Pin candidates to the first syllable, below all wrapped lines.
            anchor.max.y = anchor.bottom().max(caret.bottom()) + 3.;
            ui.output_mut(|o| {
                o.ime = Some(output::IMEOutput {
                    rect,
                    cursor_rect: anchor,
                });
            });
            if !ui.clip_rect().contains_rect(caret) {
                ui.scroll_to_rect(caret.expand(4.), None);
            }
            ui.painter().vline(
                caret.left(),
                caret.y_range(),
                ui.visuals().text_cursor.stroke,
            );
        }
        text_edit::TextEditOutput {
            response,
            galley,
            galley_pos: rect.min,
            text_clip_rect: rect,
            state: TextEdit::load_state(ui.ctx(), self.owner).unwrap_or_default(),
            cursor_range: None,
        }
    }
}

// A weak reference prevents reuse of stale UVs after a DPI or atlas change.
#[derive(Default)]
pub(super) struct LayoutKey {
    atlas: Weak<epaint::mutex::Mutex<epaint::TextureAtlas>>,
    size: f32,
    dark: bool,
    width: f32,
}
impl LayoutKey {
    pub fn new(ui: &Ui, size: f32, width: f32) -> Self {
        Self {
            size,
            width,
            dark: dark(),
            atlas: ui.fonts(|f| Arc::downgrade(&f.texture_atlas())),
        }
    }
}
impl PartialEq for LayoutKey {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
            && self.width == other.width
            && self.dark == other.dark
            && self.atlas.ptr_eq(&other.atlas)
    }
}

#[derive(Default)]
pub(super) struct LayoutCache {
    key: LayoutKey,
    galley: Option<Arc<Galley>>,
}
impl LayoutCache {
    pub fn get(
        &mut self,
        ui: &Ui,
        size: f32,
        width: f32,
        build: impl FnOnce() -> LayoutJob,
    ) -> Arc<Galley> {
        let key = LayoutKey::new(ui, size, width);
        if self.key == key {
            if let Some(g) = &self.galley {
                return g.clone();
            }
        }
        let g = layout(ui, build());
        self.key = key;
        self.galley = Some(g.clone());
        g
    }
}

// egui already protects ideographic stops. Supply the common full-width
// Chinese punctuation missing from its break rules, without altering the text.
pub(crate) fn layout(ui: &Ui, job: LayoutJob) -> Arc<Galley> {
    let mut galley = crate::math::layout(ui, job, |ui, job| crate::emoji::layout(ui, job, wrap));
    center_rows(&mut galley, ui.pixels_per_point());
    galley
}

// epaint puts explicit line-height leading below the font. Keep its row,
// selection, backgrounds and hit boxes intact. Move only ink and baselines,
// snapped to device pixels, so IME, emoji and carets follow the same shift.
fn center_rows(galley: &mut Arc<Galley>, scale: f32) {
    let g = Arc::make_mut(galley);
    g.mesh_bounds = Rect::NOTHING;
    for row in &mut g.rows {
        let vis = &mut row.visuals;
        let center = row.rect.center().y;
        let mut em = 0_f32;
        // One quad per visible glyph in epaint. Spaces have a baseline too,
        // but consume no vertices. Center fallback fonts independently.
        let mut quads = vis.mesh.vertices[vis.glyph_vertex_range.clone()]
            .as_chunks_mut::<4>()
            .0
            .iter_mut();
        for glyph in &mut row.glyphs {
            let mid = glyph.pos.y - glyph.font_impl_ascent + glyph.font_impl_height * 0.5;
            let size = g.job.sections[glyph.section_index as usize]
                .format
                .font_id
                .size;
            em = em.max(size);
            let dy = if size > 1. {
                ((center - mid) * scale).round() / scale
            } else {
                0.
            };
            glyph.pos.y += dy;
            if !glyph.uv_rect.is_nothing() {
                if let Some(quad) = quads.next() {
                    for v in quad {
                        v.pos.y += dy;
                    }
                }
            }
        }
        // Underlines are emitted at the row bottom, after the glyph quads.
        // Bring them close to the descenders, leaving strike-throughs alone.
        let inset = ((row.rect.height() * 0.5 - em * 0.64).max(0.) * scale).round() / scale;
        for v in &mut vis.mesh.vertices[vis.glyph_vertex_range.end..] {
            if v.pos.y > center + row.rect.height() * 0.25 {
                v.pos.y -= inset;
            }
        }
        vis.mesh_bounds = vis.mesh.calc_bounds();
        g.mesh_bounds = g.mesh_bounds.union(vis.mesh_bounds);
    }
}
fn wrap(ui: &Ui, job: LayoutJob) -> Arc<Galley> {
    let width = job.wrap.max_width;
    let mut g = ui.fonts(|f| f.layout_job(job));
    if !width.is_finite() || width < 60. {
        return g;
    }
    // Limit the number of additional layout passes even on unbroken input.
    for _ in 0..2 {
        let mut breaks = Vec::new();
        let mut offset = 0;
        let mut pending = false;
        for pair in g.rows.windows(2) {
            let row = &pair[0];
            offset += row.char_count_including_newline();
            if row.ends_with_newline {
                pending = false;
                continue;
            }
            if pending || row.glyphs.len() < 3 {
                continue;
            }
            let Some(first) = pair[1].glyphs.first() else {
                continue;
            };
            let prev = row.glyphs.last().unwrap().chr;
            let before = row.glyphs[row.glyphs.len() - 2].chr;
            if matches!(before, '\u{3400}'..='\u{9fff}')
                && ("（【《“‘「『".contains(prev)
                    || (matches!(prev, '\u{3400}'..='\u{9fff}')
                        && "，！？：；）”’％".contains(first.chr)))
            {
                breaks.push(offset - 1);
                pending = true;
            }
        }
        if breaks.is_empty() {
            break;
        }
        let mut next = (*g.job).clone();
        let mut chars = next.text.char_indices();
        let mut from = 0;
        let mut section = 0;
        for index in breaks {
            let Some((byte, _)) = chars.nth(index - from) else {
                break;
            };
            from = index + 1;
            while section < next.sections.len() && next.sections[section].byte_range.end <= byte {
                section += 1;
            }
            let Some(segment) = next.sections.get(section) else {
                break;
            };
            if segment.byte_range.start < byte {
                let mut tail = segment.clone();
                tail.byte_range.start = byte;
                next.sections[section].byte_range.end = byte;
                section += 1;
                next.sections.insert(section, tail);
            }
            // At the start of a wrapped row epaint subtracts the leading
            // indentation. This forces a soft break before the character.
            next.sections[section].leading_space = width + 1.;
        }
        g = ui.fonts(|f| f.layout_job(next));
    }
    g
}

// Keep native hit-testing and selection. IME and caret use the same text metrics.
pub(super) fn edit(
    ui: &mut Ui,
    widget: TextEdit<'_>,
    size: f32,
    show_hint: bool,
) -> egui::text_edit::TextEditOutput {
    let style = ui.visuals().text_cursor.clone();
    let cursor = &mut ui.visuals_mut().text_cursor;
    cursor.stroke = Stroke::NONE;
    cursor.blink = false;
    let out = widget.show(ui);
    ui.visuals_mut().text_cursor = style;
    crate::emoji::paint(ui.painter(), ui.ctx(), &out.galley, out.galley_pos);
    if show_hint && out.galley.text().is_empty() {
        let caret = caret_rect(ui.ctx(), &out.galley, &out.galley.end(), size);
        ui.painter().text(
            out.galley_pos + caret.center().to_vec2() + vec2(5., 0.),
            Align2::LEFT_CENTER,
            tr("开始写作…", "Start writing…"),
            font(size),
            palette([140, 150, 157], [138, 151, 161]),
        );
    }
    let Some(range) = out.cursor_range else {
        return out;
    };
    if !out.response.has_focus() || !ui.input(|i| i.focused) {
        return out;
    }
    // Before the first preedit event, a replacement starts at the leading
    // edge of the selection, regardless of which way the user dragged.
    let start = if range.is_empty() {
        range.primary
    } else {
        range.sorted_cursors()[0]
    };
    let caret = caret_rect(ui.ctx(), &out.galley, &start, size).translate(out.galley_pos.to_vec2());
    ui.output_mut(|o| {
        if let Some(ime) = &mut o.ime {
            ime.cursor_rect = caret;
        }
    });
    if !range.is_empty() || !ui.is_rect_visible(caret.expand(1.)) {
        return out;
    }
    let (time, restart) = ui.input(|i| {
        (
            i.time,
            i.pointer.any_pressed()
                || i.events
                    .iter()
                    .any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Ime(_))),
        )
    });
    let restart = restart || out.response.changed() || out.response.gained_focus();
    let elapsed = ui.ctx().data_mut(|d| {
        let key = Id::new("document-caret");
        let pos = range.primary.ccursor.index;
        let id = out.response.id;
        let state = d.get_temp_mut_or_insert_with(key, || (id, pos, time));
        if restart || state.0 != id || state.1 != pos {
            *state = (id, pos, time);
        }
        time - state.2
    });
    egui::text_selection::visuals::paint_text_cursor(ui, ui.painter(), caret, elapsed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_caret_does_not_jump_on_first_chinese_character() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        for scale in [1., 1.25, 1.5] {
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(Default::default(), |ctx| {
                for size in [13., 17., 28.] {
                    let rect = |s: &str| {
                        let mut job = LayoutJob::default();
                        job.append(s, 0., super::super::Face::default().style(size));
                        let mut g = ctx.fonts(|f| f.layout_job(job));
                        center_rows(&mut g, ctx.pixels_per_point());
                        caret_rect(ctx, &g, &g.end(), size)
                    };
                    let blank = rect("");
                    let first = rect("文");
                    assert!(
                        (blank.center().y - first.center().y).abs() <= 1.,
                        "{blank:?} {first:?}"
                    );
                    assert!((blank.height() - first.height()).abs() <= 1.);
                }
            });
        }
    }
    #[test]
    fn caret_follows_chinese_glyphs_at_both_sides_of_soft_wraps() {
        use epaint::text::cursor::RCursor;
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        for scale in [1., 1.25, 1.5] {
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(RawInput::default(), |ctx| {
                for (size, leading) in [(17., 1.82), (17., 1.55), (28., 1.52)] {
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = size * 5.5;
                    job.append(
                        "行尾光标位置测试中文换行",
                        0.,
                        TextFormat {
                            font_id: font(size),
                            line_height: Some(size * leading),
                            ..Default::default()
                        },
                    );
                    let mut g = ctx.fonts(|f| f.layout_job(job));
                    center_rows(&mut g, ctx.pixels_per_point());
                    assert!(g.rows.len() >= 2);
                    for (row, line) in g.rows.iter().enumerate() {
                        for column in [0, line.glyphs.len()] {
                            let cursor = g.from_rcursor(RCursor { row, column });
                            let caret = caret_rect(ctx, &g, &cursor, 17.);
                            let glyph = &line.glyphs[column.saturating_sub(1)];
                            let ink_mid =
                                glyph.pos.y + glyph.uv_rect.offset.y + glyph.uv_rect.size.y * 0.5;
                            assert!(
                                (caret.center().y - ink_mid).abs() <= size * 0.14,
                                "scale={scale}, caret={caret:?}, ink={ink_mid}"
                            );
                            assert_eq!(caret.left(), g.pos_from_cursor(&cursor).left());
                            assert!(caret.height() < line.rect.height());
                            assert!(
                                (caret.center().y - line.rect.center().y).abs()
                                    * ctx.pixels_per_point()
                                    <= 0.51
                            );
                            assert!((ink_mid - line.rect.center().y).abs() <= size * 0.1);
                        }
                    }
                }
            });
        }
    }
    #[test]
    fn chinese_wrap_preserves_character_indices_and_layout_cache() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut cache = LayoutCache::default();
                let text = "山川入画落笔，清风入怀。";
                let font = crate::theme::font(17.);
                let width =
                    ui.fonts(|f| {
                        f.layout_no_wrap("山川入画落笔".to_owned(), font.clone(), Color32::BLACK)
                    })
                    .size()
                    .x + 2.;
                let job =
                    || LayoutJob::simple(text.to_owned(), font.clone(), Color32::BLACK, width);
                let first = cache.get(ui, 17., width, job);
                assert_eq!(first.text(), text);
                assert_eq!(first.rows[1].glyphs[0].chr, '笔');
                assert_eq!(first.rows[1].glyphs[1].chr, '，');
                assert!(first.size().x <= width + 1.);
                for n in 0..=text.chars().count() {
                    let cursor = first.from_ccursor(egui::text::CCursor::new(n));
                    let pos = first.pos_from_cursor(&cursor);
                    assert_eq!(
                        first.cursor_from_pos(pos.center().to_vec2()).ccursor.index,
                        n
                    );
                }
                let same = cache.get(ui, 17., width, || panic!("unnecessary reflow"));
                assert!(Arc::ptr_eq(&first, &same));
                let wider = cache.get(ui, 17., width * 3., || {
                    LayoutJob::simple(text.to_owned(), font.clone(), Color32::BLACK, width * 3.)
                });
                assert_eq!(wider.rows.len(), 1);
            });
        });
    }
}
