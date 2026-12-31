//! Bound layout and text-edit state to the viewport. The document owns the
//! exact Markdown; chunks are disposable projections with stable history IDs.
use super::*;
use crate::{markdown::Pictures, Mode};
use std::path::Path;

const THRESHOLD: usize = 48 * 1024;
const TARGET: usize = 6 * 1024;
const MAX: usize = 12 * 1024;

struct Section {
    start: usize,
    height: f32,
    lines: usize,
    chars: usize,
    cached: Option<Box<(String, Live)>>,
}
impl Section {
    fn new(start: usize, s: &str) -> Self {
        Self {
            start,
            height: 0.,
            lines: s.as_bytes().iter().filter(|&&v| v == b'\n').count(),
            chars: s.chars().count(),
            cached: None,
        }
    }
}
#[derive(Default)]
pub struct Sections {
    parts: Vec<Section>,
    heights: HeightIndex,
    active: usize,
    local: String,
    width: f32,
    size: f32,
    scroll_to: Option<usize>,
    raw: bool,
    visible: Span,
    pub first_visible: usize,
}
// Fenwick tree over estimated/measured section heights. Locating the viewport
// and correcting a measured height both stay logarithmic near the end of a book.
#[derive(Default)]
struct HeightIndex(Vec<f64>);
impl HeightIndex {
    fn rebuild(&mut self, parts: &[Section]) {
        self.0.clear();
        self.0.resize(parts.len() + 1, 0.);
        for (n, part) in parts.iter().enumerate() {
            let i = n + 1;
            self.0[i] += f64::from(part.height);
            let parent = i + i.isolate_lowest_one();
            if parent < self.0.len() {
                self.0[parent] += self.0[i];
            }
        }
    }
    fn adjust(&mut self, part: usize, old: f32, new: f32) {
        let mut i = part + 1;
        while i < self.0.len() {
            self.0[i] += f64::from(new) - f64::from(old);
            i += i.isolate_lowest_one();
        }
    }
    fn top(&self, mut i: usize) -> f32 {
        let mut sum = 0.;
        while i > 0 {
            sum += self.0[i];
            i &= i - 1;
        }
        sum as f32
    }
    fn at(&self, offset: f32) -> (usize, f32) {
        let mut i = 0;
        let mut sum = 0.;
        let mut step = self.0.len().next_power_of_two() >> 1;
        while step > 0 {
            let next = i + step;
            if next < self.0.len() - 1 && sum + self.0[next] <= f64::from(offset) {
                i = next;
                sum += self.0[next];
            }
            step >>= 1;
        }
        (i, sum as f32)
    }
}
fn cut(src: &str) -> usize {
    if src.len() <= TARGET {
        return src.len();
    }
    let limit = src.floor_char_boundary(MAX.min(src.len()));
    let mut offset = 0;
    let mut last = 0;
    let mut fence = None;
    for row in src[..limit].split_inclusive('\n') {
        let t = row.trim_start();
        let mark = if t.trim_end() == "$$" {
            Some('$')
        } else if t.starts_with("```") {
            Some('`')
        } else if t.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(c) = mark {
            if fence == Some(c) {
                fence = None
            } else if fence.is_none() {
                fence = Some(c)
            }
        }
        offset += row.len();
        if row.ends_with('\n')
            && fence.is_none()
            && (t.is_empty() || (!row.contains('|') && src[offset..].starts_with("# ")))
        {
            if offset >= TARGET {
                return offset;
            }
            last = offset;
        }
    }
    if limit == src.len() {
        return limit;
    }
    if last > TARGET / 2 {
        return last;
    }
    if let Some(i) = src[..limit].rfind('\n').filter(|n| *n > TARGET / 2) {
        return i + 1;
    }
    limit
}
impl Sections {
    pub fn open(src: &str) -> (Self, Live) {
        if src.len() <= THRESHOLD {
            return (Self::default(), Live::new(src));
        }
        let mut parts = vec![];
        let mut start = 0;
        while start < src.len() {
            let n = cut(&src[start..]);
            parts.push(Section::new(start, &src[start..start + n]));
            start += n;
        }
        let local = src[..parts[1].start].to_owned();
        let live = Live::new(&local);
        (
            Self {
                parts,
                local,
                ..Default::default()
            },
            live,
        )
    }
    pub fn enabled(&self) -> bool {
        !self.parts.is_empty()
    }
    fn bounds(&self, i: usize, len: usize) -> Span {
        self.parts[i].start..self.parts.get(i + 1).map_or(len, |p| p.start)
    }
    fn activate(&mut self, live: &mut Live, src: &str, i: usize) {
        if self.active == i {
            return;
        }
        let (next, mut replacement) =
            self.parts[i].cached.take().map(|b| *b).unwrap_or_else(|| {
                let raw = &src[self.bounds(i, src.len())];
                (
                    raw.to_owned(),
                    Live {
                        part: i,
                        raw: self.raw,
                        view: Live::project(raw, self.raw),
                        ..Default::default()
                    },
                )
            });
        std::mem::swap(&mut replacement.undo, &mut live.undo);
        std::mem::swap(&mut replacement.redo, &mut live.redo);
        std::mem::swap(&mut replacement.budget, &mut live.budget);
        let old = std::mem::replace(live, replacement);
        let text = std::mem::replace(&mut self.local, next);
        if self.visible.contains(&self.active) {
            self.parts[self.active].cached = Some(Box::new((text, old)));
        }
        self.active = i;
    }
    // Only join when a selection crosses a real layout boundary. Keep stable
    // source offsets for the remaining sections and bound the active TextEdit.
    fn join(&mut self, live: &mut Live, src: &str, left: usize) -> bool {
        let right = left + 1;
        if right >= self.parts.len() || !(left..=right).contains(&self.active) {
            return false;
        }
        let start = self.parts[left].start;
        let end = self.bounds(right, src.len()).end;
        if end - start > THRESHOLD {
            return false;
        }
        let prefix = self.parts[right].start - start;
        let raw = &src[start..end];
        let view = Live::project(raw, self.raw);
        let source_base = if self.active == right { prefix } else { 0 };
        let map = |char_index: usize| {
            let offset = live.view.to_source(byte(live.text(), char_index), true) + source_base;
            chars(&view.plain, view.to_view(offset))
        };
        live.selection = map(live.selection.start)..map(live.selection.end);
        // Walk history from the present in both directions. A right-hand edit
        // depends on the left length at the moment that edit is applied.
        let rebase = |d: &mut Delta, len: &mut usize, undo: bool| {
            if d.part == left {
                let (from, to) = if undo {
                    (&d.new, &d.old)
                } else {
                    (&d.old, &d.new)
                };
                *len = *len - from.len() + to.len();
            } else if d.part == right {
                d.part = left;
                d.at += *len;
            } else if d.part > right {
                d.part -= 1;
            }
        };
        let mut len = prefix;
        for d in live.undo.iter_mut().rev() {
            rebase(d, &mut len, true);
        }
        len = prefix;
        for d in live.redo.iter_mut().rev() {
            rebase(d, &mut len, false);
        }
        live.part = left;
        live.view = view;
        live.layout_cache = Default::default();
        live.typing_inside = None;
        self.active = left;
        self.local = raw.to_owned();
        let height = self.parts[left].height + self.parts[right].height;
        self.parts.remove(right);
        self.parts[left] = Section::new(start, raw);
        self.parts[left].height = height;
        for section in &mut self.parts[right..] {
            section.cached = None;
        }
        self.heights.rebuild(&self.parts);
        true
    }

    fn extend_selection(&mut self, ui: &Ui, live: &mut Live, src: &str, serial: u64, origin: Pos2) {
        if live.target.is_some() || self.scroll_to.is_some() {
            return;
        }
        let ctx = ui.ctx();
        let old_id = Id::new(("live", self.serial(serial)));
        if !ctx.memory(|m| m.has_focus(old_id)) {
            return;
        }
        let drag =
            ctx.is_being_dragged(old_id) && ui.input(|i| i.focused && i.pointer.primary_down());
        if self.raw && !drag {
            return;
        }
        let top = origin.y + self.heights.top(self.active);
        let bottom = top + self.parts[self.active].height;
        let direction = ui.input(|i| {
            if drag {
                let y = i.pointer.interact_pos()?.y;
                if y < top {
                    return Some(false);
                }
                if y >= bottom {
                    return Some(true);
                }
            } else if i.modifiers.shift
                || i.events
                    .iter()
                    .any(|e| matches!(e,Event::Key{pressed:true,modifiers,..} if modifiers.shift))
            {
                if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                    return Some(false);
                }
                if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown) {
                    return Some(true);
                }
            }
            None
        });
        let Some(forward) = direction else { return };
        let Some(mut state) = TextEdit::load_state(ctx, old_id) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let primary = range.primary.index;
        if !drag {
            let at = byte(live.text(), primary);
            let near = if forward {
                live.text()[at..].trim_end_matches('\n').lines().count() <= 1
            } else {
                !live.text()[..at].contains('\n')
            };
            if !near {
                return;
            }
        }
        let Some(left) = (if forward {
            Some(self.active)
        } else {
            self.active.checked_sub(1)
        }) else {
            return;
        };
        let reverse = primary < range.secondary.index;
        if !self.join(live, src, left) {
            return;
        }
        for n in std::mem::take(&mut self.visible) {
            if n < self.parts.len() {
                self.evict(ui, n, serial);
            }
        }
        let id = Id::new(("live", self.serial(serial)));
        let mut joined = super::directed(live.selection.clone(), reverse);
        joined.primary.prefer_next_row = range.primary.prefer_next_row;
        joined.secondary.prefer_next_row = range.secondary.prefer_next_row;
        state.cursor.set_char_range(Some(joined));
        state.set_undoer(Default::default());
        state.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        if drag && old_id != id {
            ctx.set_dragged_id(id);
        }
    }
    fn commit(&mut self, src: &mut String) {
        let range = self.bounds(self.active, src.len());
        if src[range.clone()] == self.local {
            return;
        }
        let delta = self.local.len() as isize - range.len() as isize;
        src.replace_range(range, &self.local);
        if delta != 0 {
            for p in &mut self.parts[self.active + 1..] {
                p.start = p.start.saturating_add_signed(delta)
            }
        }
        let p = &mut self.parts[self.active];
        p.lines = self.local.matches('\n').count();
        p.chars = self.local.chars().count();
    }
    pub fn edit(
        &mut self,
        live: &mut Live,
        src: &mut String,
        op: impl FnOnce(&mut Live, &mut String),
    ) {
        if !self.enabled() {
            op(live, src);
            return;
        }
        op(live, &mut self.local);
        self.commit(src);
    }
    pub fn history(&mut self, live: &mut Live, src: &mut String, undo: bool) {
        let target = if undo {
            live.undo.back()
        } else {
            live.redo.last()
        }
        .map(|d| d.part);
        if let Some(i) = target.filter(|_| self.enabled()) {
            self.activate(live, src, i);
            self.scroll_to = Some(i)
        }
        self.edit(live, src, |l, s| l.history(s, undo));
    }
    pub fn goto(&mut self, live: &mut Live, src: &str, at: usize, len: usize) {
        if !self.enabled() {
            live.goto(at);
            return;
        }
        let i = self
            .parts
            .partition_point(|p| p.start <= at)
            .saturating_sub(1);
        self.activate(live, src, i);
        let a = self
            .local
            .floor_char_boundary((at - self.parts[i].start).min(self.local.len()));
        let b = self
            .local
            .floor_char_boundary((a + len).min(self.local.len()));
        live.target = Some(live.visible_offset(a)..live.visible_offset(b));
        self.scroll_to = Some(i);
    }
    pub fn mode(&mut self, live: &mut Live, raw: bool) {
        if !self.enabled() || self.raw == raw {
            return;
        }
        let at = live.caret_source();
        self.raw = raw;
        live.raw = raw;
        live.view = Live::project(&self.local, raw);
        live.layout_cache = Default::default();
        live.typing_inside = None;
        let pos = live.visible_offset(at);
        live.selection = pos..pos;
        for p in &mut self.parts {
            p.cached = None
        }
        self.width = 0.;
        self.scroll_to = Some(self.active);
        live.target = Some(live.selection.clone());
    }
    pub fn boundary(&mut self, live: &mut Live, src: &str, ctx: &Context, serial: u64) {
        if !self.enabled() {
            return;
        }
        let key = Self::key(serial, self.active);
        if !ctx.memory(|m| m.has_focus(Id::new(("live", key)))) || !live.selection.is_empty() {
            return;
        }
        let forward = self.active + 1 < self.parts.len()
            && live.selection.start == live.text().chars().count();
        let back = self.active > 0 && live.selection.start == 0;
        let next = ctx.input_mut(|i| {
            if forward
                && (i.consume_key(Modifiers::NONE, Key::ArrowRight)
                    || i.consume_key(Modifiers::NONE, Key::ArrowDown))
            {
                Some(self.active + 1)
            } else if back
                && (i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || i.consume_key(Modifiers::NONE, Key::ArrowUp))
            {
                Some(self.active - 1)
            } else {
                None
            }
        });
        if let Some(i) = next {
            self.activate(live, src, i);
            let at = if back {
                live.text().trim_end_matches('\n').chars().count()
            } else {
                0
            };
            live.target = Some(at..at);
            self.scroll_to = Some(i);
        }
    }
    fn key(serial: u64, i: usize) -> u64 {
        (serial << 32) | (1 << 31) | i as u64
    }
    pub fn serial(&self, serial: u64) -> u64 {
        if self.enabled() {
            Self::key(serial, self.active)
        } else {
            serial
        }
    }
    fn evict(&mut self, ui: &Ui, i: usize, serial: u64) {
        self.parts[i].cached = None;
        ui.ctx().data_mut(|d| {
            for key in ["live", "cell"] {
                d.remove::<egui::text_edit::TextEditState>(Id::new((
                    key,
                    Self::key(serial, i) ^ (1 << 63),
                )));
                d.remove::<egui::text_edit::TextEditState>(Id::new((key, Self::key(serial, i))));
            }
        });
    }
    fn resize(&mut self, width: f32, size: f32) {
        if self.width == width && self.size == size {
            return;
        }
        self.width = width;
        self.size = size;
        let columns = (width / size).max(1.);
        for p in &mut self.parts {
            let wrapped = p.chars as f32 / columns;
            p.height = (wrapped + p.lines as f32 * 0.62)
                .max(p.lines as f32 * 0.86)
                .max(1.)
                * size
                * 1.82;
        }
        self.heights.rebuild(&self.parts);
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        live: &mut Live,
        src: &mut String,
        frame: FrameData<'_>,
    ) -> bool {
        let FrameData {
            options,
            images,
            dir,
            mode,
        } = frame;
        let mut options = options;
        options.compact = true;
        options.locked = mode == Mode::Read;
        let serial = options.serial;
        let split = mode == Mode::Split;
        let width = if split {
            (ui.available_width() - 24.) * 0.5
        } else {
            ui.available_width()
        };
        self.resize(width, options.size);
        let origin = ui.next_widget_position();
        if !options.locked && options.find.is_none() {
            self.extend_selection(ui, live, src, serial, origin);
        }
        let top = (ui.clip_rect().top() - origin.y).max(0.);
        let bottom = ui.clip_rect().bottom() - origin.y;
        let (mut start, mut y) = self.heights.at(top);
        self.first_visible = self.parts[start].start;
        let jump = self
            .scroll_to
            .take()
            .or_else(|| live.target.as_ref().map(|_| self.active));
        if let Some(i) = jump.filter(|&n| n != start) {
            start = i;
            y = self.heights.top(i);
        }
        let mut i = start;
        let mut changed = false;
        while i < self.parts.len() && (y < bottom + 40. || i == start) {
            let rect = Rect::from_min_size(
                origin + vec2(0., y),
                vec2(width, self.parts[i].height.max(20.)),
            );
            let key = Self::key(serial, i);
            options.serial = key;
            let is_click = ui.rect_contains_pointer(rect)
                && ui.input(|v| v.pointer.primary_pressed() || v.pointer.secondary_pressed());
            if is_click && !options.locked {
                self.activate(live, src, i)
            }
            let mut sub = ui.new_child(UiBuilder::new().id_salt(key).max_rect(rect));
            sub.spacing_mut().item_spacing.y = 0.;
            let range = self.bounds(i, src.len());
            let current = i == self.active;
            let last = i + 1 == self.parts.len();
            let (buf, l) = if current {
                (&mut self.local, &mut *live)
            } else {
                let cached = self.parts[i].cached.get_or_insert_with(|| {
                    let raw = &src[range.clone()];
                    Box::new((
                        raw.to_owned(),
                        Live {
                            raw: self.raw,
                            part: i,
                            view: Live::project(raw, self.raw),
                            ..Default::default()
                        },
                    ))
                });
                (&mut cached.0, &mut cached.1)
            };
            let edited = l.draw(&mut sub, buf, options, images, dir);
            let mut height = sub.min_rect().height().max(options.size);
            if !split && buf.ends_with('\n') && !last {
                height = (height - options.size).max(options.size)
            }
            if split {
                let mut preview = Live::new(buf);
                let mut aside = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect.translate(vec2(width + 24., 0.)))
                        .id_salt(("preview", key)),
                );
                preview.draw(
                    &mut aside,
                    buf,
                    ViewOptions {
                        locked: true,
                        serial: key ^ (1 << 63),
                        ..options
                    },
                    images,
                    dir,
                );
                height = height.max(aside.min_rect().height());
            }
            if edited
                || ui.memory(|m| {
                    m.has_focus(Id::new(("live", key))) || m.has_focus(options.cell_id())
                })
                || l.target.is_some()
            {
                if !current {
                    let pending = l.undo.pop_back();
                    self.activate(live, src, i);
                    if let Some(d) = pending {
                        live.budget += d.cost();
                        live.undo.push_back(d);
                        live.redo.clear()
                    }
                }
                if edited {
                    self.commit(src);
                    changed = true;
                }
            }
            if self.parts[i].height != height {
                self.heights.adjust(i, self.parts[i].height, height);
                self.parts[i].height = height;
            }
            y += height;
            i += 1;
            if jump.is_some() && (y < top || y > bottom) {
                break;
            }
        }
        for n in self.visible.clone() {
            if n < start || n >= i {
                self.evict(ui, n, serial)
            }
        }
        // Formatting actions with no current selection must not affect an
        // invisible paragraph after a long scroll.
        self.visible = start..i;
        if !self.visible.contains(&self.active) && !options.locked {
            self.activate(live, src, start);
            live.selection = 0..0;
            live.typing_inside = None;
        }
        let total = self.heights.top(self.parts.len());
        ui.allocate_space(vec2(ui.available_width(), total));
        changed
    }
}

pub struct FrameData<'a> {
    pub options: ViewOptions<'a>,
    pub images: &'a mut Pictures,
    pub dir: Option<&'a Path>,
    pub mode: Mode,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joining_sections_rebases_both_history_stacks() {
        let pieces = ["一段\n\n", "第二段\n\n", "三段"];
        let mut src = pieces.concat();
        let mut start = 0;
        let mut sections = Sections {
            local: pieces[0].into(),
            parts: pieces
                .iter()
                .map(|p| {
                    let part = Section::new(start, p);
                    start += p.len();
                    part
                })
                .collect(),
            ..Default::default()
        };
        let mut live = Live::new(pieces[0]);
        let mut versions = vec![src.clone()];
        for (i, value) in [
            (1, "乙"),
            (2, "三"),
            (0, "左"),
            (1, "右"),
            (0, "甲"),
            (2, "尾"),
        ] {
            sections.activate(&mut live, &src, i);
            sections.edit(&mut live, &mut src, |l, s| {
                l.patch(s, 0..0, value, value.len()..value.len())
            });
            versions.push(src.clone());
        }
        for _ in 0..3 {
            sections.history(&mut live, &mut src, true);
        }
        sections.activate(&mut live, &src, 1);
        assert!(sections.join(&mut live, &src, 0));
        for expected in &versions[4..] {
            sections.history(&mut live, &mut src, false);
            assert_eq!(&src, expected);
        }
        for expected in versions[..6].iter().rev() {
            sections.history(&mut live, &mut src, true);
            assert_eq!(&src, expected);
        }
        for expected in &versions[1..] {
            sections.history(&mut live, &mut src, false);
            assert_eq!(&src, expected);
        }
    }

    #[test]
    fn real_drag_across_sections_formats_in_both_directions() {
        for backwards in [false, true] {
            let a = "甲乙丙丁\n\n";
            let b = "春夏秋冬\n\n";
            let original = format!("{a}{b}");
            let mut src = original.clone();
            let mut sections = Sections {
                parts: vec![Section::new(0, a), Section::new(a.len(), b)],
                local: a.into(),
                ..Default::default()
            };
            let mut live = Live::new(a);
            let ctx = Context::default();
            crate::theme::setup(&ctx);
            let mut images = Pictures::default();
            let mut frame =
                |events: Vec<Event>, sections: &mut Sections, live: &mut Live, src: &mut String| {
                    let _ = ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                sections.draw(
                                    ui,
                                    live,
                                    src,
                                    FrameData {
                                        options: ViewOptions {
                                            size: 17.,
                                            serial: 12,
                                            compact: true,
                                            locked: false,
                                            find: None,
                                        },
                                        images: &mut images,
                                        dir: None,
                                        mode: Mode::Live,
                                    },
                                );
                            });
                        },
                    );
                };
            frame(vec![], &mut sections, &mut live, &mut src);
            let top = pos2(25., 21.);
            let bottom = pos2(57., sections.heights.top(1) + 21.);
            let (from, to) = if backwards {
                (bottom, top)
            } else {
                (top, bottom)
            };
            let mouse = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for events in [
                vec![Event::PointerMoved(from)],
                vec![mouse(from, true)],
                vec![Event::PointerMoved(to)],
                vec![Event::PointerMoved(to)],
                vec![mouse(to, false)],
            ] {
                frame(events, &mut sections, &mut live, &mut src);
            }
            assert_eq!(sections.parts.len(), 1, "backwards={backwards}");
            assert!(
                live.selection.start < 4 && live.selection.end > 6,
                "{:?} backwards={backwards}",
                live.selection
            );
            let selected = live.selection.clone();
            sections.edit(&mut live, &mut src, |l, s| l.format(s, "**", "**", ""));
            frame(vec![], &mut sections, &mut live, &mut src);
            assert_eq!(live.selection, selected);
            let state = TextEdit::load_state(&ctx, Id::new(("live", sections.serial(12)))).unwrap();
            let range = state.cursor.char_range().unwrap();
            assert_eq!(range.primary.index < range.secondary.index, backwards);
            assert_eq!(src.matches("**").count(), 4);
            sections.history(&mut live, &mut src, true);
            assert_eq!(src, original);
        }
    }

    #[test]
    fn viewport_index_matches_scan_after_reflow() {
        for count in [1, 2, 3, 17, 256, 257] {
            let mut parts: Vec<_> = (0..count).map(|i| Section::new(i, "")).collect();
            for (i, p) in parts.iter_mut().enumerate() {
                p.height = 10. + i as f32;
            }
            let mut index = HeightIndex::default();
            index.rebuild(&parts);
            let mut y = 0.;
            for (i, p) in parts.iter().enumerate() {
                assert_eq!(index.at(y), (i, y));
                assert_eq!(index.top(i), y);
                let h = p.height + 0.5;
                index.adjust(i, p.height, h);
                assert_eq!(index.at(y + h - 0.25), (i, y));
                y += h;
            }
            assert_eq!(index.top(count), y);
            assert_eq!(index.at(y + 8.).0, count - 1);
        }
    }
    #[test]
    fn ebook_anchors_across_sections_survive_save_and_reopen() {
        let mut source = String::new();
        let mut expected = String::new();
        for i in 0..120 {
            let body = format!("第{i}章\n\n{}\n\n", "正文".repeat(90));
            source.push_str(&format!("<a id=\"chapter-{i}\"></a>\n\n## {body}"));
            expected.push_str(&body);
        }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("chapters.md");
        std::fs::write(&path, &source).unwrap();
        let mut doc = crate::Document::load(&path).unwrap();
        let (sections, _) = Sections::open(&doc.text);
        assert!(sections.enabled());
        let mut text = String::new();
        for i in 0..sections.parts.len() {
            let raw = &doc.text[sections.bounds(i, doc.text.len())];
            text.push_str(Live::new(raw).text());
        }
        assert_eq!(text, expected);
        doc.text.push_str("尾声");
        doc.save(&path).unwrap();
        let reopened = crate::Document::load(&path).unwrap();
        assert_eq!(reopened.text, source + "尾声");
    }
    #[test]
    fn large_unbroken_paragraph_preserves_utf8() {
        let src = "文🌱，".repeat(20000);
        let (sections, _) = Sections::open(&src);
        let mut all = String::new();
        for i in 0..sections.parts.len() {
            let text = &src[sections.bounds(i, src.len())];
            assert!(!text.is_empty() && text.len() <= MAX);
            all.push_str(text);
        }
        assert!(all == src);
    }
    #[test]
    fn large_cut_respects_fenced_blank_lines() {
        let prefix = "行\n".repeat(TARGET / 4);
        let block = format!("{prefix}~~~\n代码\n\n代码\n~~~\n\n");
        assert_eq!(cut(&format!("{block}结尾")), block.len());
    }
}
