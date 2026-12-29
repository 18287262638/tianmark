//! Format visible fragments as a single undo transaction. Paragraph boundaries,
//! list prefixes, table separators and code fences are never inside the selection.
use super::*;

impl Live {
    fn fragments(&self, src: &str) -> Vec<Span> {
        let mut start = byte(self.text(), self.selection.start);
        let end = byte(self.text(), self.selection.end);
        let mut out = vec![];
        for piece in self.text()[start..end].split_inclusive(['\n', '\t', '\u{2028}']) {
            let mut a = start;
            start += piece.len();
            let mut b = start;
            let i = self.view.runs.partition_point(|(r, _)| r.end <= a);
            for (r, f) in &self.view.runs[i..] {
                if r.start >= b {
                    break;
                }
                if !f.marker && !self.text()[a..b.min(r.end)].trim().is_empty() {
                    break;
                }
                a = b.min(r.end);
            }
            let txt = &self.text()[a..b];
            if txt.trim().is_empty() {
                continue;
            }
            a += txt.len() - txt.trim_start().len();
            b -= txt.len() - txt.trim_end().len();
            let range = self.view.to_source(a, true)..self.view.to_source(b, false);
            if range.is_empty() {
                continue;
            }
            let j = self.view.fenced.partition_point(|r| r.end <= range.start);
            if self.view.fenced.get(j).is_some_and(|r| r.start < range.end) {
                continue;
            }
            let mut r = range;
            // Widen equal boundaries only. A half-selected link must keep its URL.
            for (o, i) in self.view.pairs.iter().rev() {
                if r.start <= i.start && r.end >= i.end {
                    r.start = r.start.min(o.start);
                    r.end = r.end.max(o.end)
                }
            }
            if r.end <= src.len() {
                out.push(r)
            }
        }
        out
    }
    pub(super) fn format_selection(&mut self, src: &mut String, open: &str, close: &str) {
        let spans = self.fragments(src);
        if spans.is_empty() {
            return;
        }
        let is_same = |o: &Span, i: &Span| {
            let mark = &src[o.start..i.start];
            mark == open
                || matches!(
                    (open, mark),
                    ("**", "__" | "<strong>") | ("*", "_" | "<em>") | ("~~", "<del>")
                )
        };
        let covers = |o: &Span, i: &Span, s: &Span| {
            o.start <= s.start && o.end >= s.end
                || self.view.to_view(i.start) <= self.view.to_view(s.start)
                    && self.view.to_view(i.end) >= self.view.to_view(s.end)
        };
        let remove = spans.iter().all(|s| {
            self.view
                .pairs
                .iter()
                .any(|(o, i)| is_same(o, i) && covers(o, i, s))
        });
        let render = |left: &str, right: &str| {
            let mut changes: Vec<(Span, String)> = Vec::new();
            for s in &spans {
                let mut cuts = vec![s.start, s.end];
                let mut skip = false;
                for (o, i) in &self.view.pairs {
                    if o.end <= s.start || o.start >= s.end {
                        continue;
                    }
                    // Recolor in place, splitting an existing highlight at
                    // partial selection boundaries. Avoid nested color tags.
                    let original = &src[o.start..i.start];
                    if left != original
                        && marks::OPEN.contains(&left)
                        && marks::OPEN.contains(&original)
                    {
                        if covers(o, i, s) {
                            if s.start <= i.start {
                                changes.push((o.start..i.start, left.into()));
                            } else {
                                changes.push((s.start..s.start, format!("{right}{left}")));
                            }
                            if s.end < i.end {
                                changes.push((s.end..s.end, format!("{right}{original}")));
                            }
                            skip = true;
                            break;
                        }
                        if s.start <= o.start && s.end >= o.end {
                            changes.push((o.start..i.start, String::new()));
                            changes.push((i.end..o.end, String::new()));
                            continue;
                        }
                    }
                    if is_same(o, i) && covers(o, i, s) {
                        if remove {
                            let l = &src[o.start..i.start];
                            let r = &src[i.end..o.end];
                            if s.start <= i.start
                                || self.view.to_view(s.start) == self.view.to_view(i.start)
                            {
                                changes.push((o.start..i.start, String::new()));
                            } else {
                                changes.push((s.start..s.start, r.into()))
                            }
                            if s.end >= i.end
                                || self.view.to_view(s.end) == self.view.to_view(i.end)
                            {
                                changes.push((i.end..o.end, String::new()));
                            } else {
                                changes.push((s.end..s.end, l.into()))
                            }
                        }
                        skip = true;
                        break;
                    }
                    if is_same(o, i) && s.start <= o.start && s.end >= o.end {
                        changes.push((o.start..i.start, String::new()));
                        changes.push((i.end..o.end, String::new()));
                    } else if s.start > i.start && s.start < i.end && s.end > i.end {
                        cuts.push(i.end);
                        cuts.push(o.end)
                    } else if s.end > i.start && s.end < i.end && s.start < i.start {
                        cuts.push(o.start);
                        cuts.push(i.start)
                    }
                }
                if skip {
                    continue;
                }
                cuts.sort_unstable();
                for pair in cuts.as_chunks::<2>().0 {
                    let (a, b) = (pair[0], pair[1]);
                    if a >= b {
                        continue;
                    }
                    if self.view.pairs.iter().any(|(o, i)| {
                        (is_same(o, i)
                            || (&src[o.start..i.start] == "[" && open == "[")
                            || src[o.start..i.start].starts_with('!'))
                            && i.start <= a
                            && i.end >= b
                    }) {
                        continue;
                    }
                    let part = &src[a..b];
                    if part.trim().is_empty() {
                        continue;
                    }
                    let a = a + part.len() - part.trim_start().len();
                    let b = b - (part.len() - part.trim_end().len());
                    changes.push((a..a, left.into()));
                    changes.push((b..b, right.into()));
                }
            }
            changes.sort_by_key(|(r, _)| (r.start, r.end));
            changes.dedup();
            let mut result = String::new();
            let mut pos = 0;
            for (r, insert) in changes {
                if r.start < pos {
                    continue;
                }
                result.push_str(&src[pos..r.start]);
                result.push_str(&insert);
                pos = r.end;
            }
            result.push_str(&src[pos..]);
            result
        };
        let mut next = render(open, close);
        if next == *src {
            return;
        }
        // Adjacent emphasis runs sometimes cannot be represented by asterisks alone.
        if Projection::parse(&next).plain != self.view.plain {
            let tags = match open {
                "**" => ("<strong>", "</strong>"),
                "*" => ("<em>", "</em>"),
                "~~" => ("<del>", "</del>"),
                _ => return,
            };
            next = render(tags.0, tags.1);
            if Projection::parse(&next).plain != self.view.plain {
                return;
            }
        }
        self.commit_format(src, &next);
    }

    pub fn clear_format(&mut self, src: &mut String) {
        let a = byte(self.text(), self.selection.start);
        let b = byte(self.text(), self.selection.end);
        if a == b {
            return;
        }
        let mut changes = Vec::new();
        let mut close = String::new();
        let mut open = String::new();
        for (outer, inner) in &self.view.pairs {
            let left = &src[outer.start..inner.start];
            let start = self.view.to_view(inner.start);
            let end = self.view.to_view(inner.end);
            if left.starts_with(['[', '!']) || start >= b || end <= a {
                continue;
            }
            if a <= start {
                changes.push((outer.start..inner.start, String::new()));
            } else {
                close.insert_str(0, &src[inner.end..outer.end]);
            }
            if b >= end {
                changes.push((inner.end..outer.end, String::new()));
            } else {
                open.push_str(left);
            }
        }
        for (offset, tag) in [
            (self.view.to_source(a, true), close),
            (self.view.to_source(b, false), open),
        ] {
            if !tag.is_empty() {
                changes.push((offset..offset, tag));
            }
        }
        changes.sort_by_key(|(r, _)| (r.start, r.end));
        let mut next = String::with_capacity(src.len());
        let mut pos = 0;
        for (range, insert) in changes {
            if range.start < pos {
                return;
            }
            next.push_str(&src[pos..range.start]);
            next.push_str(&insert);
            pos = range.end;
        }
        next.push_str(&src[pos..]);
        if next != *src && Projection::parse(&next).plain == self.view.plain {
            self.commit_format(src, &next);
        }
    }

    fn commit_format(&mut self, src: &mut String, next: &str) {
        let prefix = src
            .chars()
            .zip(next.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let suffix = src[prefix..]
            .chars()
            .rev()
            .zip(next[prefix..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let selection = self.selection.clone();
        self.patch(
            src,
            prefix..src.len() - suffix,
            &next[prefix..next.len() - suffix],
            prefix..prefix,
        );
        self.selection = selection;
        self.target = Some(self.selection.clone());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn across_blocks() {
        let original="# 标题\n\n> - [x] 任务 *中文*\n>   - [ ] 另一项\n\n含有[链接](read.md)的段落\n\n```rust\nlet a = 1;\n```";
        let mut src = original.to_string();
        let mut l = Live::new(&src);
        let plain = l.text().to_owned();
        l.selection = 0..plain.chars().count();
        l.format(&mut src, "**", "**", "");
        assert!(
            src.starts_with("# **标题**\n\n> - [x] **任务 *中文***\n>   - [ ] **另一项**"),
            "{src}"
        );
        assert!(src.contains("**含有[链接](read.md)的段落**"), "{src}");
        assert!(src.ends_with("```rust\nlet a = 1;\n```"));
        assert_eq!(plain, l.text());
        l.format(&mut src, "**", "**", "");
        assert_eq!(src, original);
        l.history(&mut src, true);
        l.history(&mut src, true);
        assert_eq!(src, original);
    }
    #[test]
    fn partial_and_mixed() {
        let mut src = "**甲乙丙**\n\n第二段\n\n- **已加粗**".to_owned();
        let mut l = Live::new(&src);
        l.selection = 1..2;
        l.format(&mut src, "**", "**", "");
        assert_eq!(src, "**甲**乙**丙**\n\n第二段\n\n- **已加粗**");
        l.selection = 0..l.text().chars().count();
        l.format(&mut src, "**", "**", "");
        assert_eq!(src, "**甲乙丙**\n\n**第二段**\n\n- **已加粗**");
    }
}
