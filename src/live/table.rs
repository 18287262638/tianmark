use super::*;
#[derive(Clone, Copy, Debug)]
pub enum Op {
    Above,
    Below,
    Left,
    Right,
    RemoveRow,
    RemoveCol,
    Next,
    Prev,
    Down,
    Delete,
    MergeRight,
    MergeDown,
    Split,
}

fn split_row(row: &str, base: usize) -> Vec<Span> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (idx, c) in row.char_indices() {
        if c == '|' && !escaped {
            if start > 0 || !row[..idx].trim().is_empty() {
                out.push(base + start..base + idx);
            }
            start = idx + 1;
        }
        escaped = c == '\\' && !escaped;
    }
    if !row[start..].trim().is_empty() || start == 0 {
        out.push(base + start..base + row.len())
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Merge {
    pub r: usize,
    pub c: usize,
    pub h: usize,
    pub w: usize,
}
impl Merge {
    fn covers(self, r: usize, c: usize) -> bool {
        (self.r..self.r + self.h).contains(&r) && (self.c..self.c + self.w).contains(&c)
    }
    fn tag(self) -> String {
        format!("<!--moye:{}x{}-->", self.w, self.h)
    }
    fn intersect(self, m: Self) -> bool {
        self.c < m.c + m.w && m.c < self.c + self.w && self.r < m.r + m.h && m.r < self.r + self.h
    }
}
pub(super) fn marker(raw: &str) -> Option<(usize, usize, usize)> {
    let (tag, _) = raw.strip_prefix("<!--moye:")?.split_once("-->")?;
    let (w, h) = tag.split_once('x')?;
    let w = w.parse::<usize>().ok()?;
    let h = h.parse::<usize>().ok()?;
    if w == 0 || h == 0 || w.max(h) == 1 {
        return None;
    }
    Some((w, h, tag.len() + 12))
}
pub(super) struct Grid {
    pub span: Span,
    pub cells: Vec<Vec<Span>>,
    pub row: usize,
    pub col: usize,
    pub cols: usize,
    pub merges: Vec<Merge>,
}
impl Grid {
    pub fn area(&self, r: usize, c: usize) -> Merge {
        self.merges
            .iter()
            .copied()
            .find(|m| m.covers(r, c))
            .unwrap_or(Merge { r, c, h: 1, w: 1 })
    }
    fn extension(&self, down: bool) -> Option<Merge> {
        let m = self.area(self.visible_row(), self.col);
        let mut next = m;
        if down {
            next.h += 1
        } else {
            next.w += 1
        }
        // A merge is always rectangular. Include adjacent merged cells only if they fit.
        for _ in 0..=self.merges.len() {
            if next.r + next.h > self.cells.len() - 1 || next.c + next.w > self.cols {
                return None;
            }
            let prev = next;
            for &other in &self.merges {
                if !next.intersect(other) {
                    continue;
                }
                if other.c < next.c || other.r < next.r {
                    return None;
                }
                next.w = next.w.max(other.c + other.w - next.c);
                next.h = next.h.max(other.r + other.h - next.r);
            }
            if prev == next {
                return Some(next);
            }
        }
        None
    }
    pub fn parse(src: &str, range: Span, at: usize) -> Option<Self> {
        let body = src[range.clone()].trim_end_matches('\n');
        let mut base = range.start;
        let mut row = 0;
        let mut cells = Vec::new();
        for line in body.split('\n') {
            if at >= base {
                row = cells.len();
            }
            cells.push(split_row(line, base));
            base += line.len() + 1;
        }
        if cells.len() < 2 {
            return None;
        }
        let cols = cells.iter().map(Vec::len).max()?;
        if cols == 0 {
            return None;
        }
        if row == 1 {
            row = 0;
        }
        let col = cells[row].partition_point(|r| r.end < at).min(cols - 1);
        if cols.saturating_mul(cells.len()) > 100_000 {
            return None;
        }
        let mut merges = Vec::<Merge>::new();
        for (r, line) in cells.iter().enumerate().filter(|(n, _)| *n != 1) {
            let r = r.saturating_sub(1);
            for (c, span) in line.iter().enumerate() {
                if let Some((w, h, _)) = marker(src[span.clone()].trim_start()) {
                    if w > cols - c || h > cells.len() - 1 - r {
                        continue;
                    }
                    let m = Merge { r, c, h, w };
                    if merges.iter().any(|v| v.intersect(m)) {
                        continue;
                    }
                    if (r..r + h).all(|i| {
                        (c..c + w).all(|j| {
                            (i == r && j == c)
                                || cells[physical(i)]
                                    .get(j)
                                    .is_some_and(|s| src[s.clone()].trim().is_empty())
                        })
                    }) {
                        merges.push(m)
                    }
                }
            }
        }
        Some(Self {
            merges,
            span: range.start..range.start + body.len(),
            cells,
            row,
            col,
            cols,
        })
    }
    pub fn visible_row(&self) -> usize {
        self.row.saturating_sub(1)
    }
}

pub(super) fn physical(r: usize) -> usize {
    if r == 0 {
        0
    } else {
        r + 1
    }
}
impl Live {
    pub(crate) fn table_index(&self) -> Option<usize> {
        if self.view.tables.is_empty() {
            return None;
        }
        let pos = byte(self.text(), self.selection.start);
        self.view
            .tables
            .iter()
            .position(|r| r.contains(&pos) || (pos == r.end && !self.text()[..pos].ends_with('\n')))
    }
    pub(super) fn grid(&self, src: &str) -> Option<Grid> {
        let i = self.table_index()?;
        let pos = byte(self.text(), self.selection.start);
        Grid::parse(
            src,
            self.view.raw_tables[i].clone(),
            self.view.to_source(pos, true),
        )
    }
    pub fn in_table(&self, src: &str) -> Option<(usize, usize)> {
        self.grid(src).map(|g| {
            let m = g.area(g.visible_row(), g.col);
            (m.r + 1, m.c + 1)
        })
    }
    pub fn exit_table(&mut self, src: &mut String) {
        let Some(g) = self.grid(src) else { return };
        let end = g.span.end;
        if end == src.len() {
            let next = end + 2;
            self.patch(src, end..end, "\n\n", next..next);
        } else {
            self.goto(end + 1);
        }
    }
    pub fn insert_table(&mut self, src: &mut String) {
        if self.in_table(src).is_some() {
            return;
        }
        let before = self.view.selection(self.selection.clone()).start;
        self.insert_block(
            src,
            tr(
                "| 标题一 | 标题二 | 标题三 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |",
                "| One | Two | Three |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |",
            ),
        );
        if let Some(at) = src[before..].find(tr("| 标题一", "| One")) {
            let pos = self.visible_offset(before + at + 2);
            self.target = Some(pos..pos + 3);
            self.selection = pos..pos + 3;
        }
    }
    // Replace a rectangular TSV range as one edit. Reject malformed data or
    // intersections with merges before touching the source. The caller can then
    // use ordinary single-cell paste instead.
    pub(super) fn paste_grid(&mut self, src: &mut String, text: &str) -> bool {
        if !text.contains('\t') || text.len() > 1024 * 1024 {
            return false;
        }
        let Some(g) = self.grid(src) else {
            return false;
        };
        let top = g.visible_row();
        let left = g.col;
        let Some(first) = text.lines().next() else {
            return false;
        };
        let width = first.split('\t').count();
        if width < 2 || text.lines().any(|line| line.split('\t').count() != width) {
            return false;
        }
        let height = text.lines().count();
        let cols = g.cols.max(left + width);
        let rows = (g.cells.len() - 1).max(top + height);
        let target = Merge {
            r: top,
            c: left,
            h: height,
            w: width,
        };
        if cols.saturating_mul(rows + 1) > 100_000 || g.merges.iter().any(|m| m.intersect(target)) {
            return false;
        }
        let mut output = String::new();
        let mut at = 0;
        let mut incoming = text.lines();
        for row in 0..=rows {
            if row != 0 {
                output.push('\n');
            }
            let index = row.saturating_sub(1);
            let mut values = if row != 1 && (top..top + height).contains(&index) {
                incoming.next().map(|v| v.split('\t'))
            } else {
                None
            };
            output.push('|');
            for col in 0..cols {
                output.push(' ');
                let existing = g.cells.get(row).and_then(|r| r.get(col));
                let field = if (left..left + width).contains(&col) {
                    values.as_mut().and_then(|v| v.next())
                } else {
                    None
                };
                if let Some(value) = field {
                    let value = value.replace('\\', "\\\\").replace('|', "\\|");
                    output.push_str(&value);
                    at = g.span.start + output.len();
                } else if let Some(span) = existing {
                    let old = &src[span.clone()];
                    let old = old.strip_prefix(' ').unwrap_or(old);
                    output.push_str(old.strip_suffix(' ').unwrap_or(old));
                } else if row == 1 {
                    output.push_str("---");
                }
                output.push_str(" |");
            }
        }
        self.patch(src, g.span, &output, at..at);
        true
    }

    pub fn table_op(&mut self, src: &mut String, op: Op) {
        use Op::*;
        let Some(g) = self.grid(src) else { return };
        let anchor = g.area(g.visible_row(), g.col);
        let (mut row, mut col) = (anchor.r, anchor.c);
        let mut merges = g.merges.clone();
        let mut rows = Vec::new();
        let mut align = vec!["---".to_string(); g.cols];
        for (n, cells) in g.cells.iter().enumerate() {
            let mut values = cells
                .iter()
                .map(|s| src[s.clone()].trim().to_string())
                .collect::<Vec<_>>();
            if n == 1 {
                values.resize(g.cols, "---".into());
                align = values;
            } else {
                values.resize(g.cols, String::new());
                rows.push(values);
            }
        }
        for m in &merges {
            let value = &mut rows[m.r][m.c];
            let n = marker(value).unwrap().2;
            value.drain(..n);
        }
        let mut rewrite = true;
        match op {
            Delete => {
                let p = g.span.start;
                self.patch(src, g.span, "", p..p);
                return;
            }
            MergeRight | MergeDown => {
                let Some(m) = g.extension(matches!(op, MergeDown)) else {
                    return;
                };
                let mut contents = Vec::new();
                for line in &mut rows[m.r..m.r + m.h] {
                    for v in &mut line[m.c..m.c + m.w] {
                        if !v.is_empty() {
                            contents.push(std::mem::take(v))
                        }
                    }
                }
                rows[row][col] = contents.join("<br>");
                merges.retain(|other| !m.intersect(*other));
                merges.push(m);
            }
            Split => {
                if anchor.w == 1 && anchor.h == 1 {
                    return;
                }
                merges.retain(|m| *m != anchor);
            }
            Above | Below => {
                if matches!(op, Below) {
                    row += anchor.h
                }
                for m in &mut merges {
                    if m.r >= row {
                        m.r += 1
                    } else if m.r + m.h > row {
                        m.h += 1
                    }
                }
                rows.insert(row, vec![String::new(); g.cols]);
            }
            Left | Right => {
                if matches!(op, Right) {
                    col += anchor.w
                }
                for m in &mut merges {
                    if m.c >= col {
                        m.c += 1
                    } else if m.c + m.w > col {
                        m.w += 1
                    }
                }
                align.insert(col, "---".into());
                for r in &mut rows {
                    r.insert(col, String::new())
                }
            }
            RemoveRow => {
                if rows.len() == 1 {
                    return;
                }
                for m in &mut merges {
                    if m.r > row {
                        m.r -= 1
                    } else if m.r + m.h > row {
                        if m.r == row && m.h > 1 {
                            rows[row + 1][m.c] = rows[row][m.c].clone()
                        }
                        m.h -= 1;
                    }
                }
                rows.remove(row);
                row = row.min(rows.len() - 1);
            }
            RemoveCol => {
                if g.cols == 1 {
                    return;
                }
                for m in &mut merges {
                    if m.c > col {
                        m.c -= 1
                    } else if m.c + m.w > col {
                        if m.c == col && m.w > 1 {
                            rows[m.r][col + 1] = rows[m.r][col].clone()
                        }
                        m.w -= 1;
                    }
                }
                align.remove(col);
                for r in &mut rows {
                    r.remove(col);
                }
                col = col.min(g.cols - 2);
            }
            Next | Prev | Down => {
                if matches!(op, Down) {
                    row += anchor.h;
                    let m = g.area(row, col);
                    row = m.r;
                    col = m.c;
                } else {
                    loop {
                        let idx = row * g.cols + col;
                        if idx == 0 && matches!(op, Prev) {
                            return;
                        }
                        let idx = if matches!(op, Prev) { idx - 1 } else { idx + 1 };
                        row = idx / g.cols;
                        col = idx % g.cols;
                        let m = g.area(row, col);
                        if m.r == row && m.c == col {
                            break;
                        }
                    }
                }
                if row == rows.len() {
                    rows.push(vec![String::new(); g.cols]);
                } else {
                    rewrite = false
                }
            }
        }
        merges.retain(|m| m.w > 0 && m.h > 0 && m.w.max(m.h) > 1);
        for m in merges {
            if m.covers(row, col) {
                row = m.r;
                col = m.c
            }
            rows[m.r][m.c].insert_str(0, &m.tag());
        }
        let physical = if row == 0 { 0 } else { row + 1 };
        if !rewrite {
            if let Some(cell) = g.cells[physical].get(col) {
                let raw = &src[cell.clone()];
                let lead = if raw.trim().is_empty() {
                    raw.floor_char_boundary(raw.len() / 2)
                } else {
                    raw.len() - raw.trim_start().len()
                };
                let a = self.visible_offset(cell.start + lead);
                let b = self.visible_offset(cell.start + lead + raw.trim().len());
                self.target = Some(a..b);
                self.selection = a..b;
                return;
            }
        }
        rows.insert(1, align);
        let mut next = String::new();
        let mut target = 0..0;
        for (n, r) in rows.iter().enumerate() {
            if n > 0 {
                next.push('\n');
            }
            next.push('|');
            for (m, cell) in r.iter().enumerate() {
                next.push(' ');
                let start = g.span.start + next.len();
                if n == physical && m == col {
                    target = start..start + cell.len();
                }
                next.push_str(cell);
                next.push_str(" |");
            }
        }
        self.patch(src, g.span, &next, target);
    }
    pub fn table_bar(&mut self, ui: &mut Ui, src: &mut String) {
        use Op::*;
        let Some(g) = self.grid(src) else { return };
        let m = g.area(g.visible_row(), g.col);
        ui.spacing_mut().interact_size.y = 34.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.label(
                RichText::new(format!("R{} C{}", m.r + 1, m.c + 1))
                    .color(blue())
                    .size(12.),
            );
            for (text, op) in [
                (tr("上插行", "Row ↑"), Above),
                (tr("下插行", "Row ↓"), Below),
                (tr("左插列", "Col ←"), Left),
                (tr("右插列", "Col →"), Right),
                (tr("向右合并", "Merge →"), MergeRight),
                (tr("向下合并", "Merge ↓"), MergeDown),
                (tr("拆分", "Split"), Split),
                (tr("删行", "− Row"), RemoveRow),
                (tr("删列", "− Col"), RemoveCol),
                (tr("删表", "Delete table"), Delete),
            ] {
                let enabled = match op {
                    MergeRight | MergeDown => g.extension(matches!(op, MergeDown)).is_some(),
                    Split => m.w > 1 || m.h > 1,
                    RemoveRow => g.cells.len() > 2,
                    RemoveCol => g.cols > 1,
                    _ => true,
                };
                let w = ui
                    .painter()
                    .layout_no_wrap(text.to_string(), font(14.), gray())
                    .size()
                    .x
                    + 18.;
                if enabled {
                    if button(
                        ui,
                        None,
                        text,
                        w,
                        false,
                        tr("Ctrl+Z 可撤销", "Undo with Ctrl+Z"),
                    ) {
                        self.table_op(src, op);
                    }
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 34.), Sense::hover());
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        text,
                        font(14.),
                        muted().gamma_multiply(0.52),
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn columns_rows_and_escapes() {
        let original = "标题\n\n| **甲** | 乙 |\n| :--- | ---: |\n| a\\|b | 2 |\n\n结尾";
        let mut src = original.to_owned();
        let mut l = Live::new(&src);
        let n = l.visible_offset(src.find('2').unwrap());
        l.selection = n..n;
        assert_eq!(l.in_table(&src), Some((2, 2)));
        l.table_op(&mut src, Op::Right);
        assert!(src.contains("| a\\|b | 2 |  |"));
        l.table_op(&mut src, Op::Below);
        assert_eq!(l.in_table(&src), Some((3, 3)));
        l.table_op(&mut src, Op::RemoveRow);
        l.table_op(&mut src, Op::RemoveCol);
        assert_eq!(src, original);
        l.table_op(&mut src, Op::Next);
        assert_eq!(l.in_table(&src), Some((3, 1)));
        l.history(&mut src, true);
        assert_eq!(src, original);
    }
    #[test]
    fn create_and_edit_table() {
        let mut src = String::new();
        let mut l = Live::new(&src);
        l.insert_table(&mut src);
        assert_eq!(l.in_table(&src), Some((1, 1)));
        l.table_op(&mut src, Op::Down);
        assert_eq!(l.in_table(&src), Some((2, 1)));
        l.table_op(&mut src, Op::Prev);
        assert_eq!(l.in_table(&src), Some((1, 3)));
        l.table_op(&mut src, Op::Delete);
        assert!(!src.contains('|'));
    }

    #[test]
    fn merge_split_navigation() {
        let mut src =
            "| A | B | C |\n| --- | --- | --- |\n| **甲** | 乙 | 右 |\n| 丙 | 丁 | 下 |\n"
                .to_owned();
        let original = src.clone();
        let mut l = Live::new(&src);
        let n = l.visible_offset(src.find("甲").unwrap());
        l.selection = n..n;
        l.table_op(&mut src, Op::MergeRight);
        l.table_op(&mut src, Op::MergeDown);
        assert!(
            src.contains("<!--moye:2x2-->**甲**<br>乙<br>丙<br>丁"),
            "{src}"
        );
        assert!(!l.text().contains("moye:") && !l.text().contains("<br>"));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("table.md");
        std::fs::write(&file, &src).unwrap();
        let reopened = crate::Document::load(&file).unwrap();
        let mut loaded = Live::new(&reopened.text);
        loaded.selection = l.selection.clone();
        assert_eq!(loaded.grid(&src).unwrap().merges.len(), 1);
        loaded.table_op(&mut src, Op::Next);
        assert_eq!(loaded.in_table(&src), Some((2, 3)));
        loaded.table_op(&mut src, Op::Prev);
        assert_eq!(loaded.in_table(&src), Some((2, 1)));
        loaded.table_op(&mut src, Op::Split);
        assert!(!src.contains("moye:"));
        loaded.history(&mut src, true);
        l.history(&mut src, true);
        l.history(&mut src, true);
        assert_eq!(src, original);
    }
    #[test]
    fn grid_paste_expands_and_undo_restores_the_exact_source() {
        let mut src = "| 甲 | 乙 |\n| :--- | ---: |\n| 原 | 内容 |\n".to_owned();
        let original = src.clone();
        let mut live = Live::new(&src);
        live.goto(src.find("内容").unwrap());
        live.selection = live.target.take().unwrap();
        assert!(live.paste_grid(&mut src, "北京\t价格|元\r\n杭州\t32\r\n"));
        assert!(src.contains("| :--- | ---: | --- |"));
        assert!(src.contains("| 原 | 北京 | 价格\\|元 |"));
        assert!(src.contains("|  | 杭州 | 32 |"));
        assert_eq!(live.in_table(&src), Some((3, 3)));
        let post = src.clone();
        live.history(&mut src, true);
        assert_eq!(src, original);
        live.history(&mut src, false);
        assert_eq!(src, post);
        live.goto(src.find("北京").unwrap());
        live.selection = live.target.take().unwrap();
        live.table_op(&mut src, Op::MergeRight);
        let merged = src.clone();
        assert!(!live.paste_grid(&mut src, "a\tb\nc\td"));
        assert!(!live.paste_grid(&mut src, "a\tb\nc"));
        assert_eq!(src, merged);
    }
    #[test]
    fn cell_keyboard() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let mut src = String::new();
        let mut l = Live::new(&src);
        l.insert_table(&mut src);
        let frame = |l: &mut Live, src: &mut String, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 480.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        l.show(ui, src, 1);
                    });
                },
            );
        };
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut l, &mut src, vec![]);
        frame(&mut l, &mut src, vec![Event::Text("长标题".into())]);
        assert!(src.starts_with("| 长标题 |"), "{src}");
        frame(&mut l, &mut src, vec![]);
        frame(&mut l, &mut src, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&mut l, &mut src, vec![Event::Text("新内容".into())]);
        assert!(src.contains("| 新内容 |"), "{src}");
        frame(&mut l, &mut src, vec![]);
        frame(&mut l, &mut src, vec![key(Key::Enter, Modifiers::SHIFT)]);
        frame(&mut l, &mut src, vec![Event::Text("第二行".into())]);
        assert!(src.contains("新内容<br>第二行"), "{src}");
        frame(&mut l, &mut src, vec![]);
        frame(&mut l, &mut src, vec![key(Key::Tab, Modifiers::NONE)]);
        frame(&mut l, &mut src, vec![Event::Paste("文字|一\n二".into())]);
        assert!(src.contains("| 文字\\|一<br>二 |"), "{src}");
    }
    #[test]
    fn click_then_type() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let mut src = "正文\n\n| A | B |\n| --- | --- |\n| 甲 | 乙 |\n".to_string();
        let mut l = Live::new(&src);
        let pos = pos2(340., 116.);
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![],
            vec![Event::PointerMoved(pos), click(true)],
            vec![click(false)],
            vec![],
            vec![Event::Text("追加".into())],
        ] {
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 480.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        l.show(ui, &mut src, 1);
                    });
                },
            );
        }
        assert!(src.contains("| 甲 | 乙追加 |"), "{src}");
    }

    #[test]
    fn edit_crossing_spans() {
        let mut src =
            "| A | B | C |\n| --- | --- | --- |\n| 甲 | 乙 | 右 |\n| 丙 | 丁 | 下 |".to_owned();
        let mut l = Live::new(&src);
        let n = l.visible_offset(src.find('甲').unwrap());
        l.selection = n..n;
        l.table_op(&mut src, Op::MergeDown);
        let n = l.visible_offset(src.find('丁').unwrap());
        l.selection = n..n;
        l.table_op(&mut src, Op::Above);
        assert!(src.contains("<!--moye:1x3-->甲<br>丙"), "{src}");
        l.table_op(&mut src, Op::RemoveRow);
        assert!(src.contains("<!--moye:1x2-->甲<br>丙"));
        let n = l.visible_offset(src.find('甲').unwrap());
        l.selection = n..n;
        l.table_op(&mut src, Op::RemoveRow);
        assert!(src.ends_with("| 甲<br>丙 | 丁 | 下 |"), "{src}");
        l.table_op(&mut src, Op::MergeRight);
        l.table_op(&mut src, Op::RemoveCol);
        assert!(src.ends_with("| 甲<br>丙<br>丁 | 下 |"), "{src}");
    }
}
