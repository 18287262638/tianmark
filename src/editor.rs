use crate::theme::tr;
use egui::{
    text::{CCursor, CCursorRange},
    *,
};
use std::ops::Range;

#[derive(Default)]
pub struct Editor {
    pub selection: Range<usize>,
    pub target: Option<Range<usize>>,
    pub query: String,
    pub finding: bool,
    pub focus: bool,
    pub current: usize,
    pub byte_target: Option<usize>,
    matches: usize,
}

fn byte_at(text: &str, char_pos: usize) -> usize {
    text.char_indices()
        .nth(char_pos)
        .map_or(text.len(), |x| x.0)
}

impl Editor {
    pub fn format(&mut self, text: &mut String, open: &str, close: &str, hint: &str) {
        let start = byte_at(text, self.selection.start);
        let end = byte_at(text, self.selection.end);
        let (start, end) = if close.is_empty() {
            let start = text[..start].rfind('\n').map_or(0, |n| n + 1);
            let end = text[end..].find('\n').map_or(text.len(), |n| n + end);
            (start, end)
        } else {
            (start, end)
        };
        let selected = if start == end {
            hint
        } else {
            &text[start..end]
        };
        let first = text[..start].chars().count() + open.chars().count();
        self.selection = first..first + selected.chars().count();
        self.target = Some(self.selection.clone());
        text.replace_range(start..end, &format!("{open}{selected}{close}"));
    }
    pub fn invalidate_search(&mut self) {
        self.matches = usize::MAX;
        self.byte_target = None;
    }
    pub fn search(&mut self, ui: &mut Ui, text: &str) {
        use super::theme::{button, Icon};
        ui.horizontal(|ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(tr("查找文字", "Find text"))
                    .desired_width(230.)
                    .margin(Margin::symmetric(9, 5)),
            );
            if self.focus {
                resp.request_focus();
                self.focus = false;
            }
            let mut changed = resp.changed();
            if changed {
                self.current = 0
            }
            if changed || self.query.is_empty() || self.matches == usize::MAX {
                self.matches = if self.query.is_empty() {
                    0
                } else {
                    text.matches(&self.query).count()
                };
            }
            let len = self.matches;
            self.current %= len.max(1);
            ui.label(format!(
                "{} / {len}",
                if len == 0 { 0 } else { self.current + 1 }
            ));
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if button(ui, Some(Icon::Up), "", 32., false, tr("上一个", "Previous"))
                || (enter && ui.input(|i| i.modifiers.shift))
            {
                self.current = (self.current + len.saturating_sub(1)) % len.max(1);
                changed = true;
            } else if button(ui, Some(Icon::Down), "", 32., false, tr("下一个", "Next")) || enter
            {
                self.current = (self.current + 1) % len.max(1);
                changed = true;
            }
            if changed {
                if let Some((idx, _)) = text
                    .match_indices(&self.query)
                    .nth(self.current)
                    .filter(|_| len > 0)
                {
                    self.byte_target = Some(idx);
                    let a = text[..idx].chars().count();
                    self.target = Some(a..a + self.query.chars().count());
                }
                resp.request_focus();
            }
            if button(
                ui,
                Some(Icon::Close),
                "",
                32.,
                false,
                tr("关闭查找  Esc", "Close search  Esc"),
            ) {
                self.finding = false;
            }
        });
    }
    pub fn show(&mut self, ui: &mut Ui, text: &mut String, serial: u64, size: f32) -> bool {
        let id = Id::new(("editor", serial));
        if TextEdit::load_state(ui.ctx(), id).is_none() {
            let mut state = egui::text_edit::TextEditState::default();
            state.set_undoer(egui::util::undoer::Undoer::with_settings(
                egui::util::undoer::Settings {
                    max_undos: (4_194_304 / text.len().max(1)).clamp(2, 50),
                    ..Default::default()
                },
            ));
            state.store(ui.ctx(), id);
        }
        let jump = self.target.take();
        if let Some(range) = jump.clone() {
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(range.start),
                CCursor::new(range.end),
            )));
            state.store(ui.ctx(), id);
            if !self.finding {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        let height = ui.available_height().max(120.);
        let mut changed = false;
        let query = if self.finding {
            self.query.as_str()
        } else {
            ""
        };
        let mut layout = |ui: &Ui, src: &str, width: f32| {
            let job = source_layout(src, width, size, query, self.current);
            ui.fonts(|fonts| fonts.layout_job(job))
        };
        let area = ScrollArea::vertical()
            .id_salt(("source", serial))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().text_edit_width = ui.available_width();
                let result = TextEdit::multiline(text)
                    .id(id)
                    .font(FontId::monospace(size))
                    .layouter(&mut layout)
                    .frame(false)
                    .text_color(super::theme::ink())
                    .margin(Margin::same(2))
                    .desired_width(f32::INFINITY)
                    .desired_rows(1)
                    .min_size(vec2(ui.available_width(), height - 8.))
                    .hint_text(tr("写下第一行 Markdown…", "Start writing Markdown…"))
                    .show(ui);
                changed = result.response.changed();
                if let Some(range) = result
                    .cursor_range
                    .or_else(|| result.state.cursor.range(&result.galley))
                {
                    self.selection = range.as_sorted_char_range();
                    if jump.is_some() {
                        let rect = result
                            .galley
                            .pos_from_cursor(&range.primary)
                            .translate(result.galley_pos.to_vec2());
                        ui.scroll_to_rect(rect, Some(Align::Center));
                    }
                }
                ui.add_space(15.);
            });
        crate::selection_scroll::follow(ui.ctx(), area, id, false);
        changed
    }
}

pub(crate) fn source_layout(
    src: &str,
    width: f32,
    size: f32,
    query: &str,
    current: usize,
) -> text::LayoutJob {
    use crate::theme::*;
    let mut job = text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut selected = 0;
    let mut fenced = false;
    for line in src.split_inclusive('\n') {
        let block = line.trim_start();
        let hashes = block.bytes().take_while(|c| *c == b'#').count();
        let heading = !fenced && (1..=6).contains(&hashes) && block[hashes..].starts_with(' ');
        let fence = block.starts_with("```") || block.starts_with("~~~");
        let color = if heading {
            blue()
        } else if fence || fenced {
            palette([42, 114, 89], [121, 206, 178])
        } else if block.starts_with("> ") {
            gray()
        } else {
            ink()
        };
        if fence {
            fenced = !fenced;
        }
        let style = TextFormat {
            font_id: if heading {
                bold(size)
            } else {
                FontId::monospace(size)
            },
            color,
            line_height: Some(size * 1.55),
            ..Default::default()
        };
        let mut pos = 0;
        if !query.is_empty() {
            for (start, part) in line.match_indices(query) {
                job.append(&line[pos..start], 0., style.clone());
                let mut hit = style.clone();
                hit.background = if current == selected {
                    blue()
                } else {
                    palette([255, 233, 143], [110, 86, 35])
                };
                hit.color = if current == selected {
                    Color32::WHITE
                } else {
                    ink()
                };
                job.append(part, 0., hit);
                selected += 1;
                pos = start + part.len();
            }
        }
        job.append(&line[pos..], 0., style);
    }
    if src.is_empty() {
        job.append(
            "",
            0.,
            TextFormat {
                font_id: FontId::monospace(size),
                ..Default::default()
            },
        )
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn type_into_blank_editor() {
        let ctx = Context::default();
        let mut editor = Editor {
            target: Some(0..0),
            ..Default::default()
        };
        let mut text = String::new();
        for events in [vec![], vec![Event::Text("本地写作".into())]] {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        editor.show(ui, &mut text, 0, 16.);
                    });
                },
            );
        }
        assert_eq!(text, "本地写作");
        assert_eq!(editor.selection, 4..4);
    }
    #[test]
    fn search_and_layout_preserve_text() {
        let src = "# 你好\n\n中文、中文\n";
        let job = source_layout(src, 320., 15., "中文", 1);
        assert_eq!(job.text, src);
        let hit = job
            .sections
            .iter()
            .find(|s| s.format.background == crate::theme::blue())
            .unwrap();
        assert_eq!(hit.byte_range.start, src.rfind("中文").unwrap());
    }
    #[test]
    fn unicode_selection() {
        let mut editor = Editor {
            selection: 1..3,
            ..Default::default()
        };
        let mut text = "我爱你呀".to_owned();
        editor.format(&mut text, "**", "**", "粗体");
        assert_eq!(text, "我**爱你**呀");
        assert_eq!(editor.selection, 3..5);
    }
}
