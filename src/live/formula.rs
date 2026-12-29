//! Expand only the selected formula. All edits still pass through the normal
//! Markdown patch/undo path, including IME commits, save and file conflicts.
use super::*;

impl Live {
    pub fn editing_math(&self) -> bool {
        self.view.editing_formula.is_some()
    }

    fn project_math(&mut self, src: &str, active: Option<usize>, caret: Span, focus: bool) {
        self.view = Projection::parse_at(src, active);
        self.layout_cache = Default::default();
        self.typing_inside = None;
        self.selection = self.visible_offset(caret.start)..self.visible_offset(caret.end);
        self.target = focus.then(|| self.selection.clone());
    }

    pub fn finish_math(&mut self, src: &str) {
        if let Some(span) = self.view.editing_formula.clone() {
            self.project_math(src, None, span.end..span.end, true);
        }
    }

    pub(super) fn formula_enter(&mut self, ui: &Ui, src: &mut String) {
        if !ui.input(|i| i.events.iter().any(|e|matches!(e,Event::Key{key:Key::Enter,pressed:true,modifiers,..} if modifiers.is_none()))) {return;}
        if self.editing_math() {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.finish_math(src);
            }
            return;
        }
        if !self.selection.is_empty() {
            return;
        }
        let at = self.caret_source();
        if !src[..at].ends_with("$$")
            || (at != 2 && !src[..at].ends_with("\n$$"))
            || at < src.len() && !src[at..].starts_with('\n')
            || self
                .view
                .fenced
                .iter()
                .chain(&self.view.formulas)
                .any(|r| r.contains(&(at - 2)))
        {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            let pos = at + 1;
            self.patch(src, at..at, "\n\n$$", pos..pos);
            self.project_math(src, Some(at - 2), pos..pos, true);
        }
    }

    pub fn insert_math(&mut self, src: &mut String, block: bool) {
        if self.editing_math() {
            self.finish_math(src);
            return;
        }
        let empty = self.selection.is_empty();
        if block {
            let body = "$$\nx = y\n$$";
            self.insert_block(src, body);
            let Some(span) = self
                .view
                .formulas
                .iter()
                .find(|r| r.end + 2 == self.caret_source())
                .cloned()
            else {
                return;
            };
            let start = span.start + 3;
            self.project_math(src, Some(span.start), start..start + 5, true);
        } else {
            self.format(src, "$", "$", "x + y");
            if empty {
                let caret = self.view.selection(self.selection.clone());
                if let Some(span) = self.view.formulas.iter().find(|r| r.contains(&caret.start)) {
                    self.project_math(src, Some(span.start), caret, true);
                }
            }
        }
    }

    pub(super) fn formula_interaction(
        &mut self,
        ui: &Ui,
        src: &str,
        out: &egui::text_edit::TextEditOutput,
        options: ViewOptions<'_>,
    ) {
        if options.locked
            || self.raw
            || self.view.formulas.is_empty()
            || self.changed
            || options.find.is_some()
        {
            return;
        }
        let focused = out.response.has_focus() || ui.memory(|m| m.has_focus(options.cell_id()));
        let clicked = ui.input(|i| i.pointer.primary_clicked());
        let active = self.view.editing_formula.clone();
        let moving = ui.input(|i| {
            [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
            ]
            .iter()
            .any(|k| i.key_pressed(*k))
        });
        if !clicked && !moving && (focused || active.is_none()) {
            return;
        }
        let at = byte(self.text(), self.selection.start);
        let caret = self.view.selection(self.selection.clone());
        let inside = ui.rect_contains_pointer(out.response.rect)
            && (self.table_index().is_some()
                || ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                    let local = p - out.galley_pos.to_vec2();
                    out.galley
                        .rows
                        .iter()
                        .any(|r| r.rect.expand(1.).contains(local))
                }));
        if (clicked && inside || moving && focused) && self.selection.is_empty() {
            let i = self
                .view
                .formulas
                .partition_point(|r| self.view.to_view(r.end) < at);
            if let Some(span) = self.view.formulas.get(i) {
                let start = self.view.to_view(span.start);
                let end = self.view.to_view(span.end);
                if start <= at && at <= end && (clicked || start < at && at < end) {
                    if active.as_ref() == Some(span) {
                        return;
                    }
                    let n = if src[span.clone()].starts_with("$$") {
                        2
                    } else {
                        1
                    };
                    let body = &src[span.start + n..span.end - n];
                    let from = span.start + n + body.len() - body.trim_start().len();
                    let to = span.start + n + body.trim_end().len();
                    let pos = caret.start.clamp(from, to.max(from));
                    self.project_math(src, Some(span.start), pos..pos, true);
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }
        if active.is_some() && self.target.is_none() {
            self.project_math(src, None, caret, focused);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_and_block_templates_are_selected_and_undoable() {
        for block in [false, true] {
            let mut src = "中文".to_owned();
            let mut live = Live::new(&src);
            live.selection = 2..2;
            live.insert_math(&mut src, block);
            assert!(live.editing_math(), "{src}");
            assert_eq!(live.selection.len(), 5);
            live.replace_selected(&mut src, r"\frac{1}{2}", false);
            assert!(live.editing_math());
            live.finish_math(&src);
            assert!(!live.editing_math());
            assert!(src.contains(r"\frac{1}{2}"));
            assert_eq!(live.text(), Live::new(&src).text());
            live.history(&mut src, true);
            live.history(&mut src, true);
            assert_eq!(src, "中文");
        }
    }

    #[test]
    fn click_edit_exit_undo_and_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("math.md");
        for block in [false, true] {
            let ctx = Context::default();
            setup(&ctx);
            let original = if block {
                "前文\n\n$$\nx^2\n$$\n\n后文"
            } else {
                "前文 $x^2$ 后文"
            };
            std::fs::write(&path, original).unwrap();
            let mut doc = crate::Document::load(&path).unwrap();
            let mut live = Live::new(&doc.text);
            let frame = |live: &mut Live, src: &mut String, events| {
                let mut point = None;
                let output = ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            live.show(ui, src, 41 + u64::from(block));
                        });
                    },
                );
                for s in output.shapes {
                    if let Shape::Text(t) = s.shape {
                        if t.galley.text() == live.text() {
                            let at = live.text().find("x^2").unwrap_or(0);
                            let cursor = t
                                .galley
                                .from_ccursor(CCursor::new(chars(live.text(), at) + 1));
                            point =
                                Some(t.pos + t.galley.pos_from_cursor(&cursor).center().to_vec2());
                        }
                    }
                }
                point
            };
            let button = |pos, pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            frame(&mut live, &mut doc.text, vec![]);
            let p = frame(&mut live, &mut doc.text, vec![]).unwrap();
            frame(&mut live, &mut doc.text, button(p, true));
            frame(&mut live, &mut doc.text, button(p, false));
            frame(&mut live, &mut doc.text, vec![]);
            assert!(
                live.editing_math(),
                "{original} {p:?} {:?} {:?}",
                live.selection,
                live.text()
            );
            assert!(!doc.dirty());
            assert_eq!(live.text(), original);
            frame(&mut live, &mut doc.text, vec![Event::Text("y".into())]);
            assert_eq!(doc.text, original.replace("x^2", "xy^2"));
            if block {
                frame(
                    &mut live,
                    &mut doc.text,
                    vec![Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                );
            } else {
                for down in [true, false] {
                    frame(&mut live, &mut doc.text, button(pos2(12., 21.), down));
                }
            }
            assert!(!live.editing_math());
            assert!(!live.text().contains('$'));
            doc.auto_save().unwrap();
            assert_eq!(
                crate::Document::load(&path).unwrap().text,
                original.replace("x^2", "xy^2")
            );
            live.history(&mut doc.text, true);
            assert_eq!(doc.text, original);
        }
    }

    #[test]
    fn math_delimiters_keep_code_prices_and_line_markers_literal() {
        let src = "单价 $35 和 $42\n\n\x60$x$\x60\n\n$$\na\n- b\n= c\n$$\n\n~~~\n$$E=mc^2$$\n~~~";
        let live = Live::new(src);
        assert_eq!(live.view.formulas.len(), 1);
        assert!(live.text().contains("$35 和 $42"));
        assert!(live.text().contains("- b"));
        assert!(live.text().contains("$$E=mc^2$$"));
    }
}
