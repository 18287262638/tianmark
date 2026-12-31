use super::theme::*;
use crate::marks;
use egui::{self, text::LayoutJob, *};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
// CommonMark's punctuation rules can leave adjacent nested closers unparsed in
// Chinese text. Use equal-byte separators only in the parser input. Both the
// original source offsets and the text shown to the user remain unchanged.
pub fn cjk_input(src: &str) -> std::borrow::Cow<'_, str> {
    let mut copy = std::borrow::Cow::Borrowed(src);
    let mut fenced = false;
    let mut display = None;
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        let base = offset;
        offset += line.len();
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
            display = None;
            continue;
        }
        // A TeX line such as "- b" is an operator, not a Markdown list.
        // Mask the interior of paired standalone delimiters only in the
        // parser input, retaining byte offsets for both renderers.
        if !fenced && line.trim_end() == "$$" {
            if let Some(start) = display.take() {
                copy.to_mut()
                    .replace_range(start..base, &"x".repeat(base - start));
            } else {
                display = Some(base + 2);
            }
            continue;
        }
        if fenced || !line.contains(['*', '~']) {
            continue;
        }
        let mut code = false;
        for (i, c) in line.char_indices() {
            if c == '`' {
                code = !code;
                continue;
            }
            if code || !matches!(c, '\u{3400}'..='\u{9fff}') {
                continue;
            }
            let before = &line[..i];
            let after = &line[i + c.len_utf8()..];
            let left = before.trim_end_matches(['*', '~']);
            let right = after.trim_start_matches(['*', '~']);
            let multi = |s: &str| s.contains('*') && s.contains('~');
            let closing = |text: &str, run: &str| {
                run.chars().last().is_some_and(|mark| {
                    text.split(|ch| ch != mark)
                        .filter(|v| !v.is_empty())
                        .count()
                        % 2
                        == 1
                })
            };
            let l = &before[left.len()..];
            let r = &after[..after.len() - right.len()];
            if (multi(l) && closing(left, l)) || (multi(r) && !closing(&line[..i], r)) {
                copy.to_mut()
                    .replace_range(base + i..base + i + c.len_utf8(), "\u{3000}");
            }
        }
    }
    // Do not let a price consume the next formula or intervening Markdown.
    // Mask only currency prefixes in ordinary text, preserving byte offsets.
    if src
        .as_bytes()
        .windows(2)
        .any(|w| w[0] == b'$' && w[1].is_ascii_digit())
    {
        let mut protected_end = 0;
        for (ev, span) in Parser::new_ext(src, options() - Options::ENABLE_MATH).into_offset_iter()
        {
            match ev {
                Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::Link { .. }) => {
                    protected_end = protected_end.max(span.end)
                }
                Event::Text(_) if span.start >= protected_end => {
                    let text = &src[span.clone()];
                    for (i, _) in text.match_indices('$') {
                        if src[..span.start + i].ends_with('$') {
                            continue;
                        }
                        let after = &src[span.start + i + 1..];
                        if !after.starts_with(|ch: char| ch.is_ascii_digit()) {
                            continue;
                        }
                        let rest = after.trim_start_matches(|c: char| {
                            c.is_ascii_digit() || matches!(c, '.' | ',')
                        });
                        if rest
                            .trim_start()
                            .starts_with(['$', '+', '-', '*', '/', '=', '^', '_', '\\'])
                        {
                            continue;
                        }
                        if rest.is_empty()
                            || rest.starts_with(|c: char| {
                                c.is_whitespace() || "，。！、；：元）)".contains(c)
                            })
                        {
                            let at = span.start + i;
                            copy.to_mut().replace_range(at..at + 1, "X");
                        }
                    }
                }
                _ => {}
            }
        }
    }
    copy
}
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
}
// Some e-book exporters put several empty link targets before each heading.
// Match only a parser-confirmed inline HTML opening tag on its own line. This
// keeps examples inside code blocks, actual links and inline content visible.
pub(crate) fn anchor_span(
    src: &str,
    tag: &std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    let opening = src[tag.clone()].strip_prefix("<a")?.strip_suffix('>')?;
    if !opening.starts_with(char::is_whitespace) {
        return None;
    }
    let (attr, raw) = opening.split_once('=')?;
    if !matches!(attr.trim(), "id" | "name") {
        return None;
    }
    let raw = raw.trim();
    let quote = raw.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let value = raw.strip_prefix(quote)?.strip_suffix(quote)?;
    if value.is_empty() || value.contains(quote) {
        return None;
    }
    let start = src[..tag.start].rfind('\n').map_or(0, |i| i + 1);
    if !src[start..tag.start].trim().is_empty() {
        return None;
    }
    let mut lines = src[tag.end..].split_inclusive('\n');
    let closing = lines.next()?;
    if closing.trim() != "</a>" {
        return None;
    }
    let blank = lines
        .next()
        .filter(|line| line.trim().is_empty())
        .map_or(0, str::len);
    Some(start..tag.end + closing.len() + blank)
}

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};

#[derive(Default, Clone, Copy)]
struct StyleBits {
    math: Option<bool>,
    highlight: Option<u8>,
    comment: bool,
    strong: bool,
    italic: bool,
    strike: bool,
    link: Option<usize>,
    code: bool,
}
type Runs = Vec<(StyleBits, String)>;
#[derive(Default)]
struct Block {
    level: usize,
    quote: bool,
    code: bool,
    rule: bool,
    bullet: String,
    depth: usize,
    runs: Runs,
    urls: Vec<std::sync::Arc<str>>,
    cells: Vec<Runs>,
    header: bool,
    table_start: Option<usize>,
    pic: Option<String>,
}
#[derive(Default)]
pub struct Page {
    blocks: Vec<Block>,
    // egui clears a multi-label selection if either endpoint is skipped.
    selection: Option<(Id, std::ops::RangeInclusive<usize>)>,
    pub outline: Vec<(usize, String, usize, usize)>,
}
impl Page {
    pub fn outline(src: &str, large: bool) -> Self {
        if !large {
            let page = Self::parse(src);
            return Self {
                outline: page.outline,
                ..Default::default()
            };
        }
        let mut page = Self::default();
        let mut start = 0;
        let mut fence = false;
        for line in src.split_inclusive('\n') {
            let s = line.trim_start();
            if s.starts_with("```") || s.starts_with("~~~") {
                fence = !fence
            }
            if !fence && s.starts_with('#') {
                let n = s.bytes().take_while(|&c| c == b'#').count();
                if n <= 6 && s[n..].starts_with(' ') {
                    let title = s[n..].trim();
                    page.outline.push((
                        n,
                        title[..title.floor_char_boundary(240)].to_owned(),
                        0,
                        start,
                    ))
                }
            }
            start += line.len();
        }
        page
    }
    pub fn parse(src: &str) -> Self {
        let mut page = Page::default();
        let mut b = Block::default();
        let mut style = StyleBits::default();
        let mut html = Vec::new();
        let mut quote = 0usize;
        let mut lists = Vec::<Option<u64>>::new();
        let flush = |page: &mut Self, b: &mut Block| {
            if !b.runs.is_empty() || b.pic.is_some() || b.rule || !b.cells.is_empty() {
                page.blocks.push(std::mem::take(b))
            } else {
                *b = Block::default()
            }
        };
        let mut start = 0;
        let input = cjk_input(src);
        let mut anchor_end = 0;
        for (ev, range) in Parser::new_ext(&input, options()).into_offset_iter() {
            if range.start < anchor_end && !matches!(ev, Event::End(_)) {
                continue;
            }
            if let Event::InlineHtml(_) = ev {
                if let Some(anchor) = anchor_span(src, &range) {
                    anchor_end = anchor.end;
                    continue;
                }
            }
            match ev {
                Event::Start(tag) => match tag {
                    Tag::Heading { level, .. } => {
                        start = range.start;
                        b.level = level as usize;
                    }
                    Tag::BlockQuote(_) => quote += 1,
                    Tag::List(n) => {
                        flush(&mut page, &mut b);
                        lists.push(n);
                    }
                    Tag::Item => {
                        b.bullet = match lists.last_mut() {
                            Some(Some(idx)) => {
                                let s = format!("{idx}.");
                                *idx += 1;
                                s
                            }
                            _ => "•".into(),
                        };
                    }
                    Tag::CodeBlock(_) => b.code = true,
                    Tag::Table(_) => b.table_start = Some(range.start),
                    Tag::TableHead => b.header = true,
                    Tag::Strong => style.strong = true,
                    Tag::Emphasis => style.italic = true,
                    Tag::Strikethrough => style.strike = true,
                    Tag::Link { dest_url, .. } => {
                        style.link = Some(b.urls.len());
                        b.urls.push(std::sync::Arc::from(dest_url.as_ref()));
                    }
                    Tag::Image { dest_url, .. } => b.pic = Some(dest_url.to_string()),
                    _ => {}
                },
                Event::End(tag) => match tag {
                    TagEnd::Heading(_) => {
                        let title = b.runs.iter().map(|x| x.1.as_str()).collect::<String>();
                        if !title.is_empty() {
                            page.outline
                                .push((b.level, title, page.blocks.len(), start));
                        }
                        flush(&mut page, &mut b);
                    }
                    TagEnd::BlockQuote(_) => {
                        flush(&mut page, &mut b);
                        quote = quote.saturating_sub(1);
                    }
                    TagEnd::List(_) => {
                        lists.pop();
                    }
                    TagEnd::TableCell => b.cells.push(std::mem::take(&mut b.runs)),
                    TagEnd::Paragraph
                    | TagEnd::Item
                    | TagEnd::CodeBlock
                    | TagEnd::TableHead
                    | TagEnd::TableRow => flush(&mut page, &mut b),
                    TagEnd::Strong => style.strong = false,
                    TagEnd::Emphasis => style.italic = false,
                    TagEnd::Strikethrough => style.strike = false,
                    TagEnd::Link => style.link = None,
                    _ => {}
                },
                Event::InlineHtml(ref t)
                    if let Some(n) = marks::OPEN.iter().position(|tag| *tag == t.as_ref()) =>
                {
                    html.push(style);
                    style.highlight = Some(n as u8);
                }
                Event::InlineHtml(ref t) if matches!(t.as_ref(), "<strong>" | "<em>" | "<del>") => {
                    html.push(style);
                    match t.as_ref() {
                        "<strong>" => style.strong = true,
                        "<em>" => style.italic = true,
                        _ => style.strike = true,
                    }
                }
                Event::InlineHtml(ref t)
                    if matches!(t.as_ref(), "</strong>" | "</em>" | "</del>" | "</mark>")
                        && !html.is_empty() =>
                {
                    style = html.pop().unwrap()
                }
                Event::Html(t) | Event::InlineHtml(t) => b.runs.push((style, t.into_string())),
                Event::Text(t) => {
                    let text = if input[range.clone()] != src[range.clone()] {
                        src[range].to_owned()
                    } else {
                        t.into_string()
                    };
                    let mut start = 0;
                    if style.link.is_none() && !b.code && b.pic.is_none() {
                        for (range, part) in marks::parts(&text) {
                            if start < range.start {
                                b.runs.push((style, text[start..range.start].into()));
                            }
                            start = range.end;
                            match part {
                                marks::Part::Comment => b.runs.push((
                                    StyleBits {
                                        comment: true,
                                        ..style
                                    },
                                    text[range.start + 2..range.end - 2].into(),
                                )),
                                marks::Part::Link => {
                                    let url = &text[range];
                                    b.runs.push((
                                        StyleBits {
                                            link: Some(b.urls.len()),
                                            ..style
                                        },
                                        url.into(),
                                    ));
                                    b.urls.push(std::sync::Arc::from(url));
                                }
                            }
                        }
                    }
                    if start == 0 {
                        b.runs.push((style, text));
                    } else if start < text.len() {
                        b.runs.push((style, text[start..].to_owned()));
                    }
                }
                Event::InlineMath(_) | Event::DisplayMath(_) => {
                    let raw = &src[range];
                    let display = raw.starts_with("$$");
                    let n = if display { 2 } else { 1 };
                    let t = &raw[n..raw.len() - n];
                    b.runs.push((
                        StyleBits {
                            math: Some(display),
                            italic: true,
                            ..style
                        },
                        t.replace('\n', "\u{2028}"),
                    ));
                }
                Event::Code(t) => b.runs.push((
                    StyleBits {
                        code: true,
                        ..style
                    },
                    t.into_string(),
                )),
                Event::HardBreak | Event::SoftBreak => b.runs.push((style, "\n".into())),
                Event::TaskListMarker(done) => b.bullet = if done { "[x]" } else { "[ ]" }.into(),
                Event::Rule => {
                    b.rule = true;
                    flush(&mut page, &mut b);
                }
                _ => {}
            }
            b.quote = quote > 0;
            b.depth = lists.len();
        }
        flush(&mut page, &mut b);
        page
    }

    pub fn selection_id(&self) -> Option<Id> {
        self.selection.as_ref().map(|s| s.0)
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        size: f32,
        scroll: Option<usize>,
        images: &mut Pictures,
        doc: &crate::Document,
        live: &crate::live::Live,
    ) -> usize {
        let dir = doc.path.as_deref().and_then(Path::parent);
        let src = &doc.text;
        let mut active = 0;
        let y = ui.clip_rect().top();
        let mut heading = 0;
        let width = ui.available_width();
        ui.spacing_mut().item_spacing.y = 0.;
        let mut drawing_table = false;
        if self.selection.is_some()
            && (ui.input(|i| i.pointer.any_pressed() && !i.modifiers.shift)
                || !text_selection::LabelSelectionState::load(ui.ctx()).has_selection())
        {
            self.selection = None;
        }
        let dragged = ui.ctx().dragged_id();
        for (i, b) in self.blocks.iter().enumerate() {
            if !b.cells.is_empty() && !b.header && drawing_table {
                continue;
            }
            if b.level > 0 && self.outline.get(heading).is_some_and(|v| v.2 == i) {
                if ui.cursor().top() <= y + 60. {
                    active = heading;
                }
                heading += 1;
            }
            if Some(i) == scroll {
                ui.scroll_to_cursor(Some(Align::TOP));
            }
            let gap = if i == 0 {
                0.
            } else if b.level > 0 {
                18.
            } else if b.depth > 0 {
                4.
            } else if !b.cells.is_empty() && !b.header {
                0.
            } else {
                11.
            };
            ui.add_space(gap);
            if b.rule {
                let (r, _) = ui.allocate_exact_size(vec2(width, 14.), Sense::hover());
                ui.painter()
                    .hline(r.x_range(), r.center().y, Stroke::new(1_f32, line()));
                continue;
            }
            if let Some(path) = &b.pic {
                if path.contains("://") {
                    let size = images.remote.size(path, width);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let id = ui.id().with(("read-image", i, path));
                    images.remote.show(ui, rect, path, id);
                } else if let Some(texture) = images.get(ui.ctx(), dir, path) {
                    let v = texture.size_vec2();
                    ui.image((texture.id(), v * (width / v.x).min(1.)));
                } else {
                    ui.colored_label(muted(), tr("[图片未加载]", "[Image unavailable]"));
                }
            }
            if !b.cells.is_empty() {
                if b.header {
                    drawing_table = b
                        .table_start
                        .is_some_and(|at| live.read_table(ui, src, at, size));
                    if drawing_table {
                        continue;
                    }
                }
                let cw = width / b.cells.len() as f32;
                let cells: Vec<_> = b
                    .cells
                    .iter()
                    .map(|runs| {
                        let (mut job, links) = b.job(size - 1., runs);
                        job.wrap.max_width = (cw - 24.).max(4.);
                        (crate::live::typography::layout(ui, job), links)
                    })
                    .collect();
                let height = cells.iter().map(|(g, _)| g.size().y).fold(24., f32::max) + 12.;
                let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let p = ui.painter();
                if b.header {
                    p.rect_filled(r, 5, bg());
                }
                p.hline(r.x_range(), r.bottom(), Stroke::new(1_f32, line()));
                for (index, (g, links)) in cells.into_iter().enumerate() {
                    crate::links::interact(
                        ui,
                        &g,
                        r.min + vec2(index as f32 * cw + 10., 6.),
                        &links,
                        0,
                    );
                    crate::emoji::paint(
                        ui.painter(),
                        ui.ctx(),
                        &g,
                        r.min + vec2(index as f32 * cw + 10., 6.),
                    );
                    p.galley(r.min + vec2(index as f32 * cw + 10., 6.), g, ink());
                }
                continue;
            }
            let indent = b.depth as f32 * 25.;
            let pad = if b.quote || b.code {
                vec2(17., 11.)
            } else {
                Vec2::ZERO
            };
            let (mut job, links) = b.job(size, &b.runs);
            job.wrap.max_width = (width - indent - pad.x * 2.).max(10.);
            let galley = crate::live::typography::layout(ui, job);
            let (r, _) =
                ui.allocate_exact_size(vec2(width, galley.size().y + pad.y * 2.), Sense::hover());
            let visible = ui.is_rect_visible(r);
            let pos = r.min + vec2(indent, 0.) + pad;
            if visible {
                let p = ui.painter();
                if b.quote {
                    p.rect_filled(r, 9, tint());
                    p.rect_filled(Rect::from_min_size(r.min, vec2(3., r.height())), 2, blue());
                } else if b.code {
                    p.rect_filled(r, 10, bg());
                }
                let first_mid = galley
                    .rows
                    .first()
                    .map_or(size * 0.91, |row| row.rect.center().y);
                if b.bullet.starts_with('[') {
                    let done = b.bullet == "[x]";
                    let check = Rect::from_center_size(pos + vec2(-15., first_mid), vec2(15., 15.));
                    if done {
                        p.rect_filled(check, 4, blue());
                        draw(p, check.center(), Icon::Check, 14., WHITE);
                    } else {
                        p.rect_stroke(check, 4, Stroke::new(1.5_f32, muted()), StrokeKind::Inside);
                    }
                } else if !b.bullet.is_empty() {
                    p.text(
                        pos + vec2(-10., first_mid),
                        Align2::RIGHT_CENTER,
                        &b.bullet,
                        bold(size),
                        blue(),
                    );
                }
                if let Some((id, span)) = &mut self.selection {
                    if Some(*id) == dragged && !span.contains(&i) {
                        *span = i.min(*span.start())..=i.max(*span.end());
                    }
                }
                crate::emoji::paint(ui.painter(), ui.ctx(), &galley, pos);
            } else if !self
                .selection
                .as_ref()
                .is_some_and(|(_, span)| span.contains(&i))
            {
                continue;
            }
            let rect = Rect::from_min_size(pos, galley.size());
            let response = ui.interact(
                rect,
                ui.id().with(("block", i)),
                Sense::click_and_drag() - Sense::FOCUSABLE,
            );
            if response.is_pointer_button_down_on() && ui.input(|v| v.pointer.primary_pressed()) {
                self.selection = Some((response.id, i..=i));
            }
            text_selection::LabelSelectionState::label_text_selection(
                ui,
                &response,
                pos,
                galley.clone(),
                ink(),
                Stroke::NONE,
            );
            if visible {
                crate::links::interact(ui, &galley, pos, &links, 0);
            }
        }
        active
    }
}
impl Block {
    fn job(&self, size: f32, runs: &Runs) -> (LayoutJob, crate::links::Links) {
        let mut links = Vec::new();
        let mut offset = 0;
        let mut job = LayoutJob::default();
        let scale = match self.level {
            1 => 1.86,
            2 => 1.38,
            3 => 1.18,
            _ => 1.,
        };
        for (st, s) in runs {
            if !self.urls.is_empty() {
                let end = offset + s.chars().count();
                if let Some(url) = st
                    .link
                    .and_then(|i| self.urls.get(i))
                    .filter(|u| crate::links::web(u))
                {
                    links.push((offset..end, url.clone()));
                }
                offset = end;
            }
            let mono = st.code || self.code;
            let big = self.level > 0 || self.header || st.strong;
            let color = if st.comment {
                muted()
            } else if st.link.is_some() || st.code {
                blue()
            } else if big {
                ink()
            } else {
                body_color()
            };
            let tf = TextFormat {
                color,
                italics: st.italic,
                font_id: if let Some(display) = st.math {
                    FontId::new(size * scale, crate::math::family(display))
                } else if mono {
                    FontId::monospace(size * 0.92)
                } else if big {
                    bold(size * scale)
                } else {
                    font(size)
                },
                line_height: Some(size * scale * if self.level > 0 { 1.52 } else { 1.82 }),
                background: if let Some(n) = st.highlight {
                    marks::color(n as usize)
                } else if st.code {
                    tint()
                } else {
                    Color32::TRANSPARENT
                },
                strikethrough: if st.strike {
                    Stroke::new(1_f32, gray())
                } else {
                    Stroke::NONE
                },
                underline: if st.link.is_some() {
                    Stroke::new(1_f32, blue())
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            };
            job.append(
                if self.code {
                    s.trim_end_matches('\n')
                } else {
                    s
                },
                0.,
                tf,
            );
        }
        (job, links)
    }
}

struct Picture {
    pass: u64,
    texture: Option<TextureHandle>,
}

#[derive(Default)]
pub struct Pictures {
    local: HashMap<String, Picture>,
    pub remote: crate::remote::Remote,
}
impl Pictures {
    const LIMIT: usize = 24;
    const PIXELS: usize = 1_800_000;
    const SIDE: usize = 900;

    pub fn get(&mut self, ctx: &Context, dir: Option<&Path>, uri: &str) -> Option<&TextureHandle> {
        let pass = ctx.cumulative_pass_nr();
        if !self.local.contains_key(uri) {
            // Retain every handle used by the current layout. Older sections
            // can be decoded again when the reader scrolls back to them.
            let mut used: usize = self
                .local
                .values()
                .filter_map(|p| p.texture.as_ref())
                .map(|t| t.size()[0] * t.size()[1])
                .sum();
            while self.local.len() >= Self::LIMIT || used + Self::SIDE * Self::SIDE > Self::PIXELS {
                let Some((key, _)) = self
                    .local
                    .iter()
                    .filter(|(_, p)| p.pass != pass)
                    .min_by_key(|(_, p)| p.pass)
                else {
                    break;
                };
                let key = key.clone();
                if let Some(t) = self.local.remove(&key)?.texture {
                    used -= t.size()[0] * t.size()[1];
                }
            }
            let remaining = Self::PIXELS.saturating_sub(used);
            if self.local.len() >= Self::LIMIT || remaining < 64 * 64 {
                // A temporary budget limit is not a failed file load.
                return None;
            }
            let bound = ((remaining as f32).sqrt() as u32).min(Self::SIDE as u32);
            let texture = Self::load(ctx, dir?, uri, bound);
            self.local.insert(uri.to_owned(), Picture { pass, texture });
        }
        let picture = self.local.get_mut(uri)?;
        picture.pass = pass;
        picture.texture.as_ref()
    }

    fn load(ctx: &Context, root: &Path, uri: &str, bound: u32) -> Option<TextureHandle> {
        let rel = PathBuf::from(uri.replace("%20", " "));
        if uri.contains(':')
            || rel
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return None;
        }
        let mut file = root.to_owned();
        for part in rel.components() {
            file.push(part);
            let meta = file.symlink_metadata().ok()?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return None;
            }
            if meta.is_symlink() || meta.len() > 16 * 1024 * 1024 {
                return None;
            }
        }
        if !file.is_file() {
            return None;
        }
        let mut reader = image::ImageReader::open(file).ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode().ok()?;
        let img = if decoded.width() > bound || decoded.height() > bound {
            decoded.thumbnail(bound, bound).into_rgba8()
        } else {
            decoded.into_rgba8()
        };
        let color = ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        Some(ctx.load_texture(uri, color, TextureOptions::LINEAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_menu_marks_match_the_editor() {
        let src = "单价 $25 和 $40，<mark>重点</mark> %%备注%% $x_1$";
        let page = Page::parse(src);
        let runs = &page.blocks[0].runs;
        assert_eq!(
            runs.iter().map(|r| r.1.as_str()).collect::<String>(),
            crate::live::Live::new(src).text()
        );
        assert!(runs
            .iter()
            .any(|(s, t)| s.highlight == Some(0) && t == "重点"));
        assert!(runs.iter().any(|(s, t)| s.comment && t == "备注"));
        assert!(runs.iter().any(|(s, t)| s.italic && t == "x_1"));
    }

    #[test]
    fn picture_cache_reuses_space_across_sections() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = Some(tmp.path());
        let ctx = Context::default();
        let mut pictures = Pictures::default();
        for i in (0..38).chain([0]) {
            let name = format!("figure-{i}.png");
            std::fs::write(
                tmp.path().join(&name),
                include_bytes!("../assets/window.png"),
            )
            .unwrap();
            let _ = ctx.run(Default::default(), |ctx| {
                assert!(pictures.get(ctx, dir, &name).is_some());
                assert!(pictures.local.len() <= Pictures::LIMIT);
            });
        }
    }

    #[test]
    fn picture_pixel_budget_protects_current_pass_and_retries_later() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = Some(tmp.path());
        let ctx = Context::default();
        let mut pictures = Pictures::default();
        let path = tmp.path().join("large.png");
        image::RgbImage::new(900, 900).save(&path).unwrap();
        for name in ["b.png", "c.png", "d.png"] {
            std::fs::copy(&path, tmp.path().join(name)).unwrap();
        }
        let _ = ctx.run(Default::default(), |ctx| {
            let first = pictures.get(ctx, dir, "large.png").unwrap().id();
            for name in ["b.png", "c.png"] {
                assert!(pictures.get(ctx, dir, name).is_some());
            }
            assert!(pictures.get(ctx, dir, "d.png").is_none());
            assert_eq!(pictures.get(ctx, dir, "large.png").unwrap().id(), first);
        });
        let _ = ctx.run(Default::default(), |ctx| {
            assert_eq!(pictures.get(ctx, dir, "d.png").unwrap().size(), [900, 900]);
        });
    }

    #[test]
    fn read_view_skips_ebook_anchor_paragraphs() {
        let src = "<a id=\"a\"></a>\n<a id=\"b\"></a>\n\n### 标题\n\n<a name='chapter'></a>\n\n正文\n\n~~~\n<a id=\"code\"></a>\n~~~";
        let page = Page::parse(src);
        assert_eq!(page.blocks.len(), 3);
        assert_eq!(page.outline[0].2, 0);
        assert_eq!(page.outline[0].3, src.find("###").unwrap());
        assert_eq!(page.blocks[1].runs[0].1, "正文");
        assert!(page.blocks[2].runs[0].1.contains("<a id=\"code\"></a>"));
    }
    #[test]
    fn markdown_blocks() {
        let src = "# 标题\n\n- [x] 测试\n\n> **引用**\n\n## 小节\n\n| A | B |\n|---|---|\n|1|2|";
        let p = Page::parse(src);
        assert_eq!(p.outline.len(), 2);
        assert!(src[p.outline[1].3..].starts_with("## 小节"));
        assert!(p.blocks[2].quote && p.blocks[2].runs[0].0.strong);
        assert_eq!(p.blocks.last().unwrap().cells.len(), 2);
        assert_eq!(p.blocks[1].bullet, "[x]");
    }
}
