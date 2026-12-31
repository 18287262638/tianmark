//! The reading surface never moves when the pointer reveals the commands.
use super::*;
impl EditorApp {
    pub(super) fn chrome(&mut self, ctx: &Context) {
        let screen = ctx.screen_rect();
        // Don't reveal floating controls under an upward text selection.
        let near_top = ctx.dragged_id().is_none()
            && ctx.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|p| screen.contains(p) && p.y < 49.)
            });
        let show_actions = near_top || self.more || self.toolbar || self.mode != Mode::Live;
        let right = screen.right() - 14.;
        let start = if self.side {
            screen.left() + self.rail_width + 18.
        } else {
            screen.left() + 12.
        };
        let busy = self.settings.is_some()
            || self.picker.is_some()
            || self.live.url.is_some()
            || self.pending.is_some()
            || self.error.is_some();
        if busy {
            return;
        }
        if show_actions {
            Area::new(Id::new("quick"))
                .fade_in(false)
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(pos2(start, 6.))
                .show(ctx, |ui| {
                    if ui.is_sizing_pass() {
                        ctx.request_discard("measure top actions before the next pointer event");
                    }
                    Frame::new().fill(paper()).corner_radius(8).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            if !self.side
                                && button(
                                    ui,
                                    Some(Icon::Panel),
                                    "",
                                    34.,
                                    false,
                                    tr("大纲  Ctrl+Shift+B", "Outline  Ctrl+Shift+B"),
                                )
                            {
                                self.side = true
                            }
                            if button(
                                ui,
                                Some(Icon::Folder),
                                "",
                                34.,
                                false,
                                tr("打开  Ctrl+O", "Open  Ctrl+O"),
                            ) {
                                self.open(ctx)
                            }
                            if button(
                                ui,
                                Some(Icon::Search),
                                "",
                                34.,
                                false,
                                tr("查找  Ctrl+F", "Find  Ctrl+F"),
                            ) {
                                self.find()
                            }
                            if self.mode == Mode::Live {
                                if button(
                                    ui,
                                    None,
                                    "Aa",
                                    38.,
                                    self.toolbar,
                                    tr("格式工具栏  Ctrl+Shift+F", "Formatting bar  Ctrl+Shift+F"),
                                ) {
                                    self.toolbar = !self.toolbar
                                }
                            } else if button(
                                ui,
                                Some(Icon::Pen),
                                tr("返回正文", "Back to text"),
                                125.,
                                true,
                                "Ctrl+1",
                            ) {
                                self.set_mode(Mode::Live)
                            }
                        });
                    });
                });
            Area::new(Id::new("actions"))
                .fade_in(false)
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(pos2(right - 34., 6.))
                .show(ctx, |ui| {
                    if button(
                        ui,
                        Some(Icon::More),
                        "",
                        34.,
                        self.more,
                        tr("更多选项", "More"),
                    ) {
                        self.more = !self.more;
                    }
                });
        }
        if self.more {
            let panel = Area::new(Id::new("document-menu"))
                .fade_in(false)
                .movable(false)
                .order(Order::Foreground)
                .fixed_pos(pos2(right - 226., 46.))
                .show(ctx, |ui| {
                    Frame::popup(ui.style())
                        .corner_radius(13)
                        .fill(surface())
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_width(210.);
                            ui.spacing_mut().item_spacing.y = 1.;
                            for (i, (icon, name, key)) in [
                                (Icon::Add, tr("新建", "New"), "Ctrl+N"),
                                (Icon::Folder, tr("打开", "Open"), "Ctrl+O"),
                                (Icon::Save, tr("保存", "Save"), "Ctrl+S"),
                                (Icon::File, tr("另存为", "Save as"), "Ctrl+Shift+S"),
                                (Icon::List, tr("文档大纲", "Outline"), "Ctrl+Shift+B"),
                                (
                                    Icon::Pen,
                                    tr("格式工具栏", "Formatting bar"),
                                    "Ctrl+Shift+F",
                                ),
                                (Icon::Book, tr("只读", "Read only"), "Ctrl+4"),
                                (Icon::Split, tr("分栏预览", "Split view"), "Ctrl+2"),
                                (Icon::File, tr("源码", "Source"), "Ctrl+3"),
                                (Icon::Settings, tr("设置与关于", "Settings"), "Ctrl+,"),
                                (Icon::Book, tr("入门指南", "Guide"), ""),
                                (
                                    Icon::Folder,
                                    tr("Windows 默认应用…", "Windows defaults…"),
                                    "",
                                ),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if matches!(i, 4 | 6 | 9) {
                                    ui.separator();
                                }
                                let (r, res) =
                                    ui.allocate_exact_size(vec2(210., 31.), Sense::click());
                                let p = ui.painter();
                                let active = matches!(i, 4) && self.side
                                    || i == 5 && self.toolbar
                                    || i == 6 && self.mode == Mode::Read
                                    || i == 7 && self.mode == Mode::Split
                                    || i == 8 && self.mode == Mode::Edit;
                                if res.hovered() {
                                    p.rect_filled(r, 6, selected());
                                }
                                let color = if active { blue() } else { body_color() };
                                draw(
                                    p,
                                    r.left_center() + vec2(15., 0.),
                                    if active { Icon::Check } else { icon },
                                    16.,
                                    color,
                                );
                                p.text(
                                    r.left_center() + vec2(32., 0.),
                                    Align2::LEFT_CENTER,
                                    name,
                                    font(14.),
                                    color,
                                );
                                p.text(
                                    r.right_center() - vec2(7., 0.),
                                    Align2::RIGHT_CENTER,
                                    key,
                                    font(11.),
                                    muted(),
                                );
                                if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    self.more = false;
                                    match i {
                                        0 => self.request(ctx, Action::New),
                                        1 => self.open(ctx),
                                        2 | 3 => {
                                            self.save(i == 3);
                                        }
                                        4 => self.side = !self.side,
                                        5 => {
                                            self.set_mode(Mode::Live);
                                            self.toolbar = !self.toolbar
                                        }
                                        6..=8 => {
                                            let next = [Mode::Read, Mode::Split, Mode::Edit][i - 6];
                                            self.set_mode(if self.mode == next {
                                                Mode::Live
                                            } else {
                                                next
                                            });
                                        }
                                        9 => self.open_settings(),
                                        10 => self.request(ctx, Action::Guide),
                                        _ => {
                                            if let Err(e) = crate::association::choose_default() {
                                                self.error = Some(e.to_string())
                                            }
                                        }
                                    }
                                }
                            }
                        });
                });
            if panel.response.clicked_elsewhere()
                && !ctx.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|p| p.y < 43. && p.x >= right - 34.)
                })
            {
                self.more = false
            }
        }
        if self.blocked
            || self.dirty_state.1
            || ctx.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|p| p.y > screen.bottom() - 34.)
            })
        {
            Area::new(Id::new("save-state"))
                .order(Order::Foreground)
                .anchor(Align2::RIGHT_BOTTOM, vec2(-14., -5.))
                .show(ctx, |ui| {
                    let label = if self.blocked {
                        tr("保存失败 · 请另存为", "Save failed · Use Save as")
                    } else if self.dirty_state.1 {
                        tr("等待自动保存", "Saving…")
                    } else if self.doc.draft {
                        tr("已保存到本地草稿", "Local draft saved")
                    } else if self.doc.imported {
                        tr("RTF · 修改将保存为草稿", "RTF · Edits go to a draft")
                    } else if self.doc.path.is_some() {
                        tr("已保存", "Saved")
                    } else {
                        tr("仅本地存储", "Local only")
                    };
                    Frame::new()
                        .fill(paper())
                        .inner_margin(4)
                        .corner_radius(4)
                        .show(ui, |ui| {
                            ui.label(RichText::new(label).color(muted()).size(12.));
                        });
                });
        }
    }
}
