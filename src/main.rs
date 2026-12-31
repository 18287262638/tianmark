#![windows_subsystem = "windows"]
mod association;
mod chrome;
mod context_menu;
mod document;
mod editor;
mod emoji;
mod links;
mod lite;
mod live;
mod markdown;
mod marks;
mod math;
mod media;
mod picker;
use picker::Purpose;
mod platform;
mod remote;
mod rtf;
mod selection_scroll;
mod settings;
mod theme;
use document::Document;
use editor::Editor;
use egui::*;
use markdown::{Page, Pictures};
use settings::Settings;
use std::path::PathBuf;
use theme::*;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Live,
    Read,
    Split,
    Edit,
}
enum Action {
    New,
    Open(PathBuf),
    Quit,
    Guide,
}
const RAIL_MIN: u16 = 200;
const RAIL_MAX: u16 = 520;
struct EditorApp {
    doc: Document,
    page: Page,
    sections: live::long::Sections,
    outline_dirty: bool,
    drafts_loaded: bool,
    images: Pictures,
    editor: Editor,
    live: live::Live,
    mode: Mode,
    side: bool,
    rail_width: f32,
    toolbar: bool,
    settings: Option<Settings>,
    settings_error: Option<String>,
    settings_page: settings::PageKind,
    columns: usize,
    blink: bool,
    settings_paths: Vec<PathBuf>,
    size: f32,
    active: usize,
    jump: Option<usize>,
    recent: Vec<PathBuf>,
    serial: u64,
    pending: Option<Action>,
    picker: Option<picker::Picker>,
    revision: u64,
    dirty_state: (u64, bool),
    timer: Option<(u64, std::time::Instant)>,
    blocked: bool,
    composing: bool,
    exiting: bool,
    error: Option<String>,
    more: bool,
    context_menu: Option<context_menu::Menu>,
    logo: TextureHandle,
}

impl EditorApp {
    fn new(ctx: &Context) -> Self {
        Self::with_settings_paths(ctx, Settings::paths())
    }
    fn with_settings_paths(ctx: &Context, settings_paths: Vec<PathBuf>) -> Self {
        setup(ctx);
        let prefs = Settings::load(&settings_paths);
        apply(ctx, prefs.night, prefs.en);
        ctx.style_mut(|s| s.visuals.text_cursor.blink = prefs.blink);
        let mut error = None;
        let doc = std::env::args_os()
            .skip(1)
            .find(|s| s != "--gpu")
            .filter(|_| !cfg!(test))
            .map(PathBuf::from)
            .map(|p| {
                Document::load(&p).unwrap_or_else(|e| {
                    error = Some(e);
                    Document::guide()
                })
            })
            .unwrap_or_else(Document::guide);
        let mut recent = Vec::new();
        if let Some(p) = &doc.path {
            recent.retain(|s| s != p);
            recent.insert(0, p.clone());
        }
        let (sections, live) = live::long::Sections::open(&doc.text);
        Self {
            live,
            sections,
            outline_dirty: true,
            drafts_loaded: false,
            page: Page::default(),
            doc,
            images: Pictures::default(),
            editor: Editor::default(),
            mode: Mode::Live,
            side: prefs.sidebar,
            rail_width: prefs.rail_width,
            toolbar: prefs.toolbar,
            settings: None,
            settings_error: None,
            settings_page: settings::PageKind::General,
            columns: prefs.columns,
            blink: prefs.blink,
            size: prefs.size,
            settings_paths,
            active: 0,
            jump: None,
            recent,
            serial: 0,
            pending: None,
            timer: None,
            revision: 0,
            dirty_state: (0, false),
            blocked: false,
            composing: false,
            picker: None,
            exiting: false,
            error,
            more: false,
            context_menu: None,
            logo: ctx.load_texture(env!("CARGO_PKG_NAME"), logo_image(), TextureOptions::LINEAR),
        }
    }
    fn remember(&mut self) {
        if let Some(p) = &self.doc.path {
            self.recent.retain(|f| f != p);
            self.recent.insert(0, p.clone());
            self.recent.truncate(5);
        }
    }
    fn pick(&mut self, purpose: Purpose) {
        if self.picker.is_some() {
            return;
        }
        let name = PathBuf::from(self.doc.name()).with_extension("md");
        let dir = if self.doc.draft {
            None
        } else {
            self.doc
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_owned())
        };
        self.picker = Some(picker::Picker::start(
            purpose,
            name.to_string_lossy().into_owned(),
            dir,
        ));
    }
    fn save(&mut self, as_new: bool) -> bool {
        if as_new || self.doc.draft || self.doc.imported || self.doc.path.is_none() {
            self.pick(Purpose::Save);
            return false;
        }
        self.flush()
    }
    fn flush(&mut self) -> bool {
        if self.doc.dirty() {
            if let Err(e) = self.doc.auto_save() {
                self.error = Some(e);
                self.blocked = true;
                self.timer = None;
                return false;
            }
            self.remember();
        }
        self.dirty_state = (self.revision, false);
        self.blocked = false;
        self.timer = None;
        true
    }
    fn save_paused(&self) -> bool {
        self.blocked || self.composing || self.pending.is_some()
    }
    fn save_deadline(&self) -> Option<std::time::Instant> {
        if self.save_paused() {
            return None;
        }
        self.timer.map(|(_, deadline)| deadline)
    }
    fn schedule(&mut self, ctx: &Context) {
        // Compare the saved snapshot once per edit, never on a scroll or cursor blink.
        if self.dirty_state.0 != self.revision {
            self.dirty_state = (self.revision, self.doc.dirty());
        }
        if !self.dirty_state.1 {
            self.timer = None;
            self.blocked = false;
            return;
        }
        if self.save_paused() {
            return;
        }
        let stamp = self.revision;
        let now = std::time::Instant::now();
        if !self.timer.is_some_and(|(s, _)| s == stamp) {
            self.timer = Some((stamp, now + std::time::Duration::from_millis(800)));
        }
        let deadline = self.timer.unwrap().1;
        if deadline <= now {
            self.flush();
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(deadline - now);
        }
    }
    fn request(&mut self, ctx: &Context, action: Action) {
        if self.doc.dirty() && (self.blocked || !self.flush()) {
            self.pending = Some(action)
        } else {
            self.run(ctx, action)
        }
    }
    fn run(&mut self, ctx: &Context, action: Action) {
        self.context_menu = None;
        let create = matches!(action, Action::New);
        self.doc = match action {
            Action::New => Document::default(),
            Action::Open(p) => match Document::load(&p) {
                Ok(doc) => doc,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            },
            Action::Quit => {
                self.exiting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            Action::Guide => Document::guide(),
        };
        ctx.data_mut(|d| {
            d.remove_by_type::<egui::text_edit::TextEditState>();
        });
        self.serial += 1;
        self.dirty_state = (self.revision, false);
        self.blocked = false;
        self.timer = None;
        self.composing = false;
        self.jump = None;
        self.active = 0;
        self.mode = Mode::Live;
        (self.sections, self.live) = live::long::Sections::open(&self.doc.text);
        self.page = Page::default();
        self.outline_dirty = true;
        self.editor = Editor::default();
        if create {
            self.live.target = Some(0..0);
        }
        self.images = Pictures::default();
        self.remember();
        ctx.request_repaint();
    }
    fn open(&mut self, ctx: &Context) {
        self.pick(Purpose::Open);
        ctx.request_repaint();
    }
    fn insert_image(&mut self, bytes: Result<Vec<u8>, String>) {
        let res = (|| -> Result<(), String> {
            let bytes = bytes?;
            if self.doc.path.is_none() || self.doc.imported {
                self.doc.auto_save()?;
                self.remember();
            }
            let markdown = media::attach(self.doc.path.as_deref().unwrap(), &bytes)?;
            self.set_mode(Mode::Live);
            self.live_edit(|l, s| l.insert_block(s, &markdown));
            Ok(())
        })();
        if let Err(e) = res {
            self.error = Some(e);
        }
    }
    fn poll_picker(&mut self, ctx: &Context) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let purpose = picker.purpose;
        let Some(out) = picker.show(ctx) else { return };
        self.picker = None;
        match out {
            picker::Answer::Pick(p) => match purpose {
                Purpose::Open => self.request(ctx, Action::Open(p)),
                Purpose::Image => self.insert_image(media::load(&p)),
                Purpose::Save => match self.doc.save(&p) {
                    Ok(()) => {
                        self.images = Pictures::default();
                        self.blocked = false;
                        self.dirty_state = (self.revision, false);
                        self.remember();
                        if let Some(action) = self.pending.take() {
                            self.run(ctx, action);
                        }
                    }
                    Err(e) => self.error = Some(e),
                },
            },
            picker::Answer::Cancel => {}
        }
        ctx.request_repaint();
    }
    fn live_edit(&mut self, op: impl FnOnce(&mut live::Live, &mut String)) {
        self.sections.edit(&mut self.live, &mut self.doc.text, op);
        self.editor.invalidate_search();
        self.revision += 1;
        self.outline_dirty = true;
    }
    fn refresh_source(&mut self) {
        self.revision += 1;
        self.live = live::Live::new(&self.doc.text);
        self.outline_dirty = true;
        if self.mode == Mode::Split {
            self.page = Page::parse(&self.doc.text);
            self.outline_dirty = false;
        }
    }
    fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        self.editor.finding = false;
        self.editor.target = None;
        if self.live.editing_math() {
            self.sections
                .edit(&mut self.live, &mut self.doc.text, |l, s| {
                    l.finish_math(s);
                    l.target = None;
                });
        }
        self.mode = m;
        if self.sections.enabled() {
            self.sections
                .mode(&mut self.live, matches!(m, Mode::Edit | Mode::Split));
        } else if matches!(m, Mode::Read | Mode::Split) {
            self.page = Page::parse(&self.doc.text);
            self.outline_dirty = false;
        } else {
            self.page = Page::default();
            self.outline_dirty = true;
        }
    }
    fn find(&mut self) {
        if self.mode == Mode::Read {
            self.set_mode(Mode::Live);
        }
        self.editor.invalidate_search();
        self.editor.finding = true;
        self.editor.focus = true;
    }
    fn apply_format(&mut self, left: &str, right: &str, hint: &str) {
        self.editor.finding = false;
        if self.mode == Mode::Live {
            if left == "[" {
                self.live.url = Some(String::new());
                return;
            }
            self.live_edit(|l, s| l.format(s, left, right, hint));
        } else {
            self.editor.format(&mut self.doc.text, left, right, hint);
            self.refresh_source();
        }
    }
    fn shortcuts(&mut self, ctx: &Context) {
        let key = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        let ctrl = Modifiers::CTRL;
        if (self.sections.enabled() || (self.mode == Mode::Live && !self.editing(ctx)))
            && !self.editor.finding
        {
            let home = key(ctrl, Key::Home);
            if home || key(ctrl, Key::End) {
                let at = if home { 0 } else { self.doc.text.len() };
                let reading = !self.editing(ctx);
                self.sections.goto(&mut self.live, &self.doc.text, at, 0);
                if reading {
                    self.live.reveal_only();
                }
            } else {
                self.sections
                    .boundary(&mut self.live, &self.doc.text, ctx, self.serial);
            }
        }
        if key(ctrl, Key::Comma) {
            self.open_settings();
            self.more = false;
            return;
        }
        if key(ctrl | Modifiers::SHIFT, Key::B) {
            self.side = !self.side
        }
        if key(ctrl | Modifiers::SHIFT, Key::F) {
            self.set_mode(Mode::Live);
            self.toolbar = !self.toolbar
        }
        if key(Modifiers::NONE, Key::Escape) {
            if self.live.editing_math() {
                self.sections
                    .edit(&mut self.live, &mut self.doc.text, |l, s| l.finish_math(s));
                return;
            }
            if !self.more && !self.editor.finding {
                if self.mode != Mode::Live {
                    self.set_mode(Mode::Live)
                } else if self.editing(ctx) {
                    self.live_edit(|l, s| l.exit_table(s));
                }
                if let Some(id) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(id))
                }
            }
            self.more = false;
            self.editor.finding = false;
        }
        if key(ctrl | Modifiers::SHIFT, Key::S) {
            self.save(true);
        } else if key(ctrl, Key::S) {
            self.save(false);
        }
        if key(ctrl, Key::O) {
            self.open(ctx)
        }
        if key(ctrl, Key::N) {
            self.request(ctx, Action::New)
        }
        if key(ctrl, Key::F) {
            self.find()
        }
        if key(ctrl, Key::Num1) {
            self.set_mode(Mode::Live)
        }
        if key(ctrl, Key::Num2) {
            self.set_mode(Mode::Split)
        }
        if key(ctrl, Key::Num3) {
            self.set_mode(Mode::Edit)
        }
        if key(ctrl, Key::Num4) {
            self.set_mode(Mode::Read)
        }
        if self.mode == Mode::Live && !self.editor.finding {
            let block = key(ctrl | Modifiers::SHIFT, Key::M);
            if block || key(ctrl, Key::M) {
                self.live_edit(|l, s| l.insert_math(s, block));
            }
            if key(ctrl, Key::K) {
                self.apply_format("[", tr("](地址)", "](url)"), tr("文字", "Text"));
            }
            if key(ctrl | Modifiers::SHIFT, Key::X) {
                self.apply_format("~~", "~~", tr("删除线", "Strike"));
            }
            if key(ctrl, Key::T) {
                self.live_edit(|l, s| l.insert_table(s));
            }
            if key(ctrl | Modifiers::SHIFT, Key::I) {
                self.pick(Purpose::Image);
            }
        }
        if self.mode != Mode::Read
            && !self.editor.finding
            && (self.mode == Mode::Live || self.sections.enabled())
        {
            let redo = key(ctrl | Modifiers::SHIFT, Key::Z) || key(ctrl, Key::Y);
            if redo || key(ctrl, Key::Z) {
                self.sections
                    .history(&mut self.live, &mut self.doc.text, !redo);
                self.revision += 1;
                self.editor.invalidate_search();
                self.outline_dirty = true;
            }
        }
        if self.mode != Mode::Read
            && !self.editor.finding
            && (self.mode == Mode::Live || !self.sections.enabled())
        {
            if key(ctrl, Key::B) {
                self.apply_format("**", "**", tr("粗体", "Bold"))
            }
            if key(ctrl, Key::I) {
                self.apply_format("*", "*", tr("斜体", "Italic"))
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(p) = dropped {
            if media::supported(&p) {
                self.insert_image(media::load(&p))
            } else {
                self.request(ctx, Action::Open(p));
            }
        }
    }
    fn dialogs(&mut self, ctx: &Context) {
        if self.settings.is_some() {
            self.settings_dialog(ctx)
        } else if self.picker.is_some() {
            self.poll_picker(ctx);
        } else if let Some(err) = self.error.clone() {
            let modal = Modal::new(Id::new("error")).show(ctx, |ui| {
                ui.set_width(360.);
                label(
                    ui,
                    tr("无法完成操作", "Could not complete the action"),
                    18.,
                    ink(),
                );
                ui.add_space(8.);
                ui.label(err);
                ui.add_space(8.);
                if button(ui, None, tr("知道了", "OK"), 84., true, tr("关闭", "Close")) {
                    self.error = None;
                }
            });
            if modal.should_close() {
                self.error = None;
            }
        } else if let Some(url) = &mut self.live.url {
            let mut apply = false;
            let modal = Modal::new(Id::new("link")).show(ctx, |ui| {
                ui.set_width(340.);
                label(ui, tr("链接地址", "Link address"), 18., ink());
                let field = ui.add(
                    TextEdit::singleline(url)
                        .desired_width(330.)
                        .hint_text("https://"),
                );
                field.request_focus();
                apply = button(
                    ui,
                    None,
                    tr("插入", "Insert"),
                    76.,
                    true,
                    tr("添加链接", "Add link"),
                ) || ui.input(|i| i.key_pressed(Key::Enter));
            });
            if apply && !url.trim().is_empty() {
                let suffix = format!("]({})", url.trim().replace(' ', "%20").replace(')', "%29"));
                self.live.url = None;
                self.live_edit(|l, s| l.format(s, "[", &suffix, tr("链接", "Link")));
            } else if modal.should_close() {
                self.live.url = None;
            }
        } else if self.pending.is_some() {
            let modal = Modal::new(Id::new("dirty")).show(ctx, |ui| {
                ui.set_width(360.);
                label(ui, tr("保存对文档的更改？", "Save changes?"), 18., ink());
                ui.add_space(8.);
                ui.label(format!(
                    "{}  {}",
                    self.doc.name(),
                    tr("还有未保存的内容。", "has unsaved changes.")
                ));
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if button(
                        ui,
                        None,
                        tr("另存为", "Save as"),
                        85.,
                        true,
                        tr("保存并继续", "Save and continue"),
                    ) && self.save(true)
                    {
                        if let Some(action) = self.pending.take() {
                            self.run(ctx, action);
                        }
                    }
                    if button(
                        ui,
                        None,
                        tr("放弃更改", "Discard"),
                        97.,
                        false,
                        tr("放弃修改并继续", "Discard changes and continue"),
                    ) {
                        if let Some(action) = self.pending.take() {
                            self.run(ctx, action);
                        }
                    }
                    if button(
                        ui,
                        None,
                        tr("取消", "Cancel"),
                        76.,
                        false,
                        tr("返回文档", "Back to document"),
                    ) {
                        self.pending = None;
                    }
                });
            });
            if modal.should_close() {
                self.pending = None;
            }
        }
    }
    fn sidebar(&mut self, ctx: &Context) {
        if !self.drafts_loaded {
            self.drafts_loaded = true;
            for p in Document::drafts() {
                if !self.recent.contains(&p) {
                    self.recent.push(p)
                }
            }
            self.recent.truncate(5);
        }
        if self.outline_dirty {
            self.page = Page::outline(&self.doc.text, self.sections.enabled());
            self.outline_dirty = false;
        }
        // Leave room for editing and table controls even in a snapped window.
        let max_width =
            (ctx.available_rect().width() - 440.).clamp(f32::from(RAIL_MIN), f32::from(RAIL_MAX));
        let rail_panel = SidePanel::left("rail")
            .resizable(true)
            .default_width(self.rail_width)
            .width_range(f32::from(RAIL_MIN)..=max_width)
            .frame(
                Frame::new()
                    .fill(rail())
                    .inner_margin(Margin::symmetric(13, 15)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(2.);
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                    ui.painter().image(
                        self.logo.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        WHITE,
                    );
                    ui.add_space(3.);
                    label(ui, app_name(), 17., ink());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(
                            ui,
                            Some(Icon::Panel),
                            "",
                            34.,
                            false,
                            tr("收起侧栏", "Hide sidebar"),
                        ) {
                            self.side = false;
                        }
                    });
                });
                ui.add_space(18.);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.;
                    let width = ((ui.available_width() - 7.) * 0.5).floor();
                    for (icon, text, tip) in [
                        (
                            Icon::Add,
                            tr("新建", "New"),
                            tr("新建  Ctrl+N", "New  Ctrl+N"),
                        ),
                        (
                            Icon::Folder,
                            tr("打开", "Open"),
                            tr("打开  Ctrl+O", "Open  Ctrl+O"),
                        ),
                    ] {
                        if Frame::new()
                            .fill(paper())
                            .corner_radius(17)
                            .show(ui, |ui| button(ui, Some(icon), text, width, false, tip))
                            .inner
                        {
                            if matches!(icon, Icon::Add) {
                                self.request(ctx, Action::New)
                            } else {
                                self.open(ctx)
                            }
                        }
                    }
                });
                ui.add_space(20.);
                section(ui, Icon::List, tr("文档大纲", "Outline"));
                ui.add_space(3.);
                let h = (ui.available_height() - 205.).max(96.);
                ScrollArea::vertical()
                    .id_salt("outline")
                    .max_height(h)
                    .auto_shrink([false, false])
                    .show_rows(ui, 32., self.page.outline.len().max(1), |ui, rows| {
                        if self.page.outline.is_empty() {
                            ui.colored_label(
                                muted(),
                                tr("  添加标题后显示大纲", "  Add a heading to begin"),
                            );
                        }
                        for (i, (level, title, idx, byte)) in self
                            .page
                            .outline
                            .iter()
                            .enumerate()
                            .skip(rows.start)
                            .take(rows.len())
                        {
                            let indent = 9. + level.saturating_sub(1) as f32 * 11.;
                            if nav(ui, title, self.active == i, indent, None) {
                                self.jump = if matches!(self.mode, Mode::Edit | Mode::Live) {
                                    None
                                } else {
                                    Some(*idx)
                                };
                                if self.mode == Mode::Live || self.sections.enabled() {
                                    self.sections.goto(&mut self.live, &self.doc.text, *byte, 0);
                                    self.live.reveal_only();
                                } else if self.mode != Mode::Read {
                                    let offset = self.doc.text[..*byte].chars().count();
                                    self.editor.target = Some(offset..offset);
                                }
                                self.active = i;
                            }
                        }
                    });
                ui.add_space(8.);
                ui.separator();
                ui.add_space(10.);
                section(ui, Icon::Clock, tr("最近打开", "Recent"));
                let mut action = None;
                ScrollArea::vertical()
                    .id_salt("recent")
                    .max_height(104.)
                    .show(ui, |ui| {
                        for p in &self.recent {
                            let name = p.file_name().unwrap_or_default().to_string_lossy();
                            if nav(ui, &name, false, 33., Some(Icon::File)) {
                                action = Some(Action::Open(p.clone()));
                            }
                        }
                        if nav(
                            ui,
                            tr("入门指南.md", "Getting started.md"),
                            false,
                            33.,
                            Some(Icon::Book),
                        ) {
                            action = Some(Action::Guide)
                        }
                    });
                if let Some(action) = action {
                    self.request(ctx, action)
                }
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(6.);
                        let (r, _) = ui.allocate_exact_size(vec2(18., 22.), Sense::hover());
                        draw(ui.painter(), r.center(), Icon::Lock, 17., muted());
                        ui.label(
                            RichText::new(tr("仅本地存储", "Local only"))
                                .color(muted())
                                .size(13.),
                        );
                    });
                });
            });
        self.rail_width = rail_panel.response.rect.width();
    }
    fn editing(&self, ctx: &Context) -> bool {
        let serial = self.sections.serial(self.serial);
        ctx.memory(|m| {
            m.has_focus(Id::new(("live", serial))) || m.has_focus(Id::new(("cell", serial)))
        })
    }
    fn page_keys(&self, ui: &mut Ui) {
        if self.editor.finding
            || self.more
            || self.settings.is_some()
            || self.picker.is_some()
            || self.pending.is_some()
            || self.error.is_some()
            || self.live.url.is_some()
            || ui.ctx().wants_keyboard_input()
        {
            return;
        }
        let delta = ui.input_mut(|i| {
            let mut take = |key| i.consume_key(Modifiers::NONE, key);
            if take(Key::PageDown) || take(Key::Space) {
                -0.9
            } else if take(Key::PageUp) {
                0.9
            } else if take(Key::ArrowDown) {
                -0.1
            } else if take(Key::ArrowUp) {
                0.1
            } else {
                0.
            }
        });
        if delta != 0. {
            ui.scroll_with_delta(vec2(0., delta * ui.clip_rect().height()));
        }
    }
    fn body(&mut self, ui: &mut Ui) {
        if self.editor.finding {
            if self.sections.enabled() {
                self.editor.search(ui, &self.doc.text);
                self.editor.target = None;
                if let Some(byte) = self.editor.byte_target.take() {
                    self.sections.goto(
                        &mut self.live,
                        &self.doc.text,
                        byte,
                        self.editor.query.len(),
                    );
                }
            } else if self.mode == Mode::Live {
                self.editor.search(ui, self.live.text());
                if let Some(target) = self.editor.target.take() {
                    self.live.target = Some(target);
                }
            } else {
                self.editor.search(ui, &self.doc.text);
            }
        }
        if self.mode != Mode::Read {
            if self.toolbar && self.mode == Mode::Live {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    for (name, left, right, hint, tip) in [
                        (
                            "H1",
                            "# ",
                            "",
                            tr("标题", "Heading"),
                            tr("一级标题", "Heading 1"),
                        ),
                        (
                            "H2",
                            "## ",
                            "",
                            tr("标题", "Heading"),
                            tr("二级标题", "Heading 2"),
                        ),
                        (
                            "B",
                            "**",
                            "**",
                            tr("粗体", "Bold"),
                            tr("粗体  Ctrl+B", "Bold  Ctrl+B"),
                        ),
                        (
                            "I",
                            "*",
                            "*",
                            tr("斜体", "Italic"),
                            tr("斜体  Ctrl+I", "Italic  Ctrl+I"),
                        ),
                        (
                            "S",
                            "~~",
                            "~~",
                            tr("删除线", "Strike"),
                            tr("删除线", "Strike"),
                        ),
                        (
                            "</>",
                            "`",
                            "`",
                            tr("代码", "Code"),
                            tr("行内代码", "Inline code"),
                        ),
                        (
                            tr("引用", "Quote"),
                            "> ",
                            "",
                            tr("引用", "Quote"),
                            tr("引用", "Quote"),
                        ),
                        (
                            tr("列表", "List"),
                            "- ",
                            "",
                            tr("条目", "Item"),
                            tr("列表", "List"),
                        ),
                        (
                            tr("任务", "Task"),
                            "- [ ] ",
                            "",
                            tr("待办", "To do"),
                            tr("任务列表", "Task list"),
                        ),
                        (
                            tr("链接", "Link"),
                            "[",
                            tr("](地址)", "](url)"),
                            tr("文字", "Text"),
                            tr("链接", "Link"),
                        ),
                    ] {
                        if button(
                            ui,
                            None,
                            name,
                            if name.len() >= 4 { 58. } else { 38. },
                            false,
                            tip,
                        ) {
                            self.apply_format(left, right, hint)
                        }
                    }
                    if self.mode == Mode::Live {
                        if button(
                            ui,
                            None,
                            "∑",
                            38.,
                            false,
                            tr("行内公式  Ctrl+M", "Inline math  Ctrl+M"),
                        ) {
                            self.live_edit(|l, s| l.insert_math(s, false));
                        }
                        if button(
                            ui,
                            None,
                            tr("表格", "Table"),
                            54.,
                            false,
                            tr("插入三行三列表格  Ctrl+T", "Insert a 3×3 table  Ctrl+T"),
                        ) {
                            self.live_edit(|l, s| l.insert_table(s));
                        }
                        if button(
                            ui,
                            None,
                            tr("图片", "Image"),
                            54.,
                            false,
                            tr("从本地插入图片  Ctrl+Shift+I", "Local image  Ctrl+Shift+I"),
                        ) {
                            self.pick(Purpose::Image);
                        }
                        for (title, cmd, tip) in [
                            ("1.", "1. ", tr("有序列表", "Ordered list")),
                            (
                                tr("缩进", "Indent"),
                                "indent",
                                tr("嵌套列表或引用  Tab", "Indent list or quote  Tab"),
                            ),
                            (
                                tr("减少", "Outdent"),
                                "outdent",
                                tr("减少一级缩进  Shift+Tab", "Outdent  Shift+Tab"),
                            ),
                        ] {
                            if button(ui, None, title, 64., false, tip) {
                                self.live_edit(|l, s| l.block_format(s, cmd));
                            }
                        }
                    }
                });
            }
            if self.mode == Mode::Live
                && self.editing(ui.ctx())
                && self.live.table_index().is_some()
            {
                // Use the existing header strip. Focusing a cell must not move
                // the row underneath the pointer between press and release.
                let left = if self.side {
                    self.rail_width + 137.
                } else {
                    169.
                };
                let rect = Rect::from_min_max(
                    pos2(left, 5.),
                    pos2(ui.ctx().screen_rect().right() - 55., 41.),
                );
                let mut strip =
                    ui.new_child(UiBuilder::new().max_rect(rect).id_salt("table-tools"));
                strip.set_clip_rect(rect);
                ScrollArea::horizontal()
                    .id_salt("cell-commands")
                    .max_width(rect.width())
                    .show(&mut strip, |ui| {
                        self.sections
                            .edit(&mut self.live, &mut self.doc.text, |l, s| {
                                l.table_bar(ui, s)
                            })
                    });
            }
        }
        let remaining = ui.available_size();
        let rect = Rect::from_min_size(
            ui.next_widget_position(),
            vec2(remaining.x, remaining.y.max(120.)),
        );
        let split = self.mode == Mode::Split;
        let secondary = ui.rect_contains_pointer(rect)
            && ui.input(|i| i.pointer.secondary_pressed())
            && !self.composing
            && !self.more
            && self.mode != Mode::Read
            && (!split
                || ui.input(|i| {
                    i.pointer
                        .interact_pos()
                        .is_some_and(|p| p.x < rect.center().x - 7.)
                }));
        // TextEdit moves its caret on any pointer press. Remember the range
        // before it handles the secondary button, including in table cells.
        let saved = secondary.then(|| (self.sections.serial(self.serial), self.menu_selection()));
        let width = if split {
            (rect.width() - 14.) * 0.5
        } else {
            rect.width()
        };
        if self.mode == Mode::Live || self.sections.enabled() {
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
            Frame::new()
                .inner_margin(Margin::same(8))
                .show(&mut child, |ui| {
                    ui.set_min_size(ui.available_size());
                    let area = ScrollArea::vertical()
                        .id_salt(("live", self.serial))
                        .animated(!self.sections.enabled())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.page_keys(ui);
                            ui.add_space(12.);
                            let inset = if split {
                                12.
                            } else {
                                ((ui.available_width() - self.size * self.columns as f32).max(0.)
                                    * 0.5)
                                    .max(26.)
                            };
                            let mut column = ui.available_rect_before_wrap();
                            column.min.x += inset;
                            column.max.x -= inset;
                            ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                                let finding = self.editor.finding;
                                let options = live::ViewOptions {
                                    size: self.size,
                                    serial: self.serial,
                                    compact: false,
                                    locked: false,
                                    find: finding.then_some((
                                        self.editor.query.as_str(),
                                        self.editor.current,
                                    )),
                                };
                                let dir = self.doc.path.as_deref().and_then(|p| p.parent());
                                let changed = if self.sections.enabled() {
                                    self.sections.draw(
                                        ui,
                                        &mut self.live,
                                        &mut self.doc.text,
                                        live::long::FrameData {
                                            options,
                                            images: &mut self.images,
                                            dir,
                                            mode: self.mode,
                                        },
                                    )
                                } else {
                                    self.live.draw(
                                        ui,
                                        &mut self.doc.text,
                                        options,
                                        &mut self.images,
                                        dir,
                                    )
                                };
                                if changed {
                                    self.revision += 1;
                                    ui.ctx().data_mut(|d| {
                                        d.remove::<egui::text_edit::TextEditState>(Id::new((
                                            "editor",
                                            self.serial,
                                        )))
                                    });
                                    self.outline_dirty = true;
                                    self.editor.invalidate_search();
                                    ui.ctx().request_discard("reflow rich text after an edit");
                                }
                                self.active = self
                                    .page
                                    .outline
                                    .partition_point(|v| {
                                        if self.sections.enabled() {
                                            v.3 <= self.sections.first_visible
                                        } else {
                                            v.3 <= self.live.caret_source()
                                        }
                                    })
                                    .saturating_sub(1);
                                ui.add_space(38.);
                            });
                        });
                    let serial = self.sections.serial(self.serial);
                    let cell = Id::new(("cell", serial));
                    if ui.ctx().is_being_dragged(cell) {
                        selection_scroll::follow(ui.ctx(), area, cell, true);
                    } else {
                        selection_scroll::follow(
                            ui.ctx(),
                            area,
                            Id::new(("live", serial)),
                            self.sections.enabled(),
                        );
                    }
                });
        } else if self.mode != Mode::Read {
            let area = Rect::from_min_size(rect.min, vec2(width, rect.height()));
            let mut child = ui.new_child(UiBuilder::new().max_rect(area));
            Frame::new().inner_margin(20).show(&mut child, |ui| {
                ui.set_min_size(ui.available_size());
                if self
                    .editor
                    .show(ui, &mut self.doc.text, self.serial, self.size - 1.)
                {
                    self.refresh_source();
                    self.editor.invalidate_search();
                    ui.ctx().request_repaint();
                }
                if !split {
                    let pos = self
                        .doc
                        .text
                        .char_indices()
                        .nth(self.editor.selection.start)
                        .map_or(self.doc.text.len(), |p| p.0);
                    self.active = self
                        .page
                        .outline
                        .partition_point(|v| v.3 <= pos)
                        .saturating_sub(1);
                }
            });
        }
        if !self.sections.enabled() && matches!(self.mode, Mode::Read | Mode::Split) {
            let area = Rect::from_min_size(
                pos2(rect.right() - width, rect.top()),
                vec2(width, rect.height()),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(area));
            Frame::new()
                .inner_margin(Margin::symmetric(12, 12))
                .show(&mut child, |ui| {
                    ui.set_min_size(ui.available_size());
                    let scroll = ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt(("page", self.serial))
                        .show(ui, |ui| {
                            if !split {
                                self.page_keys(ui);
                            }
                            ui.add_space(if split { 7. } else { 18. });
                            let width = ui.available_width();
                            let inset = ((width - self.size * self.columns as f32) * 0.5)
                                .max(if split { 12. } else { 28. });
                            let mut column = ui.available_rect_before_wrap();
                            column.min.x += inset;
                            column.max.x -= inset;
                            ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                                self.active = self.page.show(
                                    ui,
                                    self.size,
                                    self.jump.take(),
                                    &mut self.images,
                                    &self.doc,
                                    &self.live,
                                );
                                ui.add_space(40.);
                            });
                        });
                    if let Some(id) = self.page.selection_id() {
                        selection_scroll::follow(ui.ctx(), scroll, id, false);
                    }
                });
        }
        if let Some((id, selection)) = saved {
            if id == self.sections.serial(self.serial) && !selection.is_empty() {
                self.select_range(selection);
            }
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                self.context_menu = Some(context_menu::Menu::new(pos));
                ui.ctx().request_repaint();
            }
        }
        ui.allocate_rect(rect, Sense::hover());
    }
}
fn section(ui: &mut Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        ui.add_space(5.);
        let (r, _) = ui.allocate_exact_size(vec2(17., 22.), Sense::hover());
        draw(ui.painter(), r.center(), icon, 16., muted());
        label(ui, title, 13., muted());
    });
}
fn nav(ui: &mut Ui, text: &str, active: bool, indent: f32, icon: Option<Icon>) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    let p = ui.painter();
    if active {
        p.rect_filled(r, 7, selected());
    } else if res.hovered() {
        p.rect_filled(r, 7, selected().gamma_multiply(0.6));
    }
    if let Some(ic) = icon {
        draw(p, r.left_center() + vec2(15., 0.), ic, 17., gray());
    }
    let job = text::LayoutJob::simple(
        text.to_owned(),
        if active { bold(14.) } else { font(14.) },
        if active { ink() } else { gray() },
        f32::INFINITY,
    );
    let g = live::typography::layout(ui, job);
    let pos = r.left_center() + vec2(indent, -g.size().y * 0.5);
    let clipped = p.with_clip_rect(p.clip_rect().intersect(r));
    emoji::paint(&clipped, ui.ctx(), &g, pos);
    clipped.galley(pos, g, ink());
    res.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(text)
        .clicked()
}

impl EditorApp {
    fn update(&mut self, ctx: &Context) {
        crate::links::begin_frame(ctx);
        self.images.remote.poll(ctx);
        let document_active = self.settings.is_none()
            && self.picker.is_none()
            && self.pending.is_none()
            && self.error.is_none()
            && self.live.url.is_none();
        let owner = if document_active && self.editing(ctx) {
            ctx.memory(|m| m.focused())
        } else {
            None
        };
        let composing = live::typography::prepare_ime(ctx, owner);
        if owner.is_some() || self.mode == Mode::Live || !document_active {
            self.composing = composing;
        } else {
            // The separate source widget uses egui's native preedit buffer.
            ctx.input(|i| {
                for e in &i.events {
                    if let Event::Ime(v) = e {
                        self.composing = matches!(v,ImeEvent::Preedit(s) if !s.is_empty());
                    }
                }
            });
        }
        if !document_active || self.composing || !ctx.input(|i| i.focused) {
            self.context_menu = None;
        }
        if self.context_menu.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.context_menu = None;
        } else if document_active && !self.composing {
            if ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Key { pressed: true, .. }
                            | Event::Paste(_)
                            | Event::Copy
                            | Event::Cut
                            | Event::Text(_)
                            | Event::MouseWheel { .. }
                    )
                })
            }) {
                self.context_menu = None;
            }
            self.shortcuts(ctx);
        }
        let visible = self.side;
        if visible {
            self.sidebar(ctx);
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(if visible {
                        rail()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .inner_margin(if visible {
                        Margin {
                            left: 0,
                            right: 6,
                            top: 6,
                            bottom: 6,
                        }
                    } else {
                        Margin::ZERO
                    }),
            )
            .show(ctx, |ui| {
                Frame::new()
                    .fill(if visible {
                        paper()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .corner_radius(if visible { 14 } else { 0 })
                    .inner_margin(Margin {
                        left: 20,
                        right: 20,
                        top: 42,
                        bottom: 2,
                    })
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.body(ui);
                    });
            });
        if document_active && self.context_menu.is_some() {
            self.show_context_menu(ctx);
        } else {
            self.context_menu = None;
            self.chrome(ctx);
        }
        self.schedule(ctx);
        self.dialogs(ctx);
    }
}
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--register")) {
        if let Err(error) = association::register() {
            eprintln!("{error}");
            std::process::exit(1)
        }
        return;
    }
    platform::start();
}
#[cfg(test)]
mod workflow_tests {
    use super::*;
    fn frame(ctx: &Context, app: &mut EditorApp, events: Vec<Event>) {
        let _ = ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1160., 800.))),
                ..Default::default()
            },
            |ctx| app.update(ctx),
        );
    }
    #[test]
    fn math_block_pairing_keeps_shift_enter_and_source_intact() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        app.run(&ctx, Action::New);
        frame(&ctx, &mut app, vec![]);
        let enter = |modifiers| {
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]
        };
        frame(&ctx, &mut app, vec![Event::Text("$$".into())]);
        frame(&ctx, &mut app, enter(Modifiers::NONE));
        assert!(app.live.editing_math());
        assert_eq!(app.doc.text, "$$\n\n$$");
        frame(&ctx, &mut app, vec![Event::Text("a^2".into())]);
        frame(&ctx, &mut app, enter(Modifiers::SHIFT));
        frame(&ctx, &mut app, vec![Event::Text("+b^2".into())]);
        assert!(app.live.editing_math());
        frame(&ctx, &mut app, enter(Modifiers::NONE));
        assert_eq!(app.doc.text, "$$\na^2\n+b^2\n$$");
        assert!(!app.live.editing_math());
        assert!(!app.live.text().contains('$'));
    }

    #[test]
    fn blank_page_hint_stays_out_of_ime_and_undo() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.run(&ctx, Action::New);
        let render = |app: &mut EditorApp, events: Vec<Event>, focused| {
            let output = ctx.run(
                RawInput {
                    events,
                    focused,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1160., 800.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx),
            );
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="开始写作…"))
        };
        assert!(render(&mut app, vec![], true));
        let preedit = || vec![Event::Ime(ImeEvent::Preedit("pin".into()))];
        assert!(!render(&mut app, preedit(), true));
        assert!(!app.doc.dirty());
        assert!(render(&mut app, vec![Event::Ime(ImeEvent::Disabled)], true));
        render(&mut app, preedit(), false);
        assert_eq!(app.doc.text, "");
        app.live.target = Some(0..0);
        render(&mut app, vec![], true);
        assert!(!render(
            &mut app,
            vec![Event::Ime(ImeEvent::Commit("拼".into()))],
            true
        ));
        assert_eq!(app.doc.text, "拼");
        render(&mut app, vec![ctrl(Key::Z)], true);
        assert!(render(&mut app, vec![], true));
        assert_eq!(app.doc.text, "");
    }
    #[test]
    fn article_clicks_emit_one_browser_request_without_editing() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("links.md");
        let src = "文章 [查看**网页**](https://example.org/page?q=3&lang=zh#part) 。\n\nhttps://example.org/test_a?foo=1&bar=2，结束。\n\n| 名称 | 网站 |\n| --- | --- |\n| 测试 | [表格](https://example.org/cell) |";
        std::fs::write(&path, src).unwrap();
        for mode in [Mode::Live, Mode::Read, Mode::Split] {
            for (label, url) in [
                ("网页", "https://example.org/page?q=3&lang=zh#part"),
                ("/test", "https://example.org/test_a?foo=1&bar=2"),
                ("表格", "https://example.org/cell"),
            ] {
                let ctx = Context::default();
                let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
                app.run(&ctx, Action::Open(path.clone()));
                app.set_mode(mode);
                let mut render = |events| {
                    ctx.run(
                        RawInput {
                            events,
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1160., 800.))),
                            ..Default::default()
                        },
                        |ctx| app.update(ctx),
                    )
                };
                render(vec![]);
                let output = render(vec![]);
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|shape| {
                        let Shape::Text(t) = &shape.shape else {
                            return None;
                        };
                        let g = &t.galley;
                        if !g
                            .job
                            .sections
                            .iter()
                            .any(|s| !s.format.underline.is_empty())
                        {
                            return None;
                        }
                        let end = g.text().find(label)? + label.len();
                        let cur = g.from_ccursor(egui::text::CCursor::new(
                            g.text()[..end].chars().count() - 1,
                        ));
                        let row = &g.rows[cur.rcursor.row];
                        let glyph = &row.glyphs[cur.rcursor.column];
                        Some(t.pos + vec2(glyph.max_x() - 1., row.rect.center().y))
                    })
                    .unwrap_or_else(|| panic!("missing {label} in mode {}", mode as u8));
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                let requests = |out: FullOutput| {
                    out.platform_output
                        .commands
                        .into_iter()
                        .filter_map(|cmd| {
                            if let OutputCommand::OpenUrl(u) = cmd {
                                Some(u.url)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                render(vec![Event::PointerMoved(pos)]);
                assert!(requests(render(vec![button(pos, true)])).is_empty());
                assert_eq!(
                    requests(render(vec![button(pos, false)])),
                    [url],
                    "{label} mode {}",
                    mode as u8
                );
                let end = pos - vec2(15., 0.);
                render(vec![button(pos, true)]);
                render(vec![Event::PointerMoved(end)]);
                assert!(requests(render(vec![button(end, false)])).is_empty());
                assert_eq!(app.doc.text, src);
                assert!(!app.doc.dirty());
            }
        }
    }
    #[test]
    fn click_image_in_document_without_editing_or_persisting_consent() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("preview.md");
        let uri = "https://images.example.org/demo.png";
        let src = format!("![]({uri})\n\n---\n\n## ⌨️ 标题");
        std::fs::write(&path, &src).unwrap();
        for mode in [Mode::Live, Mode::Read] {
            let ctx = Context::default();
            let mut app = EditorApp::new(&ctx);
            app.run(&ctx, Action::Open(path.clone()));
            app.set_mode(mode);
            frame(&ctx, &mut app, vec![]);
            let pos = pos2(264., 88.);
            frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
            assert_eq!(app.images.remote.size(uri, 500.).y, 34.);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    &mut app,
                    vec![Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                frame(&ctx, &mut app, vec![]);
                if app.images.remote.size(uri, 500.).y == 96. {
                    break;
                }
            }
            assert_eq!(app.images.remote.size(uri, 500.).y, 96.);
            assert_eq!(app.doc.text, src);
            assert!(!app.doc.dirty());
            app.run(&ctx, Action::Open(path.clone()));
            frame(&ctx, &mut app, vec![]);
            assert_eq!(app.images.remote.size(uri, 500.).y, 34.);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), src);
        }
    }
    #[test]
    fn outline_drag_reflows_and_preserves_the_document() {
        for (scale, dark) in [(1., false), (1.5, true)] {
            let ctx = Context::default();
            let mut app = EditorApp::new(&ctx);
            ctx.set_pixels_per_point(scale);
            apply(&ctx, dark, dark);
            app.drafts_loaded = true;
            app.side = true;
            let original = app.doc.text.clone();
            frame(&ctx, &mut app, vec![]);
            let down = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            for (x, expected) in [(360., 360.), (820., 520.), (80., 200.)] {
                let from = pos2(app.rail_width - 2., 325.);
                let to = pos2(x, 325.);
                frame(&ctx, &mut app, vec![Event::PointerMoved(from)]);
                frame(&ctx, &mut app, vec![down(from, true)]);
                frame(&ctx, &mut app, vec![Event::PointerMoved(to)]);
                frame(&ctx, &mut app, vec![down(to, false)]);
                assert!(
                    (app.rail_width - expected).abs() <= 1.,
                    "{}",
                    app.rail_width
                );
            }
            app.side = false;
            frame(&ctx, &mut app, vec![]);
            app.side = true;
            frame(&ctx, &mut app, vec![]);
            assert!((app.rail_width - 200.).abs() <= 1.);
            assert_eq!(app.doc.text, original);
            assert!(!app.doc.dirty());
        }
    }
    #[test]
    fn reveal_actions_then_open_without_moving_the_text() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        frame(&ctx, &mut app, vec![]);
        let pos = pos2(66., 24.);
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert!(app.picker.is_some());
        assert!(!app.doc.dirty());
    }
    #[test]
    fn holding_a_selection_at_either_edge_scrolls_only_while_dragging() {
        for mode in [Mode::Live, Mode::Edit, Mode::Split] {
            let ctx = Context::default();
            let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
            let original = "春日读书，窗前写字。\n\n".repeat(160);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("拖选.md");
            std::fs::write(&path, &original).unwrap();
            app.run(&ctx, Action::Open(path));
            app.set_mode(mode);
            let id = Id::new((
                if mode == Mode::Live { "live" } else { "editor" },
                app.serial,
            ));
            let range = || {
                TextEdit::load_state(&ctx, id)
                    .unwrap()
                    .cursor
                    .char_range()
                    .unwrap()
            };
            let top = || ctx.read_response(id).unwrap().rect.top();
            let at = |y| pos2(270., y);
            let button = |y, pressed| Event::PointerButton {
                pos: at(y),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, &mut app, vec![]);
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(204.))]);
            frame(&ctx, &mut app, vec![button(204., true)]);
            let anchor = range().secondary.index;
            let initial = top();
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(805.))]);
            let first = range().primary.index;
            for _ in 0..24 {
                frame(&ctx, &mut app, vec![]);
            }
            assert!(
                top() < initial - 70.,
                "stationary pointer must keep scrolling"
            );
            assert!(range().primary.index > first);
            assert_eq!(range().secondary.index, anchor);
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(410.))]);
            frame(&ctx, &mut app, vec![]);
            let paused = top();
            for _ in 0..4 {
                frame(&ctx, &mut app, vec![]);
            }
            assert_eq!(top(), paused);
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(-12.))]);
            for _ in 0..8 {
                frame(&ctx, &mut app, vec![]);
            }
            assert!(top() > paused + 20.);
            assert_eq!(range().secondary.index, anchor);
            frame(&ctx, &mut app, vec![button(-12., false)]);
            frame(&ctx, &mut app, vec![]);
            let stopped = top();
            let selection = range();
            for _ in 0..6 {
                frame(&ctx, &mut app, vec![]);
            }
            assert_eq!(top(), stopped);
            assert_eq!(range(), selection);
            assert_eq!(app.doc.text, original);
            assert!(!app.dirty_state.1);
        }
    }

    #[test]
    fn edge_drag_joins_large_sections_without_editing_or_losing_the_anchor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("长文.md");
        let original = format!("{}。\n\n", "松间明月".repeat(9)).repeat(720);
        std::fs::write(&path, &original).unwrap();
        for (mode, backwards) in [(Mode::Live, false), (Mode::Live, true), (Mode::Edit, false)] {
            let ctx = Context::default();
            let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
            apply(&ctx, true, true);
            ctx.set_pixels_per_point(1.5);
            app.run(&ctx, Action::Open(path.clone()));
            app.set_mode(mode);
            let first_len = app.live.text().chars().count();
            assert!(app.sections.enabled());
            let start = pos2(300., if backwards { 610. } else { 180. });
            let end = pos2(300., if backwards { -50. } else { 850. });
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, &mut app, vec![]);
            if backwards {
                frame(&ctx, &mut app, vec![ctrl(Key::End)]);
                frame(&ctx, &mut app, vec![]);
            }
            frame(&ctx, &mut app, vec![Event::PointerMoved(start)]);
            frame(&ctx, &mut app, vec![button(start, true)]);
            let anchor = app.live.selection.start;
            let tail = app.live.text().chars().count() - anchor;
            let part = app.sections.serial(app.serial);
            frame(&ctx, &mut app, vec![Event::PointerMoved(end)]);
            for _ in 0..145 {
                frame(&ctx, &mut app, vec![]);
            }
            frame(&ctx, &mut app, vec![button(end, false)]);
            if backwards {
                assert!(app.sections.serial(app.serial) < part);
                assert_eq!(
                    app.live.text().chars().count() - app.live.selection.end,
                    tail
                );
                assert!(app.live.selection.len() > first_len);
            } else {
                assert_eq!(app.live.selection.start, anchor);
                assert!(
                    app.live.selection.end > first_len,
                    "{:?} / {first_len}",
                    app.live.selection
                );
            }
            assert_eq!(original, app.doc.text);
            assert!(!app.doc.dirty() && app.timer.is_none());
        }
    }

    #[test]
    fn read_only_drag_copies_paragraphs_after_the_anchor_scrolls_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("阅读.md");
        let original: String = (0..80)
            .map(|i| format!("晨读第{i:02}段，春来江水绿如蓝。\n\n"))
            .collect();
        std::fs::write(&path, &original).unwrap();
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        app.run(&ctx, Action::Open(path));
        app.set_mode(Mode::Read);
        let mut render = |events| {
            ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 400.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx),
            )
        };
        let start = render(vec![])
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Text(t) if t.galley.text().contains("第00段") => {
                    Some(t.pos + vec2(4., 10.))
                }
                _ => None,
            })
            .unwrap();
        let end = pos2(start.x, 450.);
        let mouse = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        render(vec![Event::PointerMoved(start)]);
        render(vec![mouse(start, true)]);
        render(vec![Event::PointerMoved(end)]);
        for _ in 0..23 {
            render(vec![]);
        }
        render(vec![mouse(end, false)]);
        let copied = render(vec![Event::Copy])
            .platform_output
            .commands
            .into_iter()
            .find_map(|c| {
                if let OutputCommand::CopyText(t) = c {
                    Some(t)
                } else {
                    None
                }
            })
            .unwrap_or_default();
        assert!(
            copied.contains("第00段") && copied.contains("第16段"),
            "{copied}"
        );
        assert!(!copied.contains("第79段"));
        assert_eq!(app.doc.text, original);
    }

    #[test]
    fn paging_does_not_edit_and_space_still_types_after_click() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.md");
        let src = "晨读，夜写。\n\n".repeat(10000);
        std::fs::write(&path, &src).unwrap();
        app.request(&ctx, Action::Open(path));
        frame(&ctx, &mut app, vec![]);
        for _ in 0..40 {
            frame(
                &ctx,
                &mut app,
                vec![Event::Key {
                    key: Key::PageDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert!(app.sections.first_visible > 0);
        assert!(!app.doc.dirty() && !app.editing(&ctx));
        let pos = pos2(272., 215.);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        frame(
            &ctx,
            &mut app,
            vec![
                Event::Key {
                    key: Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::Text(" ".into()),
            ],
        );
        assert!(app.doc.text.find(' ').is_some_and(|i| i > 6000));
        assert!(app.dirty_state.1);
    }
    #[test]
    fn large_search_after_mode_switch_and_scroll() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("find.md");
        let src = format!("{}## 尾声\n\n**目标**段落", "正文文字\n\n".repeat(18000));
        std::fs::write(&path, &src).unwrap();
        app.request(&ctx, Action::Open(path));
        frame(&ctx, &mut app, vec![]);
        frame(
            &ctx,
            &mut app,
            vec![
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., -90000.),
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(pos2(500., 400.)),
            ],
        );
        for _ in 0..10 {
            frame(&ctx, &mut app, vec![]);
        }
        assert!(app.sections.first_visible > 0);
        app.set_mode(Mode::Edit);
        app.find();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text("目标".into())]);
        frame(&ctx, &mut app, vec![]);
        assert!(app.live.text().contains("**目标**"));
        assert!(app.sections.first_visible > src.len() / 2);
        app.set_mode(Mode::Live);
        assert!(app.live.text().contains("目标段落"));
        assert!(!app.doc.dirty());
    }
    fn ctrl(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }
    }
    #[test]
    fn reading_jumps_never_enable_typing() {
        for count in [80, 8000] {
            let ctx = Context::default();
            let mut app = EditorApp::new(&ctx);
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("浏览.md");
            let text = "一段文字。\n\n".repeat(count);
            std::fs::write(&path, &text).unwrap();
            app.request(&ctx, Action::Open(path));
            frame(&ctx, &mut app, vec![]);
            for key in [Key::End, Key::Home] {
                frame(&ctx, &mut app, vec![ctrl(key)]);
                frame(&ctx, &mut app, vec![Event::Text("忽略".into())]);
                assert!(!app.editing(&ctx));
                assert!(app.doc.text == text);
                assert!(!app.doc.dirty());
            }
        }
    }
    #[test]
    fn large_chinese_note_read_click_jump_edit_undo_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("长文 样本.md");
        let mut src = "# 开篇\n\n".to_owned();
        src.push_str(&"春日读书，窗前写字。这里有一段**加粗**的文字。\n\n".repeat(60000));
        src.push_str("## 尾声\n\n最后一行");
        std::fs::write(&path, &src).unwrap();
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let start = std::time::Instant::now();
        app.request(&ctx, Action::Open(path.clone()));
        frame(&ctx, &mut app, vec![]);
        eprintln!(
            "{} bytes, load + first UI pass {:?} (headless)",
            src.len(),
            start.elapsed()
        );
        assert!(
            app.sections.enabled()
                && app.live.text().len() < 20 * 1024
                && app.page.outline.is_empty()
        );
        assert!(!app.toolbar && !app.side && !app.editing(&ctx));
        frame(&ctx, &mut app, vec![Event::Text("忽略".into())]);
        assert!(!app.doc.dirty());
        let pos = pos2(262., 82.);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.editing(&ctx));
        frame(&ctx, &mut app, vec![Event::Text("首处修改".into())]);
        assert!(app.doc.text.find("首处修改").is_some_and(|i| i < 200));
        let first = app.doc.text.clone();
        let jump = std::time::Instant::now();
        frame(&ctx, &mut app, vec![ctrl(Key::End)]);
        frame(&ctx, &mut app, vec![]);
        eprintln!("Jump + settle {:?}", jump.elapsed());
        assert!(
            app.sections.first_visible > src.len() / 2,
            "offset {}",
            app.sections.first_visible
        );
        let edit = std::time::Instant::now();
        frame(&ctx, &mut app, vec![Event::Text("末尾修改".into())]);
        eprintln!("Edit {:?}", edit.elapsed());
        assert!(app.doc.text.ends_with("最后一行末尾修改"));
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert!(app.doc.text == first);
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert!(app.doc.text == src);
        frame(&ctx, &mut app, vec![ctrl(Key::Y)]);
        assert!(app.doc.text == first);
        frame(&ctx, &mut app, vec![ctrl(Key::Y)]);
        assert!(app.doc.text.ends_with("最后一行末尾修改"));
        assert!(app.flush());
        assert!(Document::load(&path).unwrap().text == format!("{first}末尾修改"));
    }
    #[test]
    fn wrapping_preedit_grows_only_the_preview_and_cancel_restores_the_row() {
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("表格.md");
        let src = "| 季节 | 城市 |\n| --- | --- |\n| 春 | 北**京**市 |\n| 夏 | 青岛 |";
        std::fs::write(&path, src).unwrap();
        app.run(&ctx, Action::Open(path));
        let at = app.live.visible_offset(src.find('京').unwrap());
        app.live.target = Some(at..at + 1);
        let mut render = |events| {
            let out = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 560.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx),
            );
            let cell = |prefix: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text().starts_with(prefix) => Some(t),
                        _ => None,
                    })
                    .unwrap()
            };
            let edited = cell("北");
            let next = cell("青岛");
            assert!(edited.pos.y + edited.galley.size().y <= next.pos.y);
            (
                edited.galley.clone(),
                next.pos.y,
                out.platform_output.ime.unwrap().cursor_rect,
            )
        };
        let (_, initial, _) = render(vec![]);
        let text = "jing tian de tian qi zhen hao wo men qu gong yuan";
        let (g, below, anchor) = render(vec![Event::Ime(ImeEvent::Preedit(text.into()))]);
        assert_eq!(g.text(), format!("北{text}市"));
        assert!(g.rows.len() > 1 && below > initial);
        assert!(anchor.height() > g.rows[0].height());
        let format = &g.job.sections[g.rows[0].glyphs[1].section_index as usize].format;
        assert!(!format.underline.is_empty());
        assert_eq!(format.font_id.family, bold(17.).family);
        let (restored, y, _) = render(vec![Event::Ime(ImeEvent::Disabled)]);
        assert_eq!(restored.text(), "北京市");
        assert_eq!(y, initial);
        assert_eq!(app.live.selection, at..at + 1);
        assert_eq!(app.doc.text, src);
        assert!(!app.doc.dirty());
    }

    #[test]
    fn table_preedit_arrows_paste_undo_save_and_reopen() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("输入与表格.md");
        let original = "| 名称 | 城市 |\n| --- | --- |\n| 甲 | 乙 |\n| 丙 | 丁 |\n";
        std::fs::write(&path, original).unwrap();
        app.request(&ctx, Action::Open(path.clone()));
        let n = app.live.visible_offset(original.find('甲').unwrap());
        app.live.target = Some(n + 1..n + 1);
        frame(&ctx, &mut app, vec![]);
        let arrow = |key| Event::Key {
            key,
            pressed: true,
            modifiers: Modifiers::NONE,
            physical_key: None,
            repeat: false,
        };
        frame(&ctx, &mut app, vec![arrow(Key::ArrowRight)]);
        assert_eq!(app.live.in_table(&app.doc.text), Some((2, 2)));
        let pos = app.live.visible_offset(original.find('乙').unwrap());
        assert_eq!(app.live.selection, pos..pos);
        frame(
            &ctx,
            &mut app,
            vec![Event::Ime(ImeEvent::Preedit("bei".into()))],
        );
        frame(&ctx, &mut app, vec![arrow(Key::ArrowDown)]);
        assert_eq!(app.live.in_table(&app.doc.text), Some((2, 2)));
        assert_eq!(app.doc.text, original);
        frame(
            &ctx,
            &mut app,
            vec![
                arrow(Key::Enter),
                Event::Ime(ImeEvent::Commit("北".into())),
                Event::Ime(ImeEvent::Disabled),
            ],
        );
        assert!(app.doc.text.contains("| 甲 | 北乙 |"), "{}", app.doc.text);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![arrow(Key::ArrowDown)]);
        assert_eq!(app.live.in_table(&app.doc.text), Some((3, 2)));
        frame(&ctx, &mut app, vec![arrow(Key::ArrowUp)]);
        assert_eq!(app.live.in_table(&app.doc.text), Some((2, 2)));
        frame(
            &ctx,
            &mut app,
            vec![Event::Paste("青岛\t西安\r\n北京\t上海\r\n".into())],
        );
        assert!(
            app.doc.text.contains("| 甲 | 青岛 | 西安 |"),
            "{}",
            app.doc.text
        );
        assert!(app.doc.text.contains("| 丙 | 北京 | 上海 |"));
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert_eq!(app.doc.text, original.replace("乙", "北乙"));
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert_eq!(app.doc.text, original);
        frame(&ctx, &mut app, vec![ctrl(Key::Y)]);
        frame(&ctx, &mut app, vec![ctrl(Key::Y)]);
        assert!(app.flush());
        let loaded = Document::load(&path).unwrap();
        assert_eq!(loaded.text, app.doc.text);
        assert!(loaded.text.contains("青岛"));
    }

    #[test]
    fn chinese_candidates_are_not_edits_and_commit_is_one_undo() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("输入.md");
        let original = "前**原文**后";
        std::fs::write(&path, original).unwrap();
        app.request(&ctx, Action::Open(path.clone()));
        app.live.target = Some(1..3);
        frame(&ctx, &mut app, vec![]);
        for value in ["zh", "zhong", "zhongwen"] {
            frame(
                &ctx,
                &mut app,
                vec![Event::Ime(ImeEvent::Preedit(value.into()))],
            );
            assert!(app.composing);
            assert_eq!(app.doc.text, original);
            assert_eq!(app.live.selection, 1..3);
            assert!(app.save_deadline().is_none());
        }
        frame(&ctx, &mut app, vec![Event::Ime(ImeEvent::Disabled)]);
        assert!(!app.composing);
        assert!(!app.doc.dirty());
        frame(
            &ctx,
            &mut app,
            vec![Event::Ime(ImeEvent::Preedit("zhong".into()))],
        );
        frame(
            &ctx,
            &mut app,
            vec![
                Event::Ime(ImeEvent::Preedit(String::new())),
                Event::Ime(ImeEvent::Commit("中文".into())),
                Event::Ime(ImeEvent::Disabled),
            ],
        );
        assert_eq!(app.doc.text, "前**中文**后");
        assert_eq!(app.live.selection, 3..3);
        assert!(!app.composing);
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert_eq!(app.doc.text, original);
        frame(&ctx, &mut app, vec![ctrl(Key::Y)]);
        assert!(app.flush());
        assert_eq!(Document::load(&path).unwrap().text, "前**中文**后");
    }

    #[test]
    fn autosave_without_paint_respects_composition_and_undo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("后台测试.md");
        std::fs::write(&path, "原文").unwrap();
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.request(&ctx, Action::Open(path.clone()));
        app.live.target = Some(2..2);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text("新增".into())]);
        assert!(app.save_deadline().is_some());
        app.timer = Some((app.revision, std::time::Instant::now()));
        app.composing = true;
        assert!(app.save_deadline().is_none());
        app.schedule(&ctx);
        assert_eq!(Document::load(&path).unwrap().text, "原文");
        app.composing = false;
        assert!(app.save_deadline().unwrap() <= std::time::Instant::now());
        app.schedule(&ctx);
        assert!(app.save_deadline().is_none());
        assert_eq!(Document::load(&path).unwrap().text, "原文新增");
        frame(&ctx, &mut app, vec![ctrl(Key::Z)]);
        assert_eq!(app.doc.text, "原文");
    }
    #[test]
    fn automatic_save_close_and_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("中文 笔记.md");
        std::fs::write(&path, "# 我的标题\n\n**修改**").unwrap();
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.request(&ctx, Action::Open(path.clone()));
        app.live.target = Some(6..8);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text("已编辑".into())]);
        assert!(app.doc.dirty());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# 我的标题\n\n**修改**"
        );
        std::thread::sleep(std::time::Duration::from_millis(850));
        frame(&ctx, &mut app, vec![]);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# 我的标题\n\n**已编辑**"
        );
        assert!(!app.doc.dirty());
        app.live.history(&mut app.doc.text, true);
        app.request(&ctx, Action::Open(path.clone()));
        assert_eq!(app.doc.text, "# 我的标题\n\n**修改**");
        std::fs::write(&path, "其他窗口的修改").unwrap();
        app.doc.text.push('。');
        app.request(&ctx, Action::Quit);
        assert!(!app.exiting && app.blocked && app.pending.is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "其他窗口的修改");
    }
    #[test]
    fn image_and_table_save_as() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("稿件.md");
        let dest = d.path().join("副本");
        std::fs::create_dir(&dest).unwrap();
        std::fs::write(&p, "## 标题").unwrap();
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.request(&ctx, Action::Open(p.clone()));
        app.insert_image(Ok(include_bytes!("../assets/window.png").to_vec()));
        assert!(app.doc.text.contains("![图片](tianmark-images/"));
        app.live.insert_table(&mut app.doc.text);
        frame(&ctx, &mut app, vec![]);
        assert!(app.flush());
        let copy = dest.join("另存.md");
        app.doc.save(&copy).unwrap();
        let saved = Document::load(&copy).unwrap();
        assert_eq!(std::fs::read_to_string(p).unwrap(), saved.text);
        assert!(saved.text.contains("标题一"));
        let asset = std::fs::read_dir(dest.join("tianmark-images"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            std::fs::read(asset).unwrap(),
            include_bytes!("../assets/window.png")
        );
    }
}
