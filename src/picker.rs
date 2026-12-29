//! In-process local file browser, independent of Explorer extensions and COM.
use crate::theme::*;
use egui::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    Open,
    Image,
    Save,
}
impl Purpose {
    fn accepts(self, p: &Path) -> bool {
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        match self {
            Self::Image => crate::media::supported(p),
            Self::Open => matches!(ext.as_str(), "md" | "markdown" | "mdown" | "txt" | "rtf"),
            Self::Save => matches!(ext.as_str(), "md" | "txt" | "markdown" | "mdown"),
        }
    }
}
pub struct Picker {
    pub purpose: Purpose,
    dir: PathBuf,
    entries: Vec<(bool, String)>,
    name: String,
    filter: String,
    error: String,
    confirm: Option<PathBuf>,
    first: bool,
}
pub enum Answer {
    Cancel,
    Pick(PathBuf),
}
impl Picker {
    pub fn start(purpose: Purpose, name: String, dir: Option<PathBuf>) -> Self {
        let mut picker = Self {
            purpose,
            dir: PathBuf::new(),
            entries: vec![],
            name: if purpose == Purpose::Save {
                name
            } else {
                String::new()
            },
            filter: String::new(),
            error: String::new(),
            confirm: None,
            first: true,
        };
        picker.cd(dir
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("C:\\")));
        picker
    }
    fn cd(&mut self, dir: PathBuf) {
        let items = match fs::read_dir(&dir) {
            Ok(v) => v,
            Err(e) => {
                self.error = e.to_string();
                return;
            }
        };
        self.entries = items
            .flatten()
            .filter_map(|e| {
                let is_dir = e.file_type().ok()?.is_dir();
                let name = e.file_name().into_string().ok()?;
                if name.starts_with('.') || (!is_dir && !self.purpose.accepts(&e.path())) {
                    return None;
                }
                Some((is_dir, name))
            })
            .collect();
        self.entries
            .sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        self.dir = dir;
        self.filter.clear();
        self.error.clear();
        self.confirm = None;
        if self.purpose != Purpose::Save {
            self.name.clear();
        }
    }
    fn accept(&mut self) -> Option<Answer> {
        let input = self.name.trim().trim_matches('"');
        if input.is_empty() {
            self.error = tr("请选择文件或输入路径", "Choose a file or type a path").into();
            return None;
        }
        let mut path = self.dir.join(input);
        if path.is_dir() {
            self.cd(path);
            return None;
        }
        if self.purpose == Purpose::Save && path.extension().is_none() {
            path.set_extension("md");
        }
        if !self.purpose.accepts(&path) {
            self.error = tr("请选择支持的文件类型", "Choose a supported file type").into();
            return None;
        }
        if self.purpose != Purpose::Save && !path.is_file() {
            self.error = tr(
                "找不到文件，请检查文件路径",
                "File not found. Check the path.",
            )
            .into();
            return None;
        }
        if self.purpose == Purpose::Save && path.exists() && self.confirm.as_ref() != Some(&path) {
            self.error = tr(
                "同名文件已存在，再次点击覆盖将替换此文件。",
                "File exists. Click Replace again to overwrite it.",
            )
            .into();
            self.confirm = Some(path);
            return None;
        }
        Some(Answer::Pick(path))
    }
    pub fn show(&mut self, ctx: &Context) -> Option<Answer> {
        let mut answer = None;
        let modal = Modal::new(Id::new("file_picker"))
            .frame(panel().inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(606.);
                ui.horizontal(|ui| {
                    label(
                        ui,
                        match self.purpose {
                            Purpose::Open => tr("打开本地文档", "Open a local file"),
                            Purpose::Save => tr("另存为", "Save as"),
                            Purpose::Image => tr("插入本地图片", "Insert a local image"),
                        },
                        19.,
                        ink(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, Some(Icon::Close), "", 32., false, tr("关闭", "Close")) {
                            answer = Some(Answer::Cancel);
                        }
                        ui.add(
                            TextEdit::singleline(&mut self.filter)
                                .hint_text(tr("筛选文件名", "Filter files"))
                                .desired_width(175.)
                                .margin(Margin::same(6)),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    if button(
                        ui,
                        Some(Icon::Up),
                        "",
                        32.,
                        false,
                        tr("上一级", "Parent folder"),
                    ) {
                        if let Some(parent) = self.dir.parent() {
                            self.cd(parent.to_owned())
                        }
                    }
                    let path = self.dir.to_string_lossy();
                    ui.add(
                        Label::new(
                            RichText::new(path.trim_start_matches(r"\\?\"))
                                .size(14.)
                                .color(gray()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(path.as_ref());
                });
                ui.separator();
                let height = (ctx.screen_rect().height() - 250.).clamp(196., 340.);
                let mut navigate = None;
                let mut choose = false;
                ui.horizontal_top(|ui| {
                    ui.set_height(height);
                    ui.allocate_ui_with_layout(
                        vec2(116., height),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("places")
                                .max_height(height)
                                .show(ui, |ui| {
                                    if let Some(home) =
                                        std::env::var_os("USERPROFILE").map(PathBuf::from)
                                    {
                                        for (name, path) in [
                                            (tr("主目录", "Home"), home.clone()),
                                            (tr("桌面", "Desktop"), home.join("Desktop")),
                                            (tr("文档", "Documents"), home.join("Documents")),
                                            (tr("下载", "Downloads"), home.join("Downloads")),
                                            (tr("草稿", "Drafts"), crate::Document::drafts_dir()),
                                        ] {
                                            if path.is_dir()
                                                && button(
                                                    ui,
                                                    None,
                                                    name,
                                                    108.,
                                                    false,
                                                    tr("转到此目录", "Open folder"),
                                                )
                                            {
                                                navigate = Some(path);
                                            }
                                        }
                                    }
                                    let drives = unsafe {
                                        windows_sys::Win32::Storage::FileSystem::GetLogicalDrives()
                                    };
                                    for n in 0..26 {
                                        if drives & (1 << n) != 0 {
                                            let name = format!("{}:\\", (b'A' + n) as char);
                                            if button(
                                                ui,
                                                None,
                                                &name,
                                                108.,
                                                false,
                                                tr("浏览磁盘", "Browse drive"),
                                            ) {
                                                navigate = Some(name.into());
                                            }
                                        }
                                    }
                                });
                        },
                    );
                    let (divider, _) = ui.allocate_exact_size(vec2(1., height), Sense::hover());
                    ui.painter().rect_filled(divider, 0, line());
                    ui.vertical(|ui| {
                        ui.set_height(height);
                        let filter = self.filter.to_lowercase();
                        let rows: Vec<_> = self
                            .entries
                            .iter()
                            .filter(|(_, s)| {
                                filter.is_empty() || s.to_lowercase().contains(&filter)
                            })
                            .collect();
                        if rows.is_empty() {
                            ui.colored_label(
                                muted(),
                                tr("此目录下没有匹配的文件", "No matching files in this folder"),
                            );
                        }
                        ScrollArea::vertical()
                            .id_salt(("files", &self.dir, &self.filter))
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show_rows(ui, 30., rows.len(), |ui, range| {
                                for i in range {
                                    let (dir, name) = rows[i];
                                    let selected = !dir && *name == self.name;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 30.),
                                        Sense::click(),
                                    );
                                    let p = ui.painter_at(rect);
                                    if selected || resp.hovered() {
                                        p.rect_filled(
                                            rect,
                                            7,
                                            if selected { tint() } else { bg() },
                                        );
                                    }
                                    draw(
                                        &p,
                                        rect.left_center() + vec2(14., 0.),
                                        if *dir { Icon::Folder } else { Icon::File },
                                        17.,
                                        if *dir { blue() } else { muted() },
                                    );
                                    p.text(
                                        rect.left_center() + vec2(31., 0.),
                                        Align2::LEFT_CENTER,
                                        name,
                                        font(14.),
                                        ink(),
                                    );
                                    if resp.clicked() {
                                        self.confirm = None;
                                        self.error.clear();
                                        if *dir {
                                            navigate = Some(self.dir.join(name))
                                        } else {
                                            self.name = name.clone();
                                            choose = resp.double_clicked();
                                        }
                                    }
                                    resp.on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text(name);
                                }
                            });
                    });
                });
                if let Some(dir) = navigate {
                    self.cd(dir);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let field = ui.add(
                        TextEdit::singleline(&mut self.name)
                            .hint_text(tr("文件名或完整路径", "File name or full path"))
                            .desired_width(420.)
                            .margin(Margin::same(8)),
                    );
                    if self.first {
                        self.first = false;
                        field.request_focus();
                    }
                    if field.changed() {
                        self.confirm = None;
                        self.error.clear();
                    }
                    if button(ui, None, tr("取消", "Cancel"), 68., false, "Esc") {
                        answer = Some(Answer::Cancel);
                    }
                    let title = if self.confirm.is_some() {
                        tr("覆盖", "Replace")
                    } else {
                        match self.purpose {
                            Purpose::Open => tr("打开", "Open"),
                            Purpose::Image => tr("插入", "Insert"),
                            Purpose::Save => tr("保存", "Save"),
                        }
                    };
                    if choose
                        || button(ui, None, title, 82., true, "Enter")
                        || ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        answer = self.accept();
                    }
                });
                if !self.error.is_empty() {
                    ui.colored_label(palette([180, 74, 35], [255, 164, 124]), &self.error);
                } else {
                    ui.label(
                        RichText::new(match self.purpose {
                            Purpose::Open => "Markdown  ·  TXT  ·  RTF",
                            Purpose::Image => tr(
                                "PNG  ·  JPEG   将复制到文档旁的 tianmark-images 目录",
                                "PNG · JPEG   Copied to tianmark-images beside the file",
                            ),
                            Purpose::Save => "Markdown  ·  TXT",
                        })
                        .color(muted())
                        .size(13.),
                    );
                }
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) || modal.should_close() {
            return Some(Answer::Cancel);
        }
        answer
    }
}
