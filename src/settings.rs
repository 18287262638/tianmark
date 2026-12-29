use super::*;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub night: bool,
    pub en: bool,
    pub sidebar: bool,
    pub rail_width: f32,
    pub toolbar: bool,
    pub size: f32,
    pub columns: usize,
    pub blink: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            night: false,
            en: false,
            sidebar: false,
            rail_width: 218.,
            toolbar: false,
            size: 17.,
            columns: 42,
            blink: true,
        }
    }
}
impl Settings {
    pub fn paths() -> Vec<PathBuf> {
        if cfg!(any(test, feature = "smoke")) {
            return Vec::new();
        }
        Self::candidates(
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            std::env::var_os("USERPROFILE").map(PathBuf::from),
            std::env::current_exe().ok(),
        )
    }
    fn candidates(
        local: Option<PathBuf>,
        home: Option<PathBuf>,
        exe: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        // The document directory and the process working directory may be unrelated
        // to the app. Only use the executable's own directory for the portable copy.
        let user = [(local, false), (home, true)]
            .into_iter()
            .filter_map(|(base, hidden)| {
                let base = base.filter(|path| path.is_absolute())?;
                Some(crate::document::data_dir(&base, hidden).join("preferences.ini"))
            });
        let portable = exe
            .filter(|p| p.is_absolute())
            .map(|p| p.with_file_name("TianMark.preferences.ini"));
        user.chain(portable).collect()
    }
    pub fn load(paths: &[PathBuf]) -> Self {
        // A fallback can be newer than a locked user file. On equal timestamps
        // max_by_key keeps the last entry, so iterate in reverse priority order.
        // Additional copies participate in loading only. Never overwrite a
        // previous portable version's preferences when saving a fallback.
        let mut readable = paths.to_vec();
        for path in paths {
            if path.ends_with("TianMark.preferences.ini") {
                readable.push(path.with_file_name("BiXiaQing.preferences.ini"));
            } else if let Some(dir) = path.parent() {
                let Some(base) = dir.parent() else { continue };
                let hidden = dir.ends_with(".moye")
                    || dir.ends_with(".bixiaqing")
                    || dir.ends_with(".tianmark");
                let dirs = crate::document::data_dirs(base, hidden);
                if dirs.iter().any(|p| p == dir) {
                    readable.extend(
                        dirs.into_iter()
                            .filter(|p| p != dir)
                            .map(|p| p.join("preferences.ini")),
                    );
                }
            }
        }
        readable
            .iter()
            .rev()
            .filter_map(|path| {
                let meta = fs::metadata(path).ok()?;
                if !meta.is_file() || meta.len() > 4096 {
                    return None;
                }
                let text = fs::read_to_string(path).ok()?;
                if !text
                    .lines()
                    .any(|line| matches!(line, "theme=dark" | "theme=light"))
                {
                    return None;
                }
                Some((meta.modified().ok()?, Self::parse(&text)))
            })
            .max_by_key(|entry| entry.0)
            .map_or_else(Self::default, |entry| entry.1)
    }
    fn persist(&self, paths: &[PathBuf]) -> Result<(), String> {
        if paths.is_empty() {
            return Err(tr(
                "未找到可用的配置目录。",
                "No settings location is available.",
            )
            .into());
        }
        let mut errors = Vec::new();
        for path in paths {
            match self.write(path) {
                Ok(()) => return Ok(()),
                Err((stage, err)) => errors.push(format!("{stage} · {}\n{err}", path.display())),
            }
        }
        Err(errors.join("\n\n"))
    }
    fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                match key {
                    "theme" => prefs.night = value == "dark",
                    "lang" => prefs.en = value == "en",
                    "sidebar" => prefs.sidebar = value == "true",
                    "rail_width" => {
                        if let Ok(n @ RAIL_MIN..=RAIL_MAX) = value.parse::<u16>() {
                            prefs.rail_width = f32::from(n);
                        }
                    }
                    "toolbar" => prefs.toolbar = value == "true",
                    "blink" => prefs.blink = value != "false",
                    "columns" => {
                        if let Ok(n @ (34 | 42 | 54)) = value.parse::<usize>() {
                            prefs.columns = n;
                        }
                    }
                    "font" => {
                        if let Ok(n @ 13..=28) = value.parse::<u8>() {
                            prefs.size = n as f32
                        }
                    }
                    _ => (),
                }
            }
        }
        prefs
    }
    fn write(&self, path: &Path) -> Result<(), (&'static str, io::Error)> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).map_err(|e| (tr("创建配置目录", "Create settings folder"), e))?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)
            .map_err(|e| (tr("创建临时文件", "Create temporary file"), e))?;
        writeln!(
            temp,
            "theme={}\nlang={}\nsidebar={}\ntoolbar={}\nfont={}\ncolumns={}\nblink={}\nrail_width={}",
            if self.night { "dark" } else { "light" },
            if self.en { "en" } else { "zh" },
            self.sidebar,
            self.toolbar,
            self.size,
            self.columns,
            self.blink,
            self.rail_width.round()
        )
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| (tr("写入设置", "Write settings"), e))?;
        temp.persist(path)
            .map_err(|e| (tr("替换配置文件", "Replace settings file"), e.error))?;
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PageKind {
    General,
    Typography,
    About,
}
impl PageKind {
    fn label(self) -> &'static str {
        match self {
            Self::General => tr("常规", "General"),
            Self::Typography => tr("排版与光标", "Text & cursor"),
            Self::About => tr("关于", "About"),
        }
    }
}

fn control(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    rect: Rect,
    name: &str,
    selected: bool,
) -> Response {
    let r = ui
        .interact(rect, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name));
    if r.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            9,
            Stroke::new(1_f32, blue()),
            StrokeKind::Outside,
        );
    }
    r
}

fn setting_row(ui: &Ui, origin: Pos2, row: usize, label: &str, hint: &str) -> Pos2 {
    let p = ui.painter();
    let left = origin + vec2(206., 107. + row as f32 * 68.);
    let right = left + vec2(464., 0.);
    if row != 0 {
        p.hline(left.x..=right.x, left.y - 34., Stroke::new(1_f32, line()));
    }
    p.text(
        left - vec2(0., 10.),
        Align2::LEFT_CENTER,
        label,
        font(15.),
        ink(),
    );
    p.text(
        left + vec2(0., 12.),
        Align2::LEFT_CENTER,
        hint,
        font(12.),
        muted(),
    );
    right
}

fn choices(ui: &mut Ui, key: &str, right: Pos2, labels: &[&str], selected: usize) -> usize {
    let mut next = selected;
    let width = 192. / labels.len() as f32;
    let bar = Rect::from_center_size(right - vec2(99., 0.), vec2(198., 36.));
    ui.painter().rect_filled(bar, 10, bg());
    for (i, &name) in labels.iter().enumerate() {
        let rect = Rect::from_min_size(bar.min + vec2(3. + i as f32 * width, 3.), vec2(width, 30.));
        let r = control(ui, (key, i), rect, name, selected == i);
        if r.clicked() {
            next = i;
        }
        if i == selected {
            ui.painter().rect_filled(
                rect.translate(vec2(0., 1.)),
                7,
                Color32::from_black_alpha(15),
            );
            ui.painter()
                .rect_filled(rect, 7, palette([255, 255, 255], [64, 74, 81]));
        } else if r.hovered() {
            ui.painter().rect_filled(rect, 7, crate::theme::selected());
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            name,
            font(13.5),
            if i == selected { ink() } else { gray() },
        );
    }
    next
}

fn switch(ui: &mut Ui, key: &str, right: Pos2, label: &str, on: &mut bool) {
    let rect = Rect::from_center_size(right - vec2(19., 0.), vec2(38., 22.));
    let r = control(ui, key, rect.expand(5.), label, *on);
    if r.clicked() {
        *on = !*on;
    }
    let color = if *on {
        palette([0, 123, 237], [47, 142, 247])
    } else {
        palette([190, 199, 204], [82, 95, 103])
    };
    ui.painter().rect_filled(
        rect,
        11,
        if r.hovered() {
            color.gamma_multiply(0.87)
        } else {
            color
        },
    );
    ui.painter().circle_filled(
        rect.center() + vec2(if *on { 8. } else { -8. }, 0.),
        8.2,
        WHITE,
    );
}

impl EditorApp {
    fn current_settings(&self) -> Settings {
        Settings {
            night: dark(),
            en: english(),
            sidebar: self.side,
            rail_width: self.rail_width,
            toolbar: self.toolbar,
            size: self.size,
            columns: self.columns,
            blink: self.blink,
        }
    }
    pub(super) fn open_settings(&mut self) {
        if self.settings.is_none() {
            self.settings_page = PageKind::General;
            self.settings = Some(self.current_settings());
            self.settings_error = None;
        }
    }
    pub(super) fn cancel_settings(&mut self, ctx: &Context) {
        if let Some(original) = self.settings.take() {
            self.side = original.sidebar;
            self.toolbar = original.toolbar;
            self.size = original.size;
            self.columns = original.columns;
            self.blink = original.blink;
            ctx.style_mut(|s| s.visuals.text_cursor.blink = self.blink);
            self.settings_error = None;
            apply(ctx, original.night, original.en);
            ctx.request_repaint();
        }
    }
    fn save_settings(&mut self, ctx: &Context) {
        let Some(original) = self.settings else {
            return;
        };
        let next = self.current_settings();
        if let Err(error) = next.persist(&self.settings_paths) {
            self.settings_error = Some(error);
            ctx.request_repaint();
            return;
        }
        self.settings = None;
        self.settings_error = None;
        if original.en != next.en {
            if self.doc.welcome && !self.doc.dirty() {
                self.run(ctx, Action::Guide);
            }
            ctx.send_viewport_cmd(ViewportCommand::Title(window_title()));
        }
        ctx.request_repaint();
    }
    pub(super) fn settings_dialog(&mut self, ctx: &Context) {
        let mut save = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::S));
        let mut cancel = false;
        let mut night = dark();
        let mut en = english();
        let response = Modal::new(Id::new("preferences"))
            .area(Modal::default_area(Id::new("preferences")).fade_in(false))
            .backdrop_color(Color32::from_black_alpha(if dark() { 88 } else { 44 }))
            .frame(
                Frame::window(&ctx.style())
                    .inner_margin(0)
                    .corner_radius(16)
                    .fill(paper()),
            )
            .show(ctx, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(698., 454.), Sense::hover());
                let origin = area.min;
                let p = ui.painter().clone();
                let rail_rect = Rect::from_min_size(origin, vec2(178., area.height()));
                p.rect_filled(
                    rail_rect,
                    CornerRadius {
                        nw: 16,
                        sw: 16,
                        ..Default::default()
                    },
                    rail(),
                );
                p.vline(
                    rail_rect.right(),
                    rail_rect.y_range(),
                    Stroke::new(1_f32, line()),
                );
                p.text(
                    origin + vec2(22., 40.),
                    Align2::LEFT_CENTER,
                    tr("设置", "Settings"),
                    bold(18.),
                    ink(),
                );
                for (i, (kind, icon)) in [
                    (PageKind::General, Icon::Settings),
                    (PageKind::Typography, Icon::Pen),
                    (PageKind::About, Icon::Book),
                ]
                .into_iter()
                .enumerate()
                {
                    let rect = Rect::from_min_size(
                        origin + vec2(12., 74. + i as f32 * 42.),
                        vec2(154., 37.),
                    );
                    let active = self.settings_page == kind;
                    let r = control(ui, ("category", i), rect, kind.label(), active);
                    if r.clicked() {
                        self.settings_page = kind;
                    }
                    if active || r.hovered() {
                        p.rect_filled(
                            rect,
                            9,
                            if active {
                                selected()
                            } else {
                                selected().gamma_multiply(0.5)
                            },
                        );
                    }
                    let color = if active { ink() } else { gray() };
                    draw(&p, rect.left_center() + vec2(19., 0.), icon, 17., color);
                    p.text(
                        rect.left_center() + vec2(37., 0.),
                        Align2::LEFT_CENTER,
                        kind.label(),
                        font(14.),
                        color,
                    );
                }
                let logo = Rect::from_min_size(origin + vec2(21., 398.), Vec2::splat(32.));
                p.image(
                    self.logo.id(),
                    logo,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    WHITE,
                );
                p.text(
                    origin + vec2(63., 405.),
                    Align2::LEFT_CENTER,
                    app_name(),
                    bold(14.),
                    ink(),
                );
                p.text(
                    origin + vec2(63., 424.),
                    Align2::LEFT_CENTER,
                    env!("CARGO_PKG_VERSION"),
                    font(12.),
                    muted(),
                );
                p.text(
                    origin + vec2(206., 40.),
                    Align2::LEFT_CENTER,
                    self.settings_page.label(),
                    bold(22.),
                    ink(),
                );
                let close = Rect::from_center_size(origin + vec2(662., 36.), Vec2::splat(31.));
                let r = control(ui, "close-settings", close, tr("关闭", "Close"), false);
                if r.hovered() {
                    p.rect_filled(close, 16, bg());
                }
                draw(&p, close.center(), Icon::Close, 18., gray());
                cancel = r.on_hover_text("Esc").clicked();
                let row =
                    |ui: &Ui, i, label: &str, hint: &str| setting_row(ui, origin, i, label, hint);
                match self.settings_page {
                    PageKind::General => {
                        let right = row(
                            ui,
                            0,
                            tr("外观", "Appearance"),
                            tr("切换窗口与正文配色", "Window and document colors"),
                        );
                        night = choices(
                            ui,
                            "theme",
                            right,
                            &[tr("浅色", "Light"), tr("深色", "Dark")],
                            night as usize,
                        ) == 1;
                        let right = row(
                            ui,
                            1,
                            tr("界面语言", "Language"),
                            tr("菜单、提示与入门指南", "Menus, tips and guide"),
                        );
                        en = choices(ui, "language", right, &["简体中文", "English"], en as usize)
                            == 1;
                        let label = tr("侧边栏", "Sidebar");
                        let right = row(
                            ui,
                            2,
                            label,
                            tr(
                                "显示文档大纲和最近打开的文件",
                                "Show the outline and recent files",
                            ),
                        );
                        switch(ui, "sidebar", right, label, &mut self.side);
                        let label = tr("常驻格式工具栏", "Keep formatting bar visible");
                        let right = row(
                            ui,
                            3,
                            label,
                            tr(
                                "关闭后，移到窗口上沿点 Aa 即可展开",
                                "When hidden, use Aa at the top edge",
                            ),
                        );
                        switch(ui, "toolbar", right, label, &mut self.toolbar);
                    }
                    PageKind::Typography => {
                        let right = row(
                            ui,
                            0,
                            tr("正文字号", "Font size"),
                            tr("调整正文与标题的大小", "Scale text and headings"),
                        );
                        for (delta, symbol, dx) in [(-1., "−", 148.), (1., "+", 16.)] {
                            let rect =
                                Rect::from_center_size(right - vec2(dx, 0.), Vec2::splat(32.));
                            let r = control(ui, ("size", symbol), rect, symbol, false);
                            p.rect_filled(rect, 9, if r.hovered() { selected() } else { bg() });
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                symbol,
                                font(19.),
                                ink(),
                            );
                            if r.clicked() {
                                self.size = (self.size + delta).clamp(13., 28.);
                            }
                        }
                        p.text(
                            right - vec2(82., 0.),
                            Align2::CENTER_CENTER,
                            format!("{} px", self.size),
                            font(15.),
                            ink(),
                        );
                        let right = row(
                            ui,
                            1,
                            tr("正文宽度", "Column width"),
                            tr("窄窗口会自动适配", "Fits smaller windows automatically"),
                        );
                        let widths = [34, 42, 54];
                        let current = widths.iter().position(|&n| n == self.columns).unwrap_or(1);
                        self.columns = widths[choices(
                            ui,
                            "columns",
                            right,
                            &[tr("窄", "Narrow"), tr("标准", "Normal"), tr("宽", "Wide")],
                            current,
                        )];
                        let label = tr("光标闪烁", "Blink cursor");
                        let right = row(
                            ui,
                            2,
                            label,
                            tr("关闭后，输入光标保持常亮", "Turn off for a steady caret"),
                        );
                        switch(ui, "blink", right, label, &mut self.blink);
                        let preview =
                            Rect::from_min_size(origin + vec2(206., 281.), vec2(464., 66.));
                        p.rect_filled(preview, 10, rail());
                        let g = p.layout_no_wrap(
                            tr("山色入窗，落笔成章。", "A quiet place to write.").into(),
                            font(self.size),
                            body_color(),
                        );
                        let at = preview.left_center() + vec2(16., -g.size().y / 2.);
                        let caret = live::typography::caret_rect(ctx, &g, &g.end(), self.size)
                            .translate(at.to_vec2() + vec2(1., 0.));
                        let elapsed = ui.input(|i| i.time);
                        if self.blink && ui.input(|i| i.focused) {
                            egui::text_selection::visuals::paint_text_cursor(
                                ui, &p, caret, elapsed,
                            );
                        } else {
                            egui::text_selection::visuals::paint_cursor_end(
                                &p,
                                ui.visuals(),
                                caret,
                            );
                        }
                        p.galley(at, g, body_color());
                    }
                    PageKind::About => {
                        for (i, (label, hint, value)) in [
                            (
                                app_name(),
                                tr(
                                    "本地 Markdown 阅读与编辑",
                                    "Local Markdown reader and editor",
                                ),
                                env!("CARGO_PKG_VERSION"),
                            ),
                            (
                                tr("许可证", "License"),
                                tr("开源软件", "Open source"),
                                env!("CARGO_PKG_LICENSE"),
                            ),
                            (
                                tr("文档存储", "Documents"),
                                tr(
                                    "直接读写原文件，无需导入",
                                    "Open existing files without importing",
                                ),
                                tr("仅本地", "Local only"),
                            ),
                            (
                                tr("自动保存", "Autosave"),
                                tr(
                                    "新建内容先保存为本地草稿",
                                    "New notes start as local drafts",
                                ),
                                tr("停笔后自动保存", "After typing stops"),
                            ),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let right = row(ui, i, label, hint);
                            p.text(right, Align2::RIGHT_CENTER, value, font(14.), gray());
                        }
                    }
                }
                p.hline(
                    origin.x + 206.0..=origin.x + 670.,
                    origin.y + 380.,
                    Stroke::new(1_f32, line()),
                );
                if let Some(message) = &self.settings_error {
                    let warning = Rect::from_min_size(origin + vec2(206., 388.), vec2(252., 60.));
                    ui.put(
                        warning,
                        Label::new(
                            RichText::new(tr(
                                "未保存。悬停查看原因，可重试或取消。",
                                "Save failed. Hover for details, then retry or cancel.",
                            ))
                            .font(font(13.))
                            .color(palette([172, 46, 36], [255, 154, 141])),
                        )
                        .wrap(),
                    )
                    .on_hover_text(message);
                }
                for (primary, dx, label) in [
                    (false, 535., tr("取消", "Cancel")),
                    (true, 629., tr("保存", "Save")),
                ] {
                    let rect = Rect::from_center_size(origin + vec2(dx, 417.), vec2(82., 35.));
                    let r = control(ui, ("action", primary), rect, label, false);
                    let fill = match (primary, r.hovered()) {
                        (true, true) => gray(),
                        (true, false) => ink(),
                        (false, true) => selected(),
                        _ => bg(),
                    };
                    p.rect_filled(rect, 18, fill);
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font(14.),
                        if primary { paper() } else { ink() },
                    );
                    if r.on_hover_text(if primary { "Ctrl+S" } else { "Esc" })
                        .clicked()
                    {
                        if primary {
                            save = true;
                        } else {
                            cancel = true;
                        }
                    }
                }
            });
        if cancel || response.should_close() {
            self.cancel_settings(ctx);
            return;
        }
        if en != english() || night != dark() {
            apply(ctx, night, en);
            ctx.request_repaint();
        }
        if ctx.style().visuals.text_cursor.blink != self.blink {
            ctx.style_mut(|s| s.visuals.text_cursor.blink = self.blink);
        }
        if save {
            self.save_settings(ctx)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("preferences.ini");
        let s = Settings {
            night: true,
            en: true,
            toolbar: true,
            sidebar: false,
            rail_width: 326.,
            size: 19.,
            columns: 54,
            blink: false,
        };
        s.write(&p).unwrap();
        let loaded = Settings::parse(&fs::read_to_string(p).unwrap());
        assert_eq!(loaded, s);
        let ctx = Context::default();
        setup(&ctx);
        apply(&ctx, loaded.night, loaded.en);
        assert_eq!(Document::guide().name(), "Getting started.md");
        assert!(Document::guide().text.starts_with("# Welcome"));
        assert!(ctx.style().visuals.dark_mode);
        apply(&ctx, false, false);
        assert_eq!(
            Settings::parse("font=NaN\nunknown=yes"),
            Settings::default()
        );
    }

    fn frame(ctx: &Context, app: &mut EditorApp, events: Vec<Event>) {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1160., 800.))),
                events,
                ..Default::default()
            },
            |ctx| app.update(ctx),
        );
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    #[test]
    fn preview_cancel_and_save() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        app.settings_paths = vec![path.clone()];
        let original = app.current_settings();
        let doc = app.doc.text.clone();
        app.open_settings();
        app.side = true;
        app.toolbar = true;
        app.size = 24.;
        apply(&ctx, true, true);
        frame(&ctx, &mut app, vec![]);
        assert!(!path.exists());
        assert_eq!(app.doc.text, doc);
        frame(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(app.settings.is_none());
        assert_eq!(app.current_settings(), original);
        assert!(!path.exists());
        app.open_settings();
        apply(&ctx, true, true);
        app.size = 20.;
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(Key::S, Modifiers::CTRL)]);
        assert!(app.settings.is_none());
        assert!(app.doc.text.starts_with("# Welcome"));
        assert_eq!(Settings::load(&app.settings_paths), app.current_settings());
        app.open_settings();
        app.size = 15.;
        app.cancel_settings(&ctx);
        assert_eq!(app.current_settings(), Settings::load(&app.settings_paths));
        assert_eq!(app.size, 20.);
        apply(&ctx, false, false);
    }
    #[test]
    fn failed_save_retains_preview_then_retries() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let invalid = dir.path().join("not-a-directory");
        fs::write(&invalid, "existing").unwrap();
        app.settings_paths = vec![invalid.join("preferences.ini")];
        app.open_settings();
        app.toolbar = true;
        app.save_settings(&ctx);
        assert!(app.settings.is_some() && app.settings_error.is_some() && app.toolbar);
        let other = dir.path().join("private").join("preferences.ini");
        app.settings_paths.push(other.clone());
        app.save_settings(&ctx);
        assert!(app.settings.is_none() && app.settings_error.is_none());
        assert!(Settings::load(&app.settings_paths).toolbar);
        assert_eq!(fs::read_to_string(invalid).unwrap(), "existing");
        app.open_settings();
        app.size = 28.;
        app.save_settings(&ctx);
        assert_eq!(Settings::load(&app.settings_paths).size, 28.);
    }
    #[test]
    fn newer_valid_fallback_wins() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("primary.ini"), dir.path().join("other.ini")];
        Settings::default().write(&paths[0]).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&paths[0])
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let custom = Settings {
            night: true,
            ..Default::default()
        };
        custom.write(&paths[1]).unwrap();
        assert_eq!(Settings::load(&paths), custom);
        Settings::default().persist(&paths).unwrap();
        assert_eq!(Settings::load(&paths), Settings::default());
    }

    #[cfg(windows)]
    #[test]
    fn windows_access_denied() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("primary.ini");
        fs::write(&p, "theme=light").unwrap();
        let writable = fs::metadata(&p).unwrap().permissions();
        let mut locked = writable.clone();
        locked.set_readonly(true);
        fs::set_permissions(&p, locked).unwrap();
        let prefs = Settings {
            night: true,
            ..Default::default()
        };
        let result = prefs.write(&p);
        let paths = [p.clone(), d.path().join("fallback/preferences.ini")];
        let saved = prefs.persist(&paths);
        fs::set_permissions(&p, writable).unwrap();
        assert_eq!(result.unwrap_err().1.raw_os_error(), Some(5));
        saved.unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "theme=light");
        assert_eq!(Settings::load(&paths), prefs);
    }
    #[test]
    fn portable_fallback_with_two_blocked_user_directories() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("local");
        let home = dir.path().join("home");
        let folder = dir.path().join("便携 版");
        fs::write(&local, "locked").unwrap();
        fs::write(&home, "locked").unwrap();
        let paths = Settings::candidates(
            Some(local.clone()),
            Some(home.clone()),
            Some(folder.join("TianMark.exe")),
        );
        assert_eq!(
            paths,
            [
                local.join("TianMark/preferences.ini"),
                home.join(".tianmark/preferences.ini"),
                folder.join("TianMark.preferences.ini")
            ]
        );
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.settings_paths = paths;
        app.open_settings();
        apply(&ctx, true, false);
        app.save_settings(&ctx);
        assert!(app.settings.is_none() && app.settings_error.is_none());
        assert!(app.settings_paths[2].is_file());
        assert_eq!(Settings::load(&app.settings_paths), app.current_settings());
        app.open_settings();
        app.size = 23.;
        app.save_settings(&ctx);
        assert_eq!(Settings::load(&app.settings_paths).size, 23.);
        assert_eq!(fs::read_to_string(&local).unwrap(), "locked");
        assert_eq!(fs::read_to_string(&home).unwrap(), "locked");
        apply(&ctx, false, false);
    }

    #[test]
    fn portable_upgrade_reads_previous_settings_without_replacing_them() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("BiXiaQing.preferences.ini");
        let text = "theme=dark\nlang=en\nfont=21";
        fs::write(&old, text).unwrap();
        let paths = Settings::candidates(None, None, Some(dir.path().join("TianMark.exe")));
        let mut prefs = Settings::load(&paths);
        assert!(prefs.night && prefs.en);
        assert_eq!(prefs.size, 21.);
        assert_eq!(prefs.rail_width, 218.);
        prefs.rail_width = 330.;
        prefs.persist(&paths).unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), text);
        assert_eq!(Settings::load(&paths), prefs);
    }
    #[test]
    fn legacy_user_settings_win_and_no_portable_copy_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Moye");
        fs::create_dir(&legacy).unwrap();
        let paths = Settings::candidates(
            Some(dir.path().into()),
            Some(dir.path().into()),
            Some(dir.path().join("程序/TianMark.exe")),
        );
        assert_eq!(paths[0], legacy.join("preferences.ini"));
        fs::write(&paths[0], "theme=dark\nfont=20").unwrap();
        let mut prefs = Settings::load(&paths);
        assert!(prefs.night);
        assert_eq!(prefs.size, 20.);
        prefs.toolbar = true;
        prefs.persist(&paths).unwrap();
        assert_eq!(Settings::load(&paths), prefs);
        assert!(!paths[1].exists() && !paths[2].exists());
        assert!(Settings::candidates(None, None, Some("TianMark.exe".into())).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn two_read_only_files_fall_back_without_overwriting_either() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Settings::candidates(
            Some(dir.path().into()),
            Some(dir.path().into()),
            Some(dir.path().join("TianMark.exe")),
        );
        let prefs = Settings {
            night: true,
            ..Default::default()
        };
        let mut permissions = Vec::new();
        for p in &paths[..2] {
            Settings::default().write(p).unwrap();
            let f = fs::OpenOptions::new().write(true).open(p).unwrap();
            f.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
            let original = f.metadata().unwrap().permissions();
            let mut locked = original.clone();
            locked.set_readonly(true);
            fs::set_permissions(p, locked).unwrap();
            permissions.push(original);
        }
        let result = prefs.persist(&paths);
        for (path, original) in paths.iter().zip(permissions) {
            fs::set_permissions(path, original).unwrap();
            assert_eq!(
                Settings::load(std::slice::from_ref(path)),
                Settings::default()
            );
        }
        result.unwrap();
        assert_eq!(Settings::load(&paths), prefs);
        assert!(paths[2].exists());
    }

    #[test]
    fn save_button_and_restart_with_portable_settings() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("no-write");
        fs::write(&blocked, "blocked").unwrap();
        let paths = Settings::candidates(
            Some(blocked.clone()),
            Some(blocked),
            Some(dir.path().join("TianMark.exe")),
        );
        let ctx = Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, paths.clone());
        ctx.set_pixels_per_point(1.25);
        app.open_settings();
        let click = |app: &mut EditorApp, pos: Pos2| {
            frame(&ctx, app, vec![]);
            frame(&ctx, app, vec![]);
            frame(&ctx, app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    app,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        click(&mut app, pos2(850., 280.));
        assert!(dark());
        click(&mut app, pos2(850., 348.));
        assert!(english());
        assert!(!paths[2].exists());
        click(&mut app, pos2(860., 590.));
        assert!(app.settings.is_none());
        let expected = app.current_settings();
        assert!(fs::read_to_string(&paths[2])
            .unwrap()
            .starts_with("theme=dark\nlang=en\n"));
        drop(app);
        let ctx = Context::default();
        let mut reopened = EditorApp::with_settings_paths(&ctx, paths);
        ctx.set_pixels_per_point(1.5);
        frame(&ctx, &mut reopened, vec![]);
        assert!(ctx.style().visuals.dark_mode);
        assert_eq!(reopened.doc.name(), "Getting started.md");
        assert_eq!(reopened.current_settings(), expected);
        apply(&ctx, false, false);
    }
    #[test]
    fn ignore_invalid_portable_file_and_prefer_primary_on_ties() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [
            dir.path().join("preferences.ini"),
            dir.path().join("TianMark.preferences.ini"),
        ];
        let original = Settings {
            night: true,
            ..Default::default()
        };
        original.write(&paths[0]).unwrap();
        fs::write(&paths[1], "theme=broken").unwrap();
        assert_eq!(Settings::load(&paths), original);
        Settings::default().write(&paths[1]).unwrap();
        for p in &paths {
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        assert_eq!(Settings::load(&paths), original);
    }

    #[test]
    fn all_settings_errors_include_location_and_action() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "keep").unwrap();
        let paths = Settings::candidates(
            Some(blocked.clone()),
            Some(blocked.clone()),
            Some(blocked.join("TianMark.exe")),
        );
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        app.settings_paths = paths;
        for en in [false, true] {
            app.open_settings();
            apply(&ctx, en, en);
            app.save_settings(&ctx);
            let error = app.settings_error.as_deref().unwrap();
            assert!(error.contains(tr("创建配置目录", "Create settings folder")));
            for p in &app.settings_paths {
                assert!(error.contains(&p.display().to_string()));
            }
            ctx.set_pixels_per_point(if en { 1.5 } else { 1. });
            frame(&ctx, &mut app, vec![]);
            assert!(app.settings.is_some());
            app.cancel_settings(&ctx);
            assert!(app.settings_error.is_none());
        }
        assert_eq!(fs::read_to_string(blocked).unwrap(), "keep");
    }

    #[test]
    fn text_settings_cancel_and_save_are_independent_of_the_document() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        app.settings_paths = vec![tmp.path().join("prefs.ini")];
        let text = app.doc.text.clone();
        let click = |app: &mut EditorApp, pos: Pos2| {
            frame(&ctx, app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    app,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        for save in [false, true] {
            app.open_settings();
            frame(&ctx, &mut app, vec![]);
            frame(&ctx, &mut app, vec![]);
            click(&mut app, pos2(305., 308.));
            assert_eq!(app.settings_page, PageKind::Typography);
            click(&mut app, pos2(885., 280.));
            click(&mut app, pos2(866., 348.));
            click(&mut app, pos2(884., 416.));
            assert_eq!((app.size, app.columns, app.blink), (18., 54, false));
            assert!(!ctx.style().visuals.text_cursor.blink);
            if save {
                frame(&ctx, &mut app, vec![key(Key::S, Modifiers::CTRL)]);
                assert_eq!(Settings::load(&app.settings_paths), app.current_settings());
            } else {
                frame(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
                assert_eq!(app.current_settings(), Settings::default());
                assert!(ctx.style().visuals.text_cursor.blink);
            }
            assert!(app.settings.is_none());
            assert_eq!(app.doc.text, text);
        }
    }

    #[test]
    fn click_cancel_then_save() {
        let ctx = Context::default();
        let mut app = EditorApp::new(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("preferences.ini");
        app.settings_paths = vec![p.clone()];
        let click = |app: &mut EditorApp, x| {
            let pos = pos2(x, 590.);
            frame(&ctx, app, vec![]);
            frame(&ctx, app, vec![]);
            frame(&ctx, app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    app,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        app.open_settings();
        app.size = 22.;
        click(&mut app, 766.);
        assert!(app.settings.is_none());
        assert!(!p.exists());
        assert_eq!(app.size, 17.);
        app.open_settings();
        app.size = 20.;
        click(&mut app, 860.);
        assert!(app.settings.is_none());
        assert_eq!(Settings::load(&app.settings_paths).size, 20.);
    }

    #[test]
    fn localized_brand_and_license() {
        let ctx = Context::default();
        setup(&ctx);
        let name = "TianMark";
        for en in [false, true] {
            apply(&ctx, en, en);
            assert!(Document::guide()
                .text
                .lines()
                .next()
                .unwrap()
                .contains(name));
            assert_eq!(window_title(), format!("{name} · Markdown"));
        }
        assert_eq!(env!("CARGO_PKG_LICENSE"), "MIT");
        assert!(include_str!("../LICENSE").contains("TianMark contributors"));
        apply(&ctx, false, false);
    }
}
