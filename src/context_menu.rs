//! The document menu is separate from toolbars and modal text fields.
use super::*;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq)]
enum Command {
    All,
    Find,
    Format,
    Paragraph,
    Insert,
    Cut,
    Copy,
    Paste,
    Plain,
    Bold,
    Italic,
    Strike,
    Highlight,
    Color(usize),
    Code,
    Math,
    MathBlock,
    Comment,
    Clear,
    Block(&'static str),
    Link,
    Image,
    Table,
    Rule,
    Fence,
    Separator,
}
use Command::*;

type Row = (Command, &'static str, &'static str);
const GAP: Row = (Separator, "", "");

pub(super) struct Menu {
    pos: Pos2,
    branch: Option<Command>,
    colors: bool,
}

impl Menu {
    pub(super) fn new(pos: Pos2) -> Self {
        Self {
            pos,
            branch: None,
            colors: false,
        }
    }

    fn show(
        &mut self,
        ctx: &Context,
        rich: bool,
        selection: bool,
        long: bool,
    ) -> (Option<Command>, bool) {
        let all = if long {
            tr("全选当前分段", "Select section")
        } else {
            tr("全选", "Select all")
        };
        let mut root = vec![
            (All, all, "Ctrl+A"),
            (Find, tr("查找", "Find"), "Ctrl+F"),
            GAP,
        ];
        if rich {
            root.extend([
                (Format, tr("文本格式", "Text format"), ""),
                (Paragraph, tr("段落设置", "Paragraph"), ""),
                (Insert, tr("插入", "Insert"), ""),
                GAP,
            ]);
        }
        root.extend([
            (Cut, tr("剪切", "Cut"), "Ctrl+X"),
            (Copy, tr("复制", "Copy"), "Ctrl+C"),
            (Paste, tr("粘贴", "Paste"), "Ctrl+V"),
            (Plain, tr("以纯文本形式粘贴", "Paste as plain text"), ""),
        ]);
        let mut panels = Panels {
            ctx,
            selection,
            hit: false,
            action: None,
        };
        let first = panels.draw(
            0,
            Rect::from_min_size(self.pos, Vec2::ZERO),
            203.,
            &root,
            &mut self.branch,
        );
        if let (Some(which), Some(anchor)) = (self.branch, first) {
            let items: &[Row] = match which {
                Format => &[
                    (Bold, tr("加粗", "Bold"), "Ctrl+B"),
                    (Italic, tr("倾斜", "Italic"), "Ctrl+I"),
                    (Strike, tr("删除线", "Strikethrough"), ""),
                    (Highlight, tr("高亮", "Highlight"), ""),
                    GAP,
                    (Code, tr("代码", "Code"), ""),
                    (Math, tr("行内公式", "Inline math"), "Ctrl+M"),
                    (Comment, tr("注释", "Comment"), ""),
                    GAP,
                    (Clear, tr("清除格式", "Clear formatting"), ""),
                ],
                Paragraph => &[
                    (Block("# "), tr("一级标题", "Heading 1"), ""),
                    (Block("## "), tr("二级标题", "Heading 2"), ""),
                    (Block("### "), tr("三级标题", "Heading 3"), ""),
                    GAP,
                    (Block("> "), tr("引用", "Quote"), ""),
                    (Block("- "), tr("无序列表", "Bullet list"), ""),
                    (Block("1. "), tr("有序列表", "Numbered list"), ""),
                    (Block("- [ ] "), tr("任务列表", "Task list"), ""),
                    GAP,
                    (Block("indent"), tr("增加缩进", "Indent"), ""),
                    (Block("outdent"), tr("减少缩进", "Outdent"), ""),
                ],
                _ => &[
                    (Link, tr("链接", "Link"), "Ctrl+K"),
                    (Image, tr("图片", "Image"), ""),
                    (Table, tr("表格", "Table"), "Ctrl+T"),
                    GAP,
                    (MathBlock, tr("公式块", "Math block"), ""),
                    (Rule, tr("分隔线", "Divider"), ""),
                    (Fence, tr("代码块", "Code block"), ""),
                ],
            };
            let mut sub = (which == Format && self.colors).then_some(Highlight);
            let second = panels.draw(1, anchor, 178., items, &mut sub);
            self.colors = sub.is_some();
            if let Some(anchor) = second {
                panels.draw(
                    2,
                    anchor,
                    116.,
                    &[
                        (Color(0), tr("黄色", "Yellow"), ""),
                        (Color(1), tr("绿色", "Green"), ""),
                        (Color(2), tr("蓝色", "Blue"), ""),
                        (Color(3), tr("粉色", "Pink"), ""),
                    ],
                    &mut None,
                );
            }
        } else {
            self.colors = false;
        }
        let outside = !panels.hit && ctx.input(|i| i.pointer.primary_pressed());
        (panels.action, outside)
    }
}

struct Panels<'a> {
    ctx: &'a Context,
    selection: bool,
    hit: bool,
    action: Option<Command>,
}
impl Panels<'_> {
    fn draw(
        &mut self,
        depth: u8,
        anchor: Rect,
        width: f32,
        items: &[Row],
        expanded: &mut Option<Command>,
    ) -> Option<Rect> {
        let screen = self.ctx.screen_rect().shrink(5.);
        let gaps = items.iter().filter(|r| r.0 == Separator).count();
        let padding = 12. + gaps as f32 * 9.;
        let rows = (items.len() - gaps) as f32;
        let h = ((screen.height() - padding) / rows).clamp(19., 29.);
        let size = vec2(width, padding + rows * h);
        let left = if anchor.right() + width <= screen.right() {
            anchor.right()
        } else {
            anchor.left() - width
        };
        let top = anchor.top() - if depth == 0 { 0. } else { 6. };
        let pos = pos2(
            left.min(screen.right() - width).max(screen.left()),
            top.min(screen.bottom() - size.y).max(screen.top()),
        );
        let mut next = None;
        Area::new(Id::new(("document-menu", depth)))
            .order(Order::Foreground)
            .movable(false)
            .fade_in(false)
            .fixed_pos(pos)
            .default_size(size)
            .show(self.ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter();
                self.hit |=
                    ui.input(|i| i.pointer.interact_pos().is_some_and(|p| rect.contains(p)));
                p.add(
                    panel()
                        .fill(surface())
                        .corner_radius(10)
                        .stroke(Stroke::new(1_f32, line()))
                        .paint(rect),
                );
                let mut y = rect.top() + 6.;
                for &(cmd, name, key) in items {
                    if cmd == Separator {
                        p.hline(
                            rect.shrink(6.).x_range(),
                            y + 4.,
                            Stroke::new(1_f32, line()),
                        );
                        y += 9.;
                        continue;
                    }
                    let row = Rect::from_min_size(pos2(rect.left() + 5., y), vec2(width - 10., h));
                    y += h;
                    let enabled = self.selection || !matches!(cmd, Copy | Cut | Clear);
                    let res = ui.interact(
                        row,
                        ui.id().with(name),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let hover = enabled && res.hovered();
                    let child = matches!(cmd, Format | Paragraph | Insert | Highlight);
                    if hover {
                        *expanded = child.then_some(cmd);
                        if !child && res.clicked() {
                            self.action = Some(cmd);
                        }
                    }
                    if *expanded == Some(cmd) {
                        next = Some(Rect::from_x_y_ranges(rect.x_range(), row.y_range()));
                    }
                    if hover || *expanded == Some(cmd) {
                        p.rect_filled(row, 6, selected());
                    }
                    let c = if enabled {
                        muted()
                    } else {
                        muted().gamma_multiply(0.48)
                    };
                    let mid = row.left_center();
                    icon(p, mid + vec2(15., 0.), cmd, c);
                    p.text(
                        mid + vec2(32., 0.),
                        Align2::LEFT_CENTER,
                        name,
                        font(13.),
                        if enabled { body_color() } else { c },
                    );
                    if child {
                        let center = row.right_center() - vec2(11., 0.);
                        p.add(Shape::line(
                            vec![
                                center + vec2(-2., -4.),
                                center + vec2(2., 0.),
                                center + vec2(-2., 4.),
                            ],
                            Stroke::new(1.25_f32, c),
                        ));
                    } else if !key.is_empty() {
                        p.text(
                            row.right_center() - vec2(9., 0.),
                            Align2::RIGHT_CENTER,
                            key,
                            font(11.),
                            c,
                        );
                    }
                }
            });
        next
    }
}

fn icon(p: &Painter, at: Pos2, cmd: Command, c: Color32) {
    let stroke = Stroke::new(1.25_f32, c);
    let line = |a: Vec2, b: Vec2| {
        p.line_segment([at + a, at + b], stroke);
    };
    let rect = |offset: Vec2, w, h| {
        p.rect_stroke(
            Rect::from_center_size(at + offset, vec2(w, h)),
            2,
            stroke,
            StrokeKind::Inside,
        );
    };
    match cmd {
        All => {
            p.add(Shape::dashed_line(
                &[(-6., -6.), (6., -6.), (6., 6.), (-6., 6.), (-6., -6.)]
                    .map(|(x, y)| at + vec2(x, y)),
                stroke,
                2.,
                2.,
            ));
        }
        Find => draw(p, at, Icon::Search, 16., c),
        Format => draw(p, at, Icon::Pen, 16., c),
        Highlight => {
            p.add(Shape::line(
                [(-5., 1.), (2., -6.), (6., -2.), (-1., 5.), (-5., 1.)]
                    .map(|(x, y)| at + vec2(x, y))
                    .to_vec(),
                stroke,
            ));
            line(vec2(-4., 3.), vec2(-6., 5.));
            line(vec2(-7., 6.), vec2(6., 6.));
        }
        Italic => {
            line(vec2(-2., -5.), vec2(5., -5.));
            line(vec2(2., -5.), vec2(-2., 5.));
            line(vec2(-5., 5.), vec2(2., 5.));
        }
        Insert => {
            for y in [-4., 0., 4.] {
                line(vec2(-7., y), vec2(if y == 0. { 0. } else { 3. }, y));
            }
            line(vec2(2., 0.), vec2(8., 0.));
            line(vec2(5., -3.), vec2(5., 3.));
        }
        Cut => {
            for dir in [-1., 1.] {
                p.circle_stroke(at + vec2(-4., dir * 4.), 2.2, stroke);
                line(vec2(-2., dir * 2.7), vec2(6., -dir * 5.5));
            }
        }
        Copy => {
            rect(vec2(-2., -2.), 10., 11.);
            p.rect_filled(
                Rect::from_center_size(at + vec2(2., 2.), vec2(10., 11.)),
                2,
                surface(),
            );
            rect(vec2(2., 2.), 10., 11.);
        }
        Plain | Paste => {
            rect(vec2(0., 1.), 12., 13.);
            rect(vec2(0., -5.), 6., 4.);
            if cmd == Plain {
                p.text(at + vec2(0., 1.), Align2::CENTER_CENTER, "T", font(9.), c);
            }
        }
        Color(n) => {
            p.circle_filled(at, 6., marks::color(n));
            p.circle_stroke(at, 6., Stroke::new(1_f32, c.gamma_multiply(0.4)));
        }
        Table | Image => {
            rect(Vec2::ZERO, 15., 12.);
            if cmd == Table {
                line(vec2(-7., -1.), vec2(7., -1.));
                line(vec2(0., -5.), vec2(0., 5.));
            } else {
                line(vec2(-6., 4.), vec2(0., -1.));
                line(vec2(0., -1.), vec2(6., 4.));
            }
        }
        Clear => {
            p.add(Shape::line(
                [(-6., 1.), (1., -6.), (6., -1.), (-1., 6.), (-6., 1.)]
                    .map(|(x, y)| at + vec2(x, y))
                    .to_vec(),
                stroke,
            ));
            line(vec2(-2., -3.), vec2(3., 2.));
            line(vec2(-1., 6.), vec2(7., 6.));
        }
        Block("- ") => draw(p, at, Icon::List, 16., c),
        _ => {
            let s = match cmd {
                Bold => "B",
                Strike => "S",
                Paragraph => "¶",
                Code | Fence => "</>",
                Math | MathBlock => "Σ",
                Comment => "%",
                Link => "@",
                Rule => "—",
                Block("# ") => "H1",
                Block("## ") => "H2",
                Block("### ") => "H3",
                Block("> ") => "❝",
                Block("1. ") => "1.",
                Block("- [ ] ") => "☑",
                Block("indent") => "→",
                Block("outdent") => "←",
                _ => "",
            };
            let mut fmt = text::TextFormat {
                font_id: if cmd == Bold {
                    bold(15.)
                } else {
                    font(if s.chars().count() > 1 { 11. } else { 15. })
                },
                color: c,
                ..Default::default()
            };
            if cmd == Strike {
                fmt.strikethrough = stroke;
            }
            let mut job = text::LayoutJob::default();
            job.append(s, 0., fmt);
            let g = p.layout_job(job);
            p.galley(at - g.size() * 0.5, g, c);
        }
    }
}

impl EditorApp {
    fn uses_live(&self) -> bool {
        self.mode == Mode::Live || self.sections.enabled()
    }

    pub(crate) fn menu_selection(&self) -> Range<usize> {
        if self.uses_live() {
            self.live.selection.clone()
        } else {
            self.editor.selection.clone()
        }
    }

    pub(crate) fn select_range(&mut self, range: Range<usize>) {
        if self.uses_live() {
            self.live.selection = range.clone();
            self.live.target = Some(range);
        } else {
            self.editor.selection = range.clone();
            self.editor.target = Some(range);
        }
    }

    fn menu_text(&self) -> &str {
        if self.uses_live() {
            self.live.text()
        } else {
            &self.doc.text
        }
    }

    pub(crate) fn show_context_menu(&mut self, ctx: &Context) {
        let selected = !self.menu_selection().is_empty();
        let menu = self.context_menu.as_mut().unwrap();
        let (cmd, outside) = menu.show(
            ctx,
            self.mode == Mode::Live,
            selected,
            self.sections.enabled(),
        );
        if outside || cmd.is_some() {
            self.context_menu = None;
            ctx.request_repaint();
        }
        if let Some(cmd) = cmd {
            self.menu_action(cmd);
        }
    }

    fn replace_selected(&mut self, value: &str, grid: bool) {
        if self.uses_live() {
            self.live_edit(|l, s| l.replace_selected(s, value, grid));
        } else {
            let range = self.editor.selection.clone();
            self.doc.text.delete_char_range(range.clone());
            let count = self.doc.text.insert_text(value, range.start);
            let pos = range.start + count;
            self.select_range(pos..pos);
            self.refresh_source();
            self.editor.invalidate_search();
        }
    }

    fn copy_selection(&mut self, cut: bool, write: impl FnOnce(String) -> bool) {
        let text = self.menu_text();
        let value = text.char_range(self.menu_selection());
        if value.is_empty() {
            return;
        }
        if !write(value.replace('\u{2028}', "\n")) {
            self.error = Some(
                tr(
                    "无法写入剪贴板，请重试。",
                    "Could not write to the clipboard. Please retry.",
                )
                .into(),
            );
        } else if cut {
            self.replace_selected("", false);
        } else {
            self.select_range(self.menu_selection());
        }
    }

    fn menu_action(&mut self, cmd: Command) {
        self.editor.finding = false;
        match cmd {
            All => self.select_range(0..self.menu_text().chars().count()),
            Find => {
                let text = self.menu_text();
                let value = text.char_range(self.menu_selection());
                if !value.is_empty() && !value.contains(['\n', '\t', '\u{2028}']) {
                    self.editor.query = value.into();
                    self.editor.current = 0;
                }
                self.find();
            }
            Cut | Copy => self.copy_selection(cmd == Cut, |value| {
                arboard::Clipboard::new()
                    .and_then(|mut c| c.set_text(value))
                    .is_ok()
            }),
            Paste | Plain => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    if let Ok(text) = clipboard.get_text() {
                        if !text.is_empty() {
                            self.replace_selected(&text.replace("\r\n", "\n"), cmd == Paste);
                        }
                        return;
                    }
                    if cmd == Paste && self.mode == Mode::Live {
                        if let Ok(image) = clipboard.get_image() {
                            self.insert_image(media::encode(image));
                            return;
                        }
                    }
                }
                self.error = Some(
                    tr(
                        "剪贴板中没有可粘贴的内容。",
                        "No compatible clipboard content.",
                    )
                    .into(),
                );
            }
            Bold => self.apply_format("**", "**", tr("粗体", "Bold")),
            Italic => self.apply_format("*", "*", tr("斜体", "Italic")),
            Strike => self.apply_format("~~", "~~", tr("删除线", "Strike")),
            Color(i) => self.apply_format(marks::OPEN[i], "</mark>", tr("高亮", "Highlight")),
            Math | MathBlock => self.live_edit(|l, s| l.insert_math(s, cmd == MathBlock)),
            Comment => self.apply_format("%%", "%%", tr("注释", "Comment")),
            Code => self.apply_format("`", "`", tr("代码", "Code")),
            Clear => self.live_edit(|l, s| l.clear_format(s)),
            Block(command) => self.live_edit(|l, s| l.block_format(s, command)),
            Link => self.apply_format("[", "](url)", tr("文字", "Text")),
            Image => self.pick(Purpose::Image),
            Table => self.live_edit(|l, s| l.insert_table(s)),
            Rule => self.live_edit(|l, s| l.insert_block(s, "---")),
            Fence => self.live_edit(|l, s| l.insert_block(s, "```\n\n```")),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_only_after_successful_copy_and_undo_as_one_change() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        let original = "前**中文**后";
        app.doc.text = original.into();
        app.refresh_source();
        app.select_range(1..3);
        app.copy_selection(true, |value| {
            assert_eq!(value, "中文");
            false
        });
        assert!(app.error.take().is_some());
        assert_eq!(app.doc.text, original);
        app.copy_selection(true, |value| value == "中文");
        assert_eq!(app.doc.text, "前后");
        app.live.history(&mut app.doc.text, true);
        assert_eq!(app.doc.text, original);
    }

    #[test]
    fn menu_format_persists_and_clears_without_removing_links() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("menu.md");
        let original = "正文 [链接](a.md) 和 `代码`";
        std::fs::write(&path, original).unwrap();
        app.run(&ctx, Action::Open(path.clone()));
        for cmd in [
            Color(0),
            Color(1),
            Color(2),
            Color(3),
            Math,
            Comment,
            Code,
            Bold,
            Italic,
            Strike,
        ] {
            app.select_range(0..2);
            app.menu_action(cmd);
            assert_ne!(app.doc.text, original);
            assert_eq!(app.live.text(), "正文 链接 和 代码");
            app.menu_action(Clear);
            assert_eq!(app.doc.text, original);
        }
        app.menu_action(All);
        app.menu_action(Bold);
        let bold = app.doc.text.clone();
        app.menu_action(Clear);
        assert_eq!(app.doc.text, "正文 [链接](a.md) 和 代码");
        app.live.history(&mut app.doc.text, true);
        assert_eq!(app.doc.text, bold);
        app.doc.auto_save().unwrap();
        assert_eq!(Document::load(&path).unwrap().text, bold);
    }

    #[test]
    fn paste_as_text_keeps_one_cell_and_find_uses_selection() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        let original = "|列一|列二|\n|---|---|\n|甲|乙|";
        app.doc.text = original.into();
        app.refresh_source();
        let index = app.live.visible_offset(original.find('甲').unwrap());
        app.select_range(index..index + 1);
        app.menu_action(Find);
        assert_eq!(app.editor.query, "甲");
        app.replace_selected("北京\t南京", false);
        assert!(app.doc.text.contains("|北京 南京|乙|"), "{}", app.doc.text);
        app.live.history(&mut app.doc.text, true);
        assert_eq!(app.doc.text, original);
        app.select_range(index..index + 1);
        app.replace_selected("北京\t南京", true);
        assert!(app.doc.text.contains("南京") && !app.doc.text.contains('乙'));
        app.live.history(&mut app.doc.text, true);
        assert_eq!(app.doc.text, original);
    }

    #[test]
    fn recolor_partial_selection_and_clear_only_that_range() {
        let mut doc = String::from("<mark>春日来信</mark>");
        let mut l = live::Live::new(&doc);
        l.selection = 1..3;
        l.format(&mut doc, marks::OPEN[2], "</mark>", "");
        assert_eq!(
            doc,
            format!(
                "<mark>春</mark>{}日来</mark><mark>信</mark>",
                marks::OPEN[2]
            )
        );
        l.clear_format(&mut doc);
        assert_eq!(doc, "<mark>春</mark>日来<mark>信</mark>");
        l.history(&mut doc, true);
        l.history(&mut doc, true);
        assert_eq!(doc, "<mark>春日来信</mark>");
        let value = "单价 $25 和 $40，`%%示例%%`，%%备注%%，$x_1$";
        assert_eq!(
            live::Live::new(value).text(),
            "单价 $25 和 $40，%%示例%%，备注，x_1"
        );
    }
    #[test]
    fn right_click_preserves_selection_and_runs_submenu_once() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        app.doc.text = "春天的风".into();
        app.refresh_source();
        app.select_range(0..2);
        let frame = |app: &mut EditorApp, events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1160., 800.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx),
            );
        };
        let button = |pos, button, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let point = pos2(350., 90.);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, button(point, PointerButton::Secondary, true));
        frame(&mut app, button(point, PointerButton::Secondary, false));
        assert!(app.context_menu.is_some());
        assert_eq!(app.live.selection, 0..2);
        let format = point + vec2(85., 88.);
        frame(&mut app, vec![Event::PointerMoved(format)]);
        frame(&mut app, vec![]);
        assert!(app.context_menu.as_ref().unwrap().branch == Some(Format));
        let bold = point + vec2(252., 88.);
        frame(&mut app, vec![Event::PointerMoved(bold)]);
        frame(&mut app, button(bold, PointerButton::Primary, true));
        frame(&mut app, button(bold, PointerButton::Primary, false));
        assert!(app.context_menu.is_none());
        assert_eq!(app.doc.text, "**春天**的风");
        app.live.history(&mut app.doc.text, true);
        assert_eq!(app.doc.text, "春天的风");
        let escape = || {
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]
        };
        app.select_range(0..0);
        frame(&mut app, vec![]);
        frame(&mut app, escape());
        frame(&mut app, vec![]);
        frame(&mut app, button(point, PointerButton::Secondary, true));
        frame(&mut app, button(point, PointerButton::Secondary, false));
        assert_eq!(app.live.selection, 4..4);
        assert!(app.context_menu.is_some());
        frame(&mut app, escape());
        assert!(app.context_menu.is_none());
        assert_eq!(app.doc.text, "春天的风");
    }
}
