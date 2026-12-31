//! A table occupies its actual height in the document galley. Only the focused
//! cell needs a TextEdit, the other cells reuse their measured text galleys.
use super::table::{physical, Grid};
use super::*;
use std::sync::Arc;
const PAD: Vec2 = vec2(9., 6.);
struct Cell {
    bytes: Span,
    preview: Option<Box<typography::Preview>>,
    rect: Rect,
    text: Arc<Galley>,
    head: bool,
    first: usize,
}
pub(super) struct Sheet {
    pub rows: Vec<(usize, f32)>,
    cells: Vec<Cell>,
    links: Arc<crate::links::Links>,
    pub height: f32,
}
// One measured copy per visible projection. Changing a cell replaces that
// projection. Cursor blinks and ordinary scrolling reuse the existing galleys.
#[derive(Default)]
pub(super) struct Measured {
    pub sheets: Vec<Sheet>,
    pub rows: Vec<(usize, f32)>,
}
impl Projection {
    pub(super) fn measure_tables(
        &mut self,
        ui: &Ui,
        src: &str,
        size: f32,
        query: &str,
        preview: Option<&typography::Preview>,
    ) -> Arc<Measured> {
        let width = ui.available_width();
        let key = typography::LayoutKey::new(ui, size, width);
        let cache = query.is_empty() && preview.is_none();
        if cache {
            if let Some((old, sheets)) = &self.measured {
                if *old == key {
                    return sheets.clone();
                }
            }
        }
        let selection =
            preview.map(|p| byte(&self.plain, p.range.start)..byte(&self.plain, p.range.end));
        let sheets: Vec<_> = (0..self.tables.len())
            .filter_map(|i| {
                Sheet::measure(
                    ui,
                    self,
                    src,
                    i,
                    size,
                    query,
                    preview.zip(selection.as_ref()),
                )
            })
            .collect();
        let rows = sheets.iter().flat_map(|s| s.rows.iter().copied()).collect();
        let measured = Arc::new(Measured { sheets, rows });
        if cache {
            self.measured = Some((key, measured.clone()));
        }
        measured
    }
}
impl Sheet {
    pub fn measure(
        ui: &Ui,
        view: &Projection,
        src: &str,
        index: usize,
        size: f32,
        query: &str,
        preview: Option<(&typography::Preview, &Span)>,
    ) -> Option<Self> {
        let raw = view.raw_tables[index].clone();
        let g = Grid::parse(src, raw, 0)?;
        let cw = ui.available_width() / g.cols as f32;
        let mut cells = vec![];
        let mut heights = vec![size * 1.55 + 2. * PAD.y; g.cells.len() - 1];
        let mut starts = vec![view.tables[index].start];
        for (n, _) in view.plain[view.tables[index].clone()].match_indices('\n') {
            starts.push(view.tables[index].start + n + 1)
        }
        if starts.len() < heights.len() {
            return None;
        }
        for r in 0..heights.len() {
            for (c, span) in g.cells[physical(r)].iter().enumerate() {
                let m = g.area(r, c);
                if (r, c) != (m.r, m.c) {
                    continue;
                }
                let raw = &src[span.clone()];
                // Keep user spaces between the two optional Markdown padding spaces.
                let lead = usize::from(raw.starts_with(' '));
                let trail = usize::from(raw.ends_with(' ') && raw.len() > lead);
                let bytes = view.to_view(span.start + lead)..view.to_view(span.end - trail);
                let w = cw * m.w as f32;
                let mut job = LayoutJob::default();
                job.wrap.max_width = (w - 2. * PAD.x).max(1.);
                let first = view.runs.partition_point(|(s, _)| s.end <= bytes.start);
                for (run, face) in &view.runs[first..] {
                    if run.start >= bytes.end {
                        break;
                    }
                    let s = &view.plain[run.start.max(bytes.start)..run.end.min(bytes.end)];
                    let mut style = face.style(size);
                    if face.math.is_some() && !query.is_empty() {
                        style.font_id = FontId::monospace(size * 0.94);
                    }
                    style.line_height = Some(size * 1.55);
                    let mut pos = 0;
                    if !query.is_empty() {
                        for (at, hit) in s.match_indices(query) {
                            job.append(&s[pos..at].replace('\u{2028}', "\n"), 0., style.clone());
                            let mut mark = style.clone();
                            mark.background = tint();
                            mark.color = blue();
                            job.append(hit, 0., mark);
                            pos = at + hit.len()
                        }
                    }
                    job.append(&s[pos..].replace('\u{2028}', "\n"), 0., style);
                }
                if bytes.is_empty() {
                    job.append("", 0., Face::default().style(size));
                }
                let local = preview
                    .filter(|(_, s)| bytes.start <= s.start && s.end <= bytes.end)
                    .map(|(p, _)| {
                        let offset = chars(&view.plain, bytes.start);
                        let mut local = p.clone();
                        local.range = p.range.start - offset..p.range.end - offset;
                        local.insert(&mut job, size);
                        Box::new(local)
                    });
                let text = typography::layout(ui, job);
                let need = text.size().y + 2. * PAD.y;
                if m.h == 1 {
                    heights[r] = heights[r].max(need)
                }
                cells.push((m, bytes, text, need, local));
            }
        }
        for (m, _, _, need, _) in &cells {
            if m.h > 1 {
                let have: f32 = heights[m.r..m.r + m.h].iter().sum();
                heights[m.r + m.h - 1] += (need - have).max(0.);
            }
        }
        let mut y = vec![0.];
        for h in &heights {
            y.push(y.last().unwrap() + h);
        }
        let mut last = 0;
        let mut first = 0;
        let cells = cells
            .into_iter()
            .map(|(m, bytes, text, _, preview)| Cell {
                preview,
                first: if view.links.is_empty() {
                    0
                } else {
                    first += view.plain[last..bytes.start].chars().count();
                    last = bytes.start;
                    first
                },
                bytes,
                text,
                head: m.r == 0,
                rect: Rect::from_min_max(
                    pos2(cw * m.c as f32, y[m.r]),
                    pos2(cw * (m.c + m.w) as f32, y[m.r + m.h]),
                ),
            })
            .collect();
        Some(Self {
            links: view.links.clone(),
            cells,
            rows: starts.into_iter().zip(heights).collect(),
            height: *y.last().unwrap(),
        })
    }
    pub fn contains(&self, view: &Projection, range: &Span) -> bool {
        let start = byte(&view.plain, range.start);
        let end = byte(&view.plain, range.end);
        self.cells
            .iter()
            .any(|c| c.bytes.start <= start && end <= c.bytes.end)
    }
    // Move to an adjacent visible cell only at a text boundary. For wrapped
    // lines, keep normal text-editor navigation until the first/last visual row.
    pub(super) fn arrow(&self, view: &Projection, at: usize, key: Key) -> Option<usize> {
        let cursor = byte(&view.plain, at);
        let cell = self
            .cells
            .iter()
            .find(|c| c.bytes.start <= cursor && cursor <= c.bytes.end)?;
        let n = at - chars(&view.plain, cell.bytes.start);
        let galley = &cell.text;
        let caret = galley.from_ccursor(CCursor::new(n));
        let point = galley.pos_from_cursor(&caret).center();
        let x = cell.rect.left() + PAD.x + point.x;
        let y = cell.rect.top() + PAD.y + point.y;
        let next = match key {
            Key::ArrowLeft if n == 0 => pos2(cell.rect.left() - 1., y),
            Key::ArrowRight if n == galley.text().chars().count() => {
                pos2(cell.rect.right() + 1., y)
            }
            Key::ArrowUp if caret.rcursor.row == 0 => pos2(x, cell.rect.top() - 1.),
            Key::ArrowDown if caret.rcursor.row + 1 == galley.rows.len() => {
                pos2(x, cell.rect.bottom() + 1.)
            }
            _ => return None,
        };
        let dest = self.cells.iter().find(|c| c.rect.contains(next))?;
        let local = match key {
            Key::ArrowLeft => dest.text.text().chars().count(),
            Key::ArrowRight => 0,
            _ => {
                dest.text
                    .cursor_from_pos(next - dest.rect.min - PAD)
                    .ccursor
                    .index
            }
        };
        Some(chars(&view.plain, dest.bytes.start) + local)
    }
    fn paint(
        &self,
        ui: &mut Ui,
        origin: Pos2,
        editing: Option<(&mut Live, &mut String, Id, bool, bool)>,
        size: f32,
    ) {
        let mut editing = editing;
        let mut activated = None;
        let mut selected = None;
        if let Some((live, _, _, _, _)) = editing.as_ref() {
            if editing
                .as_ref()
                .is_some_and(|(_, _, id, jump, _)| *jump || ui.memory(|m| m.has_focus(*id)))
            {
                selected = Some(
                    byte(live.text(), live.selection.start)..byte(live.text(), live.selection.end),
                );
            }
        }
        for (i, cell) in self.cells.iter().enumerate() {
            let rect = cell.rect.translate(origin.to_vec2());
            let active = selected
                .as_ref()
                .is_some_and(|s| cell.bytes.start <= s.start && s.end <= cell.bytes.end);
            if !active && !ui.is_rect_visible(rect) {
                continue;
            }
            let p = ui.painter();
            p.rect_filled(
                rect,
                0,
                if cell.head {
                    bg()
                } else if editing.is_some() && ui.rect_contains_pointer(rect) {
                    rail()
                } else {
                    paper()
                },
            );
            p.hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, line()));
            if editing.is_some() && (selected.is_some() || ui.rect_contains_pointer(rect)) {
                p.vline(rect.right(), rect.y_range(), Stroke::new(1_f32, line()));
            }
            let pos = rect.min + PAD;
            if !active {
                crate::emoji::paint(
                    &p.with_clip_rect(rect.intersect(ui.clip_rect())),
                    ui.ctx(),
                    &cell.text,
                    pos,
                );
                p.with_clip_rect(rect.intersect(ui.clip_rect())).galley(
                    pos,
                    cell.text.clone(),
                    ink(),
                );
                if let Some((_, _, id, _, _)) = &editing {
                    let response = ui
                        .interact(rect, id.with((self.rows[0].0, i)), Sense::click_and_drag())
                        .on_hover_cursor(CursorIcon::Text);
                    if response.is_pointer_button_down_on() || response.clicked() {
                        let point = response.interact_pointer_pos().unwrap_or(pos);
                        activated = Some((
                            cell.bytes.start,
                            cell.text.cursor_from_pos(point - pos).ccursor.index,
                        ));
                    }
                }
                if !self.links.is_empty() && ui.rect_contains_pointer(rect) {
                    crate::links::interact(ui, &cell.text, pos, &self.links, cell.first);
                }
                continue;
            }
            let Some((live, src, id, jump, search)) = editing.as_mut() else {
                continue;
            };
            p.rect_stroke(rect, 1, Stroke::new(1.5_f32, blue()), StrokeKind::Inside);
            let start = chars(live.text(), cell.bytes.start);
            if *jump {
                let mut state = TextEdit::load_state(ui.ctx(), *id).unwrap_or_default();
                restore_selection(
                    &mut state,
                    live.selection.start - start..live.selection.end - start,
                );
                state.set_undoer(Default::default());
                state.store(ui.ctx(), *id);
                if !*search {
                    ui.memory_mut(|m| m.request_focus(*id));
                }
            }
            let area = Rect::from_min_max(pos, rect.max - PAD);
            let mut child = ui.new_child(UiBuilder::new().max_rect(area));
            child.shrink_clip_rect(rect);
            if let Some(p) = &cell.preview {
                p.show(&mut child, cell.text.clone(), area.size(), size);
                continue;
            }
            let mut buf = cell.text.text().to_owned();
            let mut layout = |ui: &Ui, s: &str, w: f32| {
                if cell.text.text() == s {
                    return cell.text.clone();
                }
                let mut job = LayoutJob::default();
                job.wrap.max_width = w;
                job.append(
                    s,
                    0.,
                    Face {
                        bold: cell.head,
                        ..Default::default()
                    }
                    .style(size),
                );
                typography::layout(ui, job)
            };
            let widget = TextEdit::multiline(&mut buf)
                .id(*id)
                .frame(false)
                .margin(Margin::ZERO)
                .desired_width(area.width().max(1.))
                .min_size(area.size().max(Vec2::ZERO))
                .desired_rows(1)
                .lock_focus(true)
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                .font(font(size))
                .layouter(&mut layout);
            let mut out = typography::edit(&mut child, widget, size, false);
            if !out.response.changed() {
                crate::links::interact(
                    &child,
                    &out.galley,
                    out.galley_pos,
                    &self.links,
                    cell.first,
                );
            }
            if let Some(c) = out.cursor_range {
                if *jump || out.response.changed() {
                    let r = out
                        .galley
                        .pos_from_cursor(&c.primary)
                        .translate(out.galley_pos.to_vec2());
                    ui.scroll_to_rect(r.expand(10.), None);
                }
                if buf != cell.text.text() {
                    let mut next = live.text().to_owned();
                    next.replace_range(cell.bytes.clone(), &buf.replace('\n', "\u{2028}"));
                    live.reconcile(src, &next, start + c.primary.ccursor.index);
                    out.state.set_undoer(Default::default());
                    out.state.store(ui.ctx(), *id);
                    return;
                }
                if out.response.has_focus() {
                    let range = c.as_sorted_char_range();
                    live.selection = start + range.start..start + range.end;
                }
            }
        }
        if let (Some((offset, n)), Some((live, _, _, _, _))) = (activated, editing) {
            let at = chars(live.text(), offset) + n;
            live.selection = at..at;
            live.target = Some(at..at);
            ui.ctx().request_repaint();
        }
    }
}
impl Live {
    pub fn read_table(&self, ui: &mut Ui, src: &str, offset: usize, size: f32) -> bool {
        let Ok(i) = self
            .view
            .raw_tables
            .binary_search_by_key(&offset, |t| t.start)
        else {
            return false;
        };
        let width = ui.available_width();
        let Some(sheet) = Sheet::measure(ui, &self.view, src, i, size, "", None) else {
            return false;
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, sheet.height), Sense::hover());
        sheet.paint(ui, rect.min, None, size);
        true
    }
    pub(super) fn paint_sheets(
        &mut self,
        ui: &mut Ui,
        src: &mut String,
        sheets: &[Sheet],
        origin: impl Fn(usize) -> Option<Pos2>,
        jump: bool,
        options: ViewOptions<'_>,
    ) {
        let id = options.cell_id();
        let search = options.find.is_some();
        let size = options.size;
        for sheet in sheets {
            let index = chars(self.text(), sheet.rows[0].0);
            let Some(pos) = origin(index) else { continue };
            let changed = std::mem::take(&mut self.changed);
            sheet.paint(
                ui,
                pos,
                if options.locked {
                    None
                } else {
                    Some((self, src, id, jump, search))
                },
                size,
            );
            if self.changed {
                break;
            }
            self.changed = changed;
        }
    }
}
