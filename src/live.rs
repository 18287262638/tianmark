//! A styled editing surface over the original Markdown. Keep unchanged syntax verbatim.
use crate::marks;
use crate::theme::*;
mod formula;
mod inline;
pub mod long;
mod nesting;
mod sheet;
mod table;
pub(crate) mod typography;
use egui::{
    text::{CCursor, CCursorRange, LayoutJob},
    *,
};
use pulldown_cmark::{CodeBlockKind, Event as Md, Parser, Tag};
use std::ops::Range;
type Span = Range<usize>;

#[derive(Clone, Copy)]
pub struct ViewOptions<'a> {
    pub size: f32,
    pub serial: u64,
    pub compact: bool,
    pub locked: bool,
    // Some with an empty query means the find field is still active.
    pub find: Option<(&'a str, usize)>,
}
impl ViewOptions<'_> {
    fn cell_id(self) -> Id {
        Id::new(("cell", self.serial))
    }
}

#[derive(Clone, Copy, Default)]
struct Face {
    level: u8,
    bold: bool,
    italic: bool,
    strike: bool,
    link: bool,
    code: bool,
    quote: bool,
    marker: bool,
    highlight: Option<u8>,
    math: Option<bool>,
    math_source: bool,
    comment: bool,
}
impl Face {
    fn style(self, size: f32) -> TextFormat {
        let large = self.level > 0 || self.bold;
        let h = size
            * match self.level {
                1 => 1.86,
                2 => 1.38,
                3 => 1.18,
                _ => 1.,
            };
        let color = if self.comment {
            muted()
        } else if self.marker || self.link || self.code {
            blue()
        } else if large {
            ink()
        } else if self.quote {
            gray()
        } else {
            body_color()
        };
        TextFormat {
            font_id: if let Some(display) = self.math {
                FontId::new(h, crate::math::family(display))
            } else if self.code || self.math_source {
                FontId::monospace(size * 0.94)
            } else if large {
                bold(h)
            } else {
                font(h)
            },
            color,
            line_height: Some(h * if self.level > 0 { 1.52 } else { 1.82 }),
            italics: self.italic,
            background: if let Some(n) = self.highlight {
                marks::color(n as usize)
            } else if self.code || self.math_source {
                tint()
            } else {
                Color32::TRANSPARENT
            },
            strikethrough: if self.strike {
                Stroke::new(1_f32, gray())
            } else {
                Stroke::NONE
            },
            underline: if self.link {
                Stroke::new(1_f32, blue())
            } else {
                Stroke::NONE
            },
            ..Default::default()
        }
    }
}

#[derive(Default)]
struct Projection {
    plain: String,
    links: std::sync::Arc<crate::links::Links>,
    rules: Vec<usize>,
    // Byte offsets on the two sides of each hidden or replaced Markdown token.
    changes: Vec<(Span, Span)>,
    pairs: Vec<(Span, Span)>,
    formulas: Vec<Span>,
    editing_formula: Option<Span>,
    fenced: Vec<Span>,
    anchors: Vec<Span>,
    runs: Vec<(Span, Face)>,
    tasks: Vec<(usize, usize)>,
    tables: Vec<Span>,
    raw_tables: Vec<Span>,
    measured: Option<(typography::LayoutKey, std::sync::Arc<sheet::Measured>)>,
    pictures: Vec<(usize, String)>,
}
fn directed(range: Span, backwards: bool) -> CCursorRange {
    let a = CCursor::new(range.start);
    let b = CCursor::new(range.end);
    if backwards {
        CCursorRange::two(b, a)
    } else {
        CCursorRange::two(a, b)
    }
}
fn restore_selection(state: &mut text_edit::TextEditState, range: Span) {
    // A single character boundary may be the end of one visual line or
    // the start of the next. Keep both affinities and the active end.
    let current = state.cursor.char_range().filter(|c| {
        let a = c.primary.index;
        let b = c.secondary.index;
        (a.min(b)..a.max(b)) == range
    });
    state
        .cursor
        .set_char_range(Some(current.unwrap_or_else(|| directed(range, false))));
}
fn byte(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |x| x.0)
}
fn chars(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}
fn prefix(line: &str) -> &str {
    let count = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&count)
        && (line[count..].starts_with(". ") || line[count..].starts_with(") "))
    {
        return &line[..count + 2];
    }
    let n = line.bytes().take_while(|c| *c == b'#').count();
    if (1..=6).contains(&n) && line[n..].starts_with(' ') {
        return &line[..=n];
    }
    for p in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "> ", "- ", "* ", "+ ",
    ] {
        if line.starts_with(p) {
            return p;
        }
    }
    ""
}

impl Projection {
    fn parse(source: &str) -> Self {
        Self::parse_at(source, None)
    }
    fn parse_at(source: &str, active: Option<usize>) -> Self {
        let mut model = Self::default();
        // Events may nest. Sweep their boundaries once to combine inline styles.
        #[derive(Clone, Copy)]
        enum Kind {
            Heading(u8),
            Bold,
            Italic,
            Strike,
            Link,
            Code,
            Quote,
            Mark,
            Highlight(u8),
            Math,
            Display,
            MathSource,
            Comment,
        }
        let mut styles = Vec::new();
        let mut urls = Vec::new();
        let mut protected_end = 0;
        let mut tokens = Vec::<(Span, &str)>::new();
        let mut fenced = Vec::new();
        let mut html = Vec::<(Span, Kind, &str)>::new();
        let mut tables = Vec::new();
        let mut pictures = Vec::new();
        let input = crate::markdown::cjk_input(source);
        for (ev, span) in Parser::new_ext(&input, crate::markdown::options()).into_offset_iter() {
            let s = &source[span.clone()];
            let a = span.start;
            let b = span.end;
            let mut marks = None;
            match &ev {
                Md::Start(Tag::Link { dest_url, .. }) => {
                    protected_end = b;
                    if crate::links::web(dest_url) {
                        urls.push((span.clone(), std::sync::Arc::from(dest_url.as_ref())));
                    }
                }
                Md::Start(Tag::Image { .. } | Tag::CodeBlock(_)) => {
                    protected_end = protected_end.max(b)
                }
                Md::Text(_) if a >= protected_end => {
                    for (range, part) in marks::parts(s) {
                        let start = a + range.start;
                        let end = a + range.end;
                        match part {
                            marks::Part::Comment => {
                                tokens.push((start..start + 2, ""));
                                tokens.push((end - 2..end, ""));
                                model.pairs.push((start..end, start + 2..end - 2));
                                styles.push((start..end, Kind::Comment));
                            }
                            marks::Part::Link => {
                                styles.push((start..end, Kind::Link));
                                urls.push((start..end, std::sync::Arc::from(&s[range])));
                            }
                        }
                    }
                }
                _ => {}
            }
            let kind = match ev {
                Md::Start(Tag::Heading { level, .. }) => Some(Kind::Heading(level as u8)),
                Md::Start(Tag::Strong) => {
                    marks = Some((2, 2));
                    Some(Kind::Bold)
                }
                Md::Start(Tag::Emphasis) => {
                    marks = Some((1, 1));
                    Some(Kind::Italic)
                }
                Md::Start(Tag::Strikethrough) => {
                    let n = if s.starts_with("~~") { 2 } else { 1 };
                    marks = Some((n, n));
                    Some(Kind::Strike)
                }
                Md::Start(Tag::Image { dest_url, .. })
                    if (a == 0 || source[..a].ends_with('\n'))
                        && (b == source.len() || source[b..].starts_with('\n')) =>
                {
                    pictures.push((a, dest_url.to_string()));
                    tokens.push((a..b, "　"));
                    None
                }
                Md::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                    let left = if s.starts_with("![") { 2 } else { 1 };
                    if s.starts_with('[') || left == 2 {
                        if let Some(end) = s
                            .rfind("](")
                            .or_else(|| s.rfind("]["))
                            .or_else(|| s.rfind(']'))
                        {
                            marks = Some((left, s.len() - end));
                        }
                    }
                    Some(Kind::Link)
                }
                Md::Rule => {
                    // Preserve the original marker, including its exact length and spacing.
                    let end = a + s.trim_end_matches(['\r', '\n']).len();
                    if end > a {
                        model.rules.push(a);
                        tokens.push((a..end, "\u{200b}"));
                    }
                    None
                }
                Md::InlineMath(_) | Md::DisplayMath(_) => {
                    let display = s.starts_with("$$");
                    let n = if display { 2 } else { 1 };
                    model.formulas.push(span.clone());
                    if active == Some(a) {
                        model.editing_formula = Some(span.clone());
                        Some(Kind::MathSource)
                    } else {
                        // One visual row per equation. Retain one scalar per
                        // soft break so cursor/clipboard offsets stay stable.
                        for (i, _) in s.match_indices('\n') {
                            tokens.push((a + i..a + i + 1, "\u{2028}"));
                        }
                        marks = Some((n, n));
                        Some(if display { Kind::Display } else { Kind::Math })
                    }
                }
                Md::Code(_) => {
                    let n = s.bytes().take_while(|c| *c == 96).count();
                    marks = Some((n, n));
                    Some(Kind::Code)
                }
                Md::Start(Tag::CodeBlock(k)) => {
                    fenced.push(span.clone());
                    if matches!(k, CodeBlockKind::Fenced(_)) {
                        if let Some(first) = s.find('\n') {
                            tokens.push((a..a + first + 1, ""));
                            let cut = s.trim_end_matches('\n');
                            if let Some(last) = cut.rfind('\n') {
                                let end = cut[last + 1..].trim();
                                if end.starts_with("```") || end.starts_with("~~~") {
                                    tokens.push((a + last + 1..a + cut.len(), ""));
                                }
                            }
                        }
                    }
                    Some(Kind::Code)
                }
                Md::Start(Tag::Table(_)) => {
                    tables.push(span.clone());
                    if let Some(grid) = table::Grid::parse(source, span.clone(), a) {
                        for m in &grid.merges {
                            let cell = &grid.cells[table::physical(m.r)][m.c];
                            let v = &source[cell.clone()];
                            let start = cell.start + v.len() - v.trim_start().len();
                            let len = table::marker(v.trim_start()).unwrap().2;
                            tokens.push((start..start + len, ""));
                        }
                    }
                    let mut pos = a;
                    for (index, row) in s.split_inclusive('\n').enumerate() {
                        if index == 1 {
                            tokens.push((pos..pos + row.len(), ""));
                        } else {
                            let content = row.trim_end();
                            for (idx, _) in content.match_indices('|') {
                                if content[..idx]
                                    .bytes()
                                    .rev()
                                    .take_while(|v| *v == b'\\')
                                    .count()
                                    % 2
                                    == 1
                                {
                                    tokens.push((pos + idx - 1..pos + idx + 1, "|"));
                                    continue;
                                }
                                let edge =
                                    idx + 1 == content.len() || content[..idx].trim().is_empty();
                                tokens
                                    .push((pos + idx..pos + idx + 1, if edge { "" } else { "\t" }));
                            }
                        }
                        pos += row.len();
                    }
                    None
                }
                Md::InlineHtml(_)
                    if matches!(s, "<br>" | "<br/>" | "<br />")
                        && tables.last().is_some_and(|r| r.contains(&a)) =>
                {
                    tokens.push((span.clone(), "\u{2028}"));
                    None
                }
                Md::InlineHtml(_) => {
                    if let Some(anchor) = crate::markdown::anchor_span(source, &span) {
                        tokens.push((anchor.clone(), ""));
                        model.anchors.push(anchor);
                        continue;
                    }
                    match s {
                        "<strong>" => html.push((span.clone(), Kind::Bold, "</strong>")),
                        "<em>" => html.push((span.clone(), Kind::Italic, "</em>")),
                        "<del>" => html.push((span.clone(), Kind::Strike, "</del>")),
                        _ if let Some(n) = marks::OPEN.iter().position(|tag| *tag == s) => {
                            html.push((span.clone(), Kind::Highlight(n as u8), "</mark>"))
                        }
                        _ if html.last().is_some_and(|(_, _, end)| *end == s) => {
                            let (start, k, _) = html.pop().unwrap();
                            if !source[start.end..a].contains('\n') {
                                model.pairs.push((start.start..b, start.end..a));
                                styles.push((start.start..b, k));
                                tokens.push((start, ""));
                                tokens.push((span.clone(), ""));
                            }
                        }
                        _ => (),
                    }
                    None
                }
                Md::Start(Tag::TableHead) => Some(Kind::Bold),
                Md::Start(Tag::BlockQuote(_)) => Some(Kind::Quote),
                _ => None,
            };
            if let Some(k) = kind {
                styles.push((span.clone(), k));
            }
            if let Some((l, r)) = marks {
                if l + r < s.len() && l > 0 {
                    tokens.push((a..a + l, ""));
                    tokens.push((b - r..b, ""));
                    model.pairs.push((a..b, a + l..b - r));
                }
            }
        }
        let mut start = 0;
        for line in source.split_inclusive('\n') {
            let body = line.trim_start_matches(' ');
            let at = start + line.len() - body.len();
            start += line.len();
            if fenced
                .get(fenced.partition_point(|s| s.end <= at))
                .is_some_and(|s| s.contains(&at))
            {
                continue;
            }
            if model
                .formulas
                .get(model.formulas.partition_point(|s| s.end <= at))
                .is_some_and(|s| s.contains(&at))
            {
                continue;
            }
            let base = start - line.len();
            for span in nesting::markers(line) {
                let p = &line[span.clone()];
                let token = base + span.start..base + span.end;
                let symbol = if p.starts_with('#') {
                    if line[span.end..].trim().is_empty() {
                        styles.push((token.start..start, Kind::Heading((p.len() - 1) as u8)));
                    }
                    ""
                } else if p.starts_with('>') {
                    "▍ "
                } else if p.contains('[') {
                    if p.contains("[ ]") {
                        "□ "
                    } else {
                        "☑ "
                    }
                } else if p.as_bytes()[0].is_ascii_digit() {
                    styles.push((token, Kind::Mark));
                    continue;
                } else {
                    "• "
                };
                if !symbol.is_empty() {
                    styles.push((token.clone(), Kind::Mark));
                }
                tokens.push((token, symbol));
            }
        }
        model.fenced = fenced;
        model.pairs.sort_by_key(|p| p.0.start);
        tokens.sort_by_key(|t| t.0.start);
        let mut pos = 0;
        for (token, replacement) in tokens {
            if token.start < pos {
                continue;
            }
            model.plain.push_str(&source[pos..token.start]);
            let from = model.plain.len();
            if matches!(replacement, "□ " | "☑ ") {
                model.tasks.push((from, token.start + 3));
            }
            model.plain.push_str(replacement);
            pos = token.end;
            model.changes.push((token, from..model.plain.len()));
        }
        model.plain.push_str(&source[pos..]);
        // Convert sorted source bytes once. Cell separators and emoji each
        // occupy one character even when the measurement job substitutes them.
        let mut last_byte = 0;
        let mut last_char = 0;
        for (span, url) in urls {
            let start = model.to_view(span.start);
            let end = model.to_view(span.end);
            if start < last_byte || start >= end {
                continue;
            }
            let from = last_char + model.plain[last_byte..start].chars().count();
            last_char = from + model.plain[start..end].chars().count();
            std::sync::Arc::make_mut(&mut model.links).push((from..last_char, url));
            last_byte = end;
        }
        model.raw_tables = tables.clone();
        model.tables = tables
            .into_iter()
            .map(|s| model.to_view(s.start)..model.to_view(s.end))
            .collect();
        let mut last = 0;
        let mut count = 0;
        for source in std::mem::take(&mut model.rules) {
            let offset = model.to_view(source);
            count += model.plain[last..offset].chars().count();
            model.rules.push(count);
            last = offset;
        }
        model.pictures = pictures
            .into_iter()
            .map(|(i, s)| (model.to_view(i), s))
            .collect();
        let mut edges = Vec::new();
        for (span, k) in styles {
            let slot = match k {
                Kind::Heading(n) => n,
                Kind::Bold => 7,
                Kind::Italic => 8,
                Kind::Strike => 9,
                Kind::Link => 10,
                Kind::Code => 11,
                Kind::Quote => 12,
                Kind::Mark => 13,
                Kind::Math => 14,
                Kind::Display => 16 + marks::OPEN.len() as u8,
                Kind::MathSource => 17 + marks::OPEN.len() as u8,
                Kind::Comment => 15,
                Kind::Highlight(n) => 16 + n,
            };
            edges.push((model.to_view(span.start), slot, 1i32));
            edges.push((model.to_view(span.end), slot, -1));
        }
        edges.push((model.plain.len(), 0, 0));
        edges.sort_unstable();
        let mut flags = [0i32; 18 + marks::OPEN.len()];
        let mut last = 0;
        for (at, k, d) in edges {
            if at > last {
                model.runs.push((
                    last..at,
                    Face {
                        level: (1..=6).find(|&i| flags[i] > 0).unwrap_or(0) as u8,
                        bold: flags[7] > 0,
                        italic: flags[8] > 0,
                        strike: flags[9] > 0,
                        link: flags[10] > 0,
                        code: flags[11] > 0,
                        quote: flags[12] > 0,
                        marker: flags[13] > 0,
                        math: (flags[14] > 0 || flags[16 + marks::OPEN.len()] > 0)
                            .then_some(flags[14] == 0),
                        math_source: flags[17 + marks::OPEN.len()] > 0,
                        comment: flags[15] > 0,
                        highlight: flags[16..16 + marks::OPEN.len()]
                            .iter()
                            .position(|f| *f > 0)
                            .map(|n| n as u8),
                    },
                ));
            }
            flags[k as usize] += d;
            last = at;
        }
        model
    }
    fn to_view(&self, pos: usize) -> usize {
        let n = self.changes.partition_point(|(src, _)| src.start < pos);
        if n == 0 {
            return pos;
        }
        let (s, v) = &self.changes[n - 1];
        if pos < s.end {
            return v.start;
        }
        v.end + (pos - s.end)
    }
    fn to_source(&self, pos: usize, right: bool) -> usize {
        let n = self.changes.partition_point(|(_, view)| {
            view.start < pos || (right && view.start == pos && view.is_empty())
        });
        if n == 0 {
            return pos;
        }
        let (s, v) = &self.changes[n - 1];
        if pos < v.end {
            return if right { s.end } else { s.start };
        }
        s.end + (pos - v.end)
    }
    fn selection(&self, range: Span) -> Span {
        let start = self.to_source(byte(&self.plain, range.start), true);
        let end = self.to_source(byte(&self.plain, range.end), false);
        start..end.max(start)
    }
    fn layout(
        &self,
        rows: &[(usize, f32)],
        src: &str,
        width: f32,
        options: ViewOptions<'_>,
        pictures: &[(usize, Vec2, Option<TextureId>)],
    ) -> LayoutJob {
        let size = options.size;
        let (query, current) = options.find.unwrap_or_default();
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        let mut hit = 0;
        if src != self.plain {
            let mut preview = LayoutJob::default();
            preview.wrap.max_width = width;
            for (range, face) in &self.runs {
                if range.start >= src.len() {
                    break;
                }
                let end = range.end.min(src.len());
                if src.is_char_boundary(range.start)
                    && src.is_char_boundary(end)
                    && preview.text.len() == range.start
                {
                    preview.append(
                        &src[range.start..end],
                        0.,
                        Face {
                            math: None,
                            ..*face
                        }
                        .style(size),
                    );
                }
            }
            preview.append(&src[preview.text.len()..], 0., Face::default().style(size));
            return preview;
        }
        if src.is_empty() {
            job.append(src, 0., Face::default().style(size));
            return job;
        }
        let mut offset = 0;
        let mut run = 0;
        for line in src.split_inclusive('\n') {
            let end = offset + line.len();
            let picture = pictures
                .binary_search_by_key(&offset, |p| p.0)
                .ok()
                .map(|i| pictures[i].1);
            if let Ok(idx) = rows.binary_search_by_key(&offset, |r| r.0) {
                let placeholder: String = line
                    .chars()
                    .map(|c| if c == '\n' { c } else { '\u{200b}' })
                    .collect();
                let style = TextFormat {
                    font_id: font(1.),
                    line_height: Some(rows[idx].1),
                    color: Color32::TRANSPARENT,
                    ..Default::default()
                };
                job.append(&placeholder, 0., style);
                offset = end;
                run = self.runs.partition_point(|(r, _)| r.end <= offset);
                hit += if query.is_empty() {
                    0
                } else {
                    line.matches(query).count()
                };
                continue;
            }
            while offset < end {
                let (span, face) = &self.runs[run];
                let until = span.end.min(end);
                let text = &src[offset..until];
                offset = until;
                if offset == span.end {
                    run += 1;
                }
                let mut style = face.style(size);
                if face.math.is_some() && !query.is_empty() {
                    style.font_id = FontId::monospace(size * 0.94);
                }
                if face.quote && face.marker && text.starts_with('▍') {
                    style.color = blue().gamma_multiply(0.64);
                }
                if let Some(dim) = picture {
                    style.line_height = Some(dim.y + 12.);
                }
                if line == "\n" {
                    style.line_height = Some(size * 0.82);
                }
                let mut start = 0;
                if !query.is_empty() {
                    for (n, m) in text.match_indices(query) {
                        job.append(&text[start..n], 0., style.clone());
                        let mut found = style.clone();
                        found.background = if hit == current {
                            palette([255, 207, 97], [144, 93, 22])
                        } else {
                            palette([255, 238, 168], [96, 75, 22])
                        };
                        job.append(m, 0., found);
                        hit += 1;
                        start = n + m.len();
                    }
                }
                job.append(&text[start..], 0., style);
            }
        }
        job
    }
}

// Store edits, not complete copies of the document.
struct Delta {
    at: usize,
    part: usize,
    old: String,
    new: String,
}
impl Delta {
    fn cost(&self) -> usize {
        self.old.len() + self.new.len()
    }
}
#[derive(Default)]
pub struct Live {
    part: usize,
    raw: bool,
    view: Projection,
    layout_cache: typography::LayoutCache,
    pub selection: Span,
    pub target: Option<Span>,
    reveal: Option<usize>,
    undo: std::collections::VecDeque<Delta>,
    redo: Vec<Delta>,
    budget: usize,
    // At a hidden closing delimiter the same visible caret can be inside or outside.
    typing_inside: Option<usize>,
    pub url: Option<String>,
    changed: bool,
}
impl Live {
    pub fn insert_block(&mut self, src: &mut String, body: &str) {
        let cursor = self.view.selection(self.selection.clone()).start;
        let cursor = self.grid(src).map_or(cursor, |g| g.span.end);
        let at = src[cursor..].find('\n').map_or(src.len(), |n| cursor + n);
        let gap = if at == 0 || src[..at].ends_with("\n\n") {
            ""
        } else if src[..at].ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let block = format!("{gap}{body}\n\n");
        let pos = at + block.len();
        self.patch(src, at..at, &block, pos..pos);
    }
    fn project(src: &str, raw: bool) -> Projection {
        if raw {
            Projection {
                plain: src.to_owned(),
                ..Default::default()
            }
        } else {
            Projection::parse(src)
        }
    }
    pub fn caret_source(&self) -> usize {
        self.view.selection(self.selection.clone()).start
    }
    pub fn new(src: &str) -> Self {
        Self {
            view: Projection::parse(src),
            ..Default::default()
        }
    }
    pub fn text(&self) -> &str {
        &self.view.plain
    }
    pub fn visible_offset(&self, offset: usize) -> usize {
        chars(self.text(), self.view.to_view(offset))
    }
    pub fn goto(&mut self, byte: usize) {
        let at = chars(self.text(), self.view.to_view(byte));
        self.target = Some(at..at);
    }
    // Outline and reading shortcuts should scroll without entering edit mode.
    pub fn reveal_only(&mut self) {
        self.reveal = self.target.take().map(|range| range.start);
    }
    fn update(&mut self, src: &str, caret: Span) {
        self.typing_inside = None;
        self.view = if let Some(span) = &self.view.editing_formula {
            Projection::parse_at(src, Some(span.start))
        } else {
            Self::project(src, self.raw)
        };
        self.layout_cache = Default::default();
        let pos = |n| chars(self.text(), self.view.to_view(n));
        self.selection = pos(caret.start)..pos(caret.end);
        self.target = Some(self.selection.clone());
        self.changed = true;
    }
    fn patch(&mut self, src: &mut String, range: Span, text: &str, caret: Span) {
        if &src[range.clone()] == text {
            return;
        }
        let delta = Delta {
            part: self.part,
            at: range.start,
            old: src[range.clone()].into(),
            new: text.into(),
        };
        self.redo.clear();
        self.budget += delta.cost();
        self.undo.push_back(delta);
        while self.budget > 4 * 1024 * 1024 || self.undo.len() > 512 {
            self.budget -= self.undo.pop_front().unwrap().cost();
        }
        src.replace_range(range, text);
        self.update(src, caret);
    }
    pub fn history(&mut self, src: &mut String, undo: bool) {
        let Some(d) = (if undo {
            self.undo.pop_back()
        } else {
            self.redo.pop()
        }) else {
            return;
        };
        let (old, new) = if undo {
            (&d.new, &d.old)
        } else {
            (&d.old, &d.new)
        };
        let at = d.at + new.len();
        src.replace_range(d.at..d.at + old.len(), new);
        if undo {
            self.budget -= d.cost();
            self.redo.push(d)
        } else {
            self.budget += d.cost();
            self.undo.push_back(d)
        }
        self.update(src, at..at);
    }
    pub fn format(&mut self, src: &mut String, open: &str, close: &str, hint: &str) {
        if self.selection.is_empty()
            && self
                .typing_inside
                .is_some_and(|i| src[i..].starts_with(close))
            && !close.is_empty()
        {
            self.typing_inside = None;
            self.target = Some(self.selection.clone());
            return;
        }
        let range = self.view.selection(self.selection.clone());
        let (a, b) = (range.start, range.end);
        if close.is_empty() {
            self.block_format(src, open);
            return;
        }
        if !self.selection.is_empty() {
            self.format_selection(src, open, close);
            return;
        }
        if let Some((outer, inner)) = self.view.pairs.iter().find(|(o, i)| {
            a >= i.start
                && b <= i.end
                && &src[o.start..i.start] == open
                && (&src[i.end..o.end] == close || open == "[")
        }) {
            let at = outer.start;
            let text = src[inner.clone()].to_string();
            self.patch(src, outer.clone(), &text, at..at + text.len());
            return;
        }
        let balanced = self.balanced(a..b);
        let (a, b) = (balanced.start, balanced.end);
        let content = if a == b { hint } else { &src[a..b] };
        let start = a + open.len();
        self.patch(
            src,
            a..b,
            &format!("{open}{content}{close}"),
            start..start + content.len(),
        );
    }
    pub fn replace_selected(&mut self, src: &mut String, value: &str, grid: bool) {
        if grid && !self.raw && value.contains('\t') && self.paste_grid(src, value) {
            return;
        }
        let mut next = self.text().to_owned();
        let range = self.selection.clone();
        next.replace_range(byte(&next, range.start)..byte(&next, range.end), value);
        self.reconcile(src, &next, range.start + value.chars().count());
    }
    // Compute the smallest replacement, constrained by the post-edit caret.
    // Without the caret, deleting one of two identical adjacent words is ambiguous.
    fn reconcile(&mut self, src: &mut String, next: &str, caret: usize) {
        let prev = self.text();
        let stop = byte(next, caret);
        let left = prev
            .chars()
            .zip(next[..stop].chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let tail = prev[left..]
            .chars()
            .rev()
            .zip(next[stop..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let end = prev.len() - tail;
        let mut a = self.view.to_source(left, true);
        let mut b = self.view.to_source(end, false).max(a);
        let mut insert = next[left..next.len() - tail].to_owned();
        if self.raw {
            self.patch(src, a..b, &insert, stop..stop);
            return;
        }
        if self
            .view
            .tables
            .iter()
            .any(|r| r.contains(&left) && end <= r.end)
        {
            // With tight pipes, the hidden trailing pipe shares the end-of-cell caret.
            if left == end
                && a > 0
                && src[..a].ends_with('|')
                && (src.len() == a || src[a..].starts_with('\n'))
            {
                a -= 1;
                b = a;
            }
            if prev[left..end].contains(['\t', '\n']) && !(left == 0 && end == prev.len()) {
                let pos = chars(prev, left);
                self.target = Some(pos..pos);
                self.changed = true;
                return;
            }
            insert = insert
                .replace('|', "\\|")
                .replace(['\n', '\u{2028}'], "<br>")
                .replace('\t', " ");
        }
        if left == end && !insert.starts_with(char::is_whitespace) {
            if let Some(at) = self.typing_inside.filter(|i| self.view.to_view(*i) == left) {
                a = at;
                b = at;
            }
        }
        // Backspace over a generated bullet removes its whole Markdown prefix.
        for (s, v) in &self.view.changes {
            if !v.is_empty() && left < v.end && end > v.start {
                a = a.min(s.start);
                b = b.max(s.end);
            }
        }
        if left == 0 && end == prev.len() && end > 0 && (insert.is_empty() || prev.contains('\n')) {
            a = 0;
            b = src.len();
        }
        // Keep delimiter pairs balanced when a selection crosses only one boundary.
        let mut before = String::new();
        let mut after = String::new();
        for (outer, inner) in self.view.pairs.iter().rev() {
            if insert.is_empty() && a <= inner.start && b >= inner.end {
                a = a.min(outer.start);
                b = b.max(outer.end);
            } else if a < inner.start && b > inner.start && b <= inner.end {
                after.insert_str(0, &src[outer.start..inner.start]);
            } else if a >= inner.start && a < inner.end && b > inner.end {
                before.push_str(&src[inner.end..outer.end]);
            }
        }
        if insert == "\n" && a == b {
            let line = src[..a].rfind('\n').map_or(0, |n| n + 1);
            // Close and reopen inline runs around a new list item or paragraph.
            for (outer, inner) in self.view.pairs.iter().rev() {
                if inner.start < a && a < inner.end {
                    before.push_str(&src[inner.end..outer.end]);
                    after.insert_str(0, &src[outer.start..inner.start]);
                }
            }
            if let Some((len, continuation)) = nesting::next_prefix(&src[line..]) {
                if a == line + len {
                    let markers = nesting::markers(&src[line..]);
                    a = line + markers.last().unwrap().start;
                    insert.clear();
                } else {
                    insert.push_str(&continuation);
                }
            }
        }
        let cursor = a
            + before.len()
            + insert.len()
            + if insert.starts_with('\n') {
                after.len()
            } else {
                0
            };
        self.patch(
            src,
            a..b,
            &format!("{before}{insert}{after}"),
            cursor..cursor,
        );
        if !insert.is_empty() && self.view.pairs.iter().any(|(_, i)| i.end == cursor) {
            self.typing_inside = Some(cursor);
        }
    }
    fn strip_prefix(&mut self, src: &mut String) -> bool {
        if !self.selection.is_empty() {
            return false;
        }
        let at = self.view.selection(self.selection.clone()).start;
        let line = src[..at].rfind('\n').map_or(0, |i| i + 1);
        let marker = prefix(&src[line..]);
        if marker.is_empty() || self.view.to_view(line + marker.len()) != self.view.to_view(at) {
            return false;
        }
        self.patch(src, line..line + marker.len(), "", line..line);
        true
    }
    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui, src: &mut String, serial: u64) -> bool {
        self.draw(
            ui,
            src,
            ViewOptions {
                size: 17.,
                serial,
                compact: false,
                locked: false,
                find: None,
            },
            &mut Default::default(),
            None,
        )
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        src: &mut String,
        options: ViewOptions<'_>,
        images: &mut crate::markdown::Pictures,
        dir: Option<&std::path::Path>,
    ) -> bool {
        let size = options.size;
        let search = options.find.is_some();
        let (query, _) = options.find.unwrap_or_default();
        let id = Id::new(("live", options.serial));
        if ui.input(|i| {
            i.pointer.any_pressed()
                || i.key_pressed(Key::ArrowLeft)
                || i.key_pressed(Key::ArrowRight)
                || i.key_pressed(Key::ArrowDown)
                || i.key_pressed(Key::ArrowUp)
        }) {
            self.typing_inside = None;
        }
        let cell_id = options.cell_id();
        let focused = ui.memory(|m| m.has_focus(id) || m.has_focus(cell_id));
        let focused = focused && !options.locked && !self.raw;
        if focused {
            self.formula_enter(ui, src);
        }
        if focused && ui.memory(|m| m.has_focus(cell_id)) {
            let paste = ui.input(|i| {
                i.events.iter().enumerate().find_map(|(n, e)| match e {
                    Event::Paste(text) if text.contains('\t') => Some((n, text.clone())),
                    _ => None,
                })
            });
            if let Some((n, text)) = paste {
                if self.paste_grid(src, &text) {
                    ui.input_mut(|i| {
                        i.events.remove(n);
                    });
                }
            }
        }
        if focused && self.table_index().is_some() {
            let op = ui.input_mut(|i| {
                if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    Some(table::Op::Prev)
                } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                    Some(table::Op::Next)
                } else if i.events.iter().any(|e|matches!(e,Event::Key{key:Key::Enter,modifiers,pressed:true,..} if modifiers.shift)){
                    None
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    Some(table::Op::Down)
                } else {
                    None
                }
            });
            if let Some(op) = op {
                self.table_op(src, op);
            }
        } else if focused && self.list_line(src) {
            if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
                self.block_format(src, "outdent");
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                self.block_format(src, "indent");
            }
        }
        if focused
            && ui.input(|i| i.key_pressed(Key::Backspace) && i.modifiers.is_none())
            && self.in_table(src).is_none()
            && self.strip_prefix(src)
        {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace));
        }
        let preview = typography::Preview::current(ui.ctx(), id, self.selection.clone());
        let cell_preview = typography::Preview::current(ui.ctx(), cell_id, self.selection.clone());
        let measured = (!self.view.tables.is_empty()).then(|| {
            self.view
                .measure_tables(ui, src, size, query, cell_preview.as_ref())
        });
        let sheets = measured.as_ref().map_or(&[][..], |v| v.sheets.as_slice());
        let rows = measured.as_ref().map_or(&[][..], |v| v.rows.as_slice());
        if focused
            && self.target.is_none()
            && self.selection.is_empty()
            && ui.memory(|m| m.has_focus(cell_id))
        {
            for key in [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ] {
                if ui.input(|i| i.modifiers.is_none() && i.key_pressed(key)) {
                    if let Some(at) = sheets
                        .iter()
                        .find_map(|sheet| sheet.arrow(&self.view, self.selection.start, key))
                    {
                        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                            self.target = Some(at..at);
                            break;
                        }
                    }
                }
            }
        }
        if self.reveal.is_some() {
            ui.memory_mut(|m| {
                m.surrender_focus(id);
                m.surrender_focus(cell_id);
            });
        }
        let mut jump = self.target.take();
        let cell_jump = jump
            .as_ref()
            .is_some_and(|s| sheets.iter().any(|g| g.contains(&self.view, s)));
        if cell_jump {
            self.selection = jump.take().unwrap();
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        if let Some(range) = jump.as_ref() {
            restore_selection(&mut state, range.clone());
            if !search && !options.locked {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        state.store(ui.ctx(), id);
        let pictures: Vec<_> = self
            .view
            .pictures
            .iter()
            .map(|(offset, url)| {
                if url.contains("://") {
                    (*offset, images.remote.size(url, ui.available_width()), None)
                } else if let Some(texture) = images.get(ui.ctx(), dir, url) {
                    let dims = texture.size_vec2();
                    (
                        *offset,
                        dims * (ui.available_width() / dims.x).min(380. / dims.y).min(1.),
                        Some(texture.id()),
                    )
                } else {
                    (*offset, vec2(160., 28.), None)
                }
            })
            .collect();
        let mut plain = self.view.plain.clone();
        let mut layout = |ui: &Ui, s: &str, width: f32| {
            if preview.is_none()
                && cell_preview.is_none()
                && !self.raw
                && !search
                && pictures.is_empty()
                && s == self.view.plain
            {
                return self.layout_cache.get(ui, size, width, || {
                    self.view.layout(rows, s, width, options, &pictures)
                });
            }
            let mut job = if self.raw {
                crate::editor::source_layout(s, width, size, query, options.find.map_or(0, |x| x.1))
            } else {
                self.view.layout(rows, s, width, options, &pictures)
            };
            if let Some(p) = &preview {
                p.insert(&mut job, size);
            }
            if self.raw {
                ui.fonts(|f| f.layout_job(job))
            } else {
                typography::layout(ui, job)
            }
        };
        let min_size = vec2(
            ui.available_width(),
            if options.compact {
                0.
            } else {
                ui.available_height().clamp(100., 480.)
            },
        );
        let mut out = if let Some(p) = &preview {
            let galley = layout(ui, &plain, min_size.x.max(24.));
            p.show(ui, galley, min_size, size)
        } else {
            let widget = TextEdit::multiline(&mut plain)
                .lock_focus(true)
                .interactive(!options.locked)
                .id(id)
                .frame(false)
                .margin(Margin::ZERO)
                .layouter(&mut layout)
                .font(font(size))
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .min_size(min_size);
            typography::edit(ui, widget, size, !options.compact && !options.locked)
        };
        if let Some(index) = self.reveal.take() {
            self.selection = index..index;
            let pos = out
                .galley
                .pos_from_cursor(&out.galley.from_ccursor(CCursor::new(index)))
                .translate(out.galley_pos.to_vec2());
            ui.scroll_to_rect(pos.expand(6.), Some(Align::Min));
        }
        let cursor = out
            .cursor_range
            .or_else(|| out.state.cursor.range(&out.galley));
        let edit = plain != self.view.plain;
        if let Some(range) = cursor.filter(|_| {
            preview.is_none() && !cell_jump && (out.response.has_focus() || jump.is_some() || edit)
        }) {
            self.selection = range.as_sorted_char_range();
            if jump.is_some() || edit {
                let r = out
                    .galley
                    .pos_from_cursor(&range.primary)
                    .translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect(
                    r.expand(8.),
                    if search { Some(Align::Center) } else { None },
                );
            }
            if edit {
                let original = self.selection.clone();
                self.reconcile(src, &plain, range.primary.ccursor.index);
                if self.view.plain == plain {
                    self.target = None;
                    self.selection = original;
                }
                out.state.set_undoer(Default::default());
                out.state.clone().store(ui.ctx(), id);
            }
        }
        if !edit {
            if preview.is_none() {
                crate::links::interact(ui, &out.galley, out.galley_pos, &self.view.links, 0);
            }
            // Decorations use original character offsets. Move them with
            // the temporary text and hide any replaced by the composition.
            let position = |index| {
                let i = preview.as_ref().map_or(Some(index), |p| p.map(index))?;
                Some(
                    out.galley
                        .pos_from_cursor(&out.galley.from_ccursor(CCursor::new(i)))
                        .translate(out.galley_pos.to_vec2()),
                )
            };
            for &index in &self.view.rules {
                let Some(pos) = position(index) else { continue };
                ui.painter().hline(
                    pos.left()..=out.response.rect.right(),
                    pos.center().y,
                    Stroke::new(1_f32, line()),
                );
            }
            for ((offset, dims, texture), (_, url)) in pictures.into_iter().zip(&self.view.pictures)
            {
                let index = chars(&self.view.plain, offset);
                let Some(pos) = position(index) else { continue };
                let image = Rect::from_min_size(pos.left_center() - vec2(0., dims.y / 2.), dims);
                if url.contains("://") {
                    images
                        .remote
                        .show(ui, image, url, id.with(("image", offset, url)));
                } else if let Some(id) = texture {
                    ui.painter().image(
                        id,
                        image,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        WHITE,
                    );
                } else {
                    ui.painter().text(
                        image.left_center(),
                        Align2::LEFT_CENTER,
                        tr("[图片未加载]", "[Image unavailable]"),
                        font(14.),
                        muted(),
                    );
                }
            }
            let mut toggle = None;
            let mut last = 0;
            let mut index = 0;
            for &(offset, at) in &self.view.tasks {
                index += self.view.plain[last..offset].chars().count();
                last = offset;
                let Some(pos) = position(index) else { continue };
                let rect = Rect::from_center_size(
                    pos.left_center() + vec2(size * 0.48, 0.),
                    Vec2::splat(size),
                );
                let p = ui.painter();
                p.rect_filled(rect.expand2(vec2(1., size * 0.22)), 1, paper());
                let done = src.as_bytes()[at] != b' ';
                if done {
                    p.rect_filled(rect, 4, blue());
                    draw(p, rect.center(), Icon::Check, size, WHITE);
                } else {
                    p.rect_stroke(rect, 4, Stroke::new(1.5_f32, muted()), StrokeKind::Inside);
                }
                if !options.locked && ui.rect_contains_pointer(rect) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    if ui.input(|i| i.pointer.primary_clicked()) {
                        toggle = Some((at, done));
                    }
                }
            }
            self.paint_sheets(
                ui,
                src,
                sheets,
                |index| position(index).map(|r| pos2(out.galley_pos.x, r.top())),
                cell_jump,
                options,
            );
            if let Some((at, done)) = toggle.filter(|_| !self.changed) {
                self.patch(
                    src,
                    at..at + 1,
                    if done { " " } else { "x" },
                    at + 3..at + 3,
                );
            }
        }
        if !edit {
            self.formula_interaction(ui, src, &out, options);
        }
        std::mem::take(&mut self.changed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn article_links_follow_projected_characters() {
        let src = "标题 **加粗** [前**中**后](https://example.com/1) [乙][b]。\n\n<https://example.com>，https://example.com/a(b)。\n\n`https://ignored` [局部](#abc) ![图](https://img)\n\n~~~\nhttps://ignored\n~~~\n\n[b]: https://example.com/2";
        let v = Projection::parse(src);
        let pairs: Vec<_> = v
            .links
            .iter()
            .map(|(r, url)| {
                (
                    &v.plain[byte(&v.plain, r.start)..byte(&v.plain, r.end)],
                    url.as_ref(),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            [
                ("前中后", "https://example.com/1"),
                ("乙", "https://example.com/2"),
                ("<https://example.com>", "https://example.com"),
                ("https://example.com/a(b)", "https://example.com/a(b)")
            ]
        );
    }
    #[test]
    fn ebook_anchors_collapse_without_moving_image_or_heading() {
        let source = "<a id=\"book\"></a>\n<a id=\"cover\"></a>\n\n![](images/cover.jpg)\n\n<a id=\"toc\"></a>\n\n<a id=\"chapter\"></a>\n\n### 第一章\n\n正文";
        let live = Live::new(source);
        assert_eq!(live.text(), "　\n\n第一章\n\n正文");
        assert_eq!(live.view.pictures, [(0, "images/cover.jpg".to_owned())]);
        assert_eq!(live.visible_offset(source.find("###").unwrap()), 3);
        assert_eq!(Live::project(source, true).plain, source);
        assert!(live
            .view
            .runs
            .iter()
            .any(|(r, face)| face.level == 3 && live.text()[r.clone()].contains("第一章")));
    }
    #[test]
    fn hidden_anchor_preserves_edits_history_and_formatting() {
        let mut src = "序言\n\n<a id=\"one\"></a>\n\n## 第一章\n\n内容".to_owned();
        let orig = src.clone();
        let mut live = Live::new(&src);
        live.reconcile(&mut src, "序言\n\n新第一章\n\n内容", 5);
        assert_eq!(src, "序言\n\n<a id=\"one\"></a>\n\n## 新第一章\n\n内容");
        live.history(&mut src, true);
        assert_eq!(src, orig);
        live.selection = 0..live.text().chars().count();
        live.block_format(&mut src, "> ");
        assert!(src.contains("\n\n<a id=\"one\"></a>\n\n"));
        assert!(!live.text().contains("<a "));
        live.history(&mut src, true);
        assert_eq!(src, orig);
    }
    #[test]
    fn preserve_literal_anchors_and_real_links() {
        let source = "~~~html\n<a id=\"sample\"></a>\n~~~\n\n<a href=\"file\">有文字</a>\n\n<a id=\"x\">标题</a>\n\n前<a id=\"in\"></a>后\n\n<a name='abc'></a>\n\n正文\n\n\n结束";
        let live = Live::new(source);
        assert!(live.text().contains("<a id=\"sample\"></a>"));
        assert!(live.text().contains("<a href=\"file\">有文字</a>"));
        assert!(live.text().contains("<a id=\"x\">标题</a>"));
        assert!(live
            .text()
            .ends_with("前<a id=\"in\"></a>后\n\n正文\n\n\n结束"));
    }
    #[test]
    fn direct_edits_and_history() {
        let mut s = "# 标题\n\n你好**世界**与[旧稿](local.md)".to_string();
        let orig = s.clone();
        let mut live = Live::new(&s);
        assert_eq!(live.text(), "标题\n\n你好世界与旧稿");
        live.reconcile(&mut s, "标题\n\n你好星球与旧稿", 8);
        assert_eq!(s, "# 标题\n\n你好**星球**与[旧稿](local.md)");
        live.reconcile(&mut s, "标题\n\n你好星球与笔记", 11);
        assert!(s.ends_with("[笔记](local.md)"));
        live.history(&mut s, true);
        live.history(&mut s, true);
        assert_eq!(s, orig);
        live.history(&mut s, false);
        assert!(s.contains("**星球**"));
    }
    #[test]
    fn continuous_bold_typing_and_exit() {
        let mut src = String::new();
        let mut live = Live::new(&src);
        live.format(&mut src, "**", "**", "粗体");
        live.reconcile(&mut src, "文", 1);
        live.reconcile(&mut src, "文字", 2);
        assert_eq!(src, "**文字**");
        live.format(&mut src, "**", "**", "粗体");
        live.reconcile(&mut src, "文字和", 3);
        assert_eq!(src, "**文字**和");
    }
    #[test]
    fn cross_boundary_delete() {
        let mut s = "前面**粗体文字**后面".to_string();
        let mut l = Live::new(&s);
        l.reconcile(&mut s, "前文字后面", 1);
        assert_eq!(s, "前**文字**后面");
        l.reconcile(&mut s, "前文面", 2);
        assert_eq!(s, "前**文**面");
        l.reconcile(&mut s, "前面", 1);
        assert_eq!(s, "前面");
    }
    #[test]
    fn formatting_preserves_wrapped_caret_and_selection_direction() {
        let mut state = text_edit::TextEditState::default();
        let mut at = CCursor::new(7);
        at.prefer_next_row = true;
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(13), at)));
        restore_selection(&mut state, 7..13);
        let after = state.cursor.char_range().unwrap();
        assert_eq!(after.primary.index, 7);
        assert!(after.primary.prefer_next_row);
        state.cursor.set_char_range(Some(CCursorRange::one(at)));
        restore_selection(&mut state, 7..7);
        assert!(state.cursor.char_range().unwrap().primary.prefer_next_row);
        restore_selection(&mut state, 10..12);
        assert_eq!(state.cursor.char_range().unwrap().primary.index, 12);
    }

    #[test]
    fn rules_are_atomic_and_leave_code_examples_untouched() {
        let mut src = "甲\n\n---\n\n乙\n\n~~~\n---\n~~~".to_string();
        let orig = src.clone();
        let mut live = Live::new(&src);
        assert_eq!(live.view.rules, [3]);
        assert!(live.text().starts_with("甲\n\n\u{200b}\n\n乙"));
        assert!(live.text().contains("---"));
        let next = live.text().replacen('\u{200b}', "", 1);
        live.reconcile(&mut src, &next, 3);
        assert_eq!(src, "甲\n\n\n\n乙\n\n~~~\n---\n~~~");
        live.history(&mut src, true);
        assert_eq!(src, orig);
        assert!(Live::new("---\n\n***\n\n___").view.rules.len() == 3);
    }
    #[test]
    fn typed_heading_and_bold() {
        let mut s = String::new();
        let mut l = Live::new(&s);
        l.reconcile(&mut s, "## ", 3);
        assert_eq!(l.text(), "");
        l.reconcile(&mut s, "测试", 2);
        assert_eq!(s, "## 测试");
        l.selection = 0..2;
        l.format(&mut s, "**", "**", "示例");
        assert_eq!(s, "## **测试**");
        assert_eq!(l.text(), "测试");
        l.format(&mut s, "**", "**", "示例");
        assert_eq!(s, "## 测试");
        l.selection = 0..0;
        assert!(l.strip_prefix(&mut s));
        assert_eq!(s, "测试");
    }
    #[test]
    fn lists_tables_code() {
        let mut s = "- [x] 买菜".to_string();
        let mut l = Live::new(&s);
        l.reconcile(&mut s, "☑ 买菜\n", 5);
        assert_eq!(s, "- [x] 买菜\n- [ ] ");
        assert_eq!(l.text(), "☑ 买菜\n□ ");
        let mut s = "| A | B |\n|---|---|\n| 1 | 2 |\n".to_owned();
        let mut l = Live::new(&s);
        assert!(!l.text().contains(['|', '-']));
        let next = l.text().replace('2', "3");
        l.reconcile(&mut s, &next, next.find('3').unwrap() + 1);
        assert_eq!(s, "| A | B |\n|---|---|\n| 1 | 3 |\n");
        assert!(Live::new("```rust\n# abc\n```").text().contains("# abc"));
    }
    #[test]
    fn ime_and_keyboard_in_real_widget() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let mut s = "## 我的**笔记**".to_string();
        let mut live = Live::new(&s);
        live.target = Some(2..4);
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        live.show(ui, &mut s, 0);
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("wen".into())),
        ]);
        frame(vec![Event::Ime(ImeEvent::Commit("文章".into()))]);
        frame(vec![]);
        assert_eq!(s, "## 我的**文章**");
    }

    #[test]
    fn nested_return() {
        let mut s = "> - [x] **甲乙**".to_string();
        let mut l = Live::new(&s);
        l.reconcile(&mut s, "▍ ☑ 甲\n乙", 6);
        assert_eq!(s, "> - [x] **甲**\n> - [ ] **乙**");
        assert_eq!(l.text(), "▍ ☑ 甲\n▍ □ 乙");
    }
}
