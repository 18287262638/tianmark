//! Block prefixes are kept independent so adding a quote never discards a list or heading.
use super::*;

fn leading_space(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}
pub(super) fn markers(line: &str) -> Vec<Span> {
    let mut pos = leading_space(line);
    let mut result = Vec::new();
    while pos < line.len() {
        let marker = prefix(&line[pos..]);
        if marker.is_empty() {
            break;
        }
        result.push(pos..pos + marker.len());
        pos += marker.len();
        if marker.starts_with('#') || marker.contains('[') {
            break;
        }
        pos += leading_space(&line[pos..]);
    }
    result
}
pub(super) fn next_prefix(line: &str) -> Option<(usize, String)> {
    let parts = markers(line);
    let last = parts.last()?;
    if line[last.clone()].starts_with('#') {
        return None;
    }
    let mut insert = line[..last.start].to_owned();
    let p = &line[last.clone()];
    if p.contains('[') {
        insert.push_str("- [ ] ")
    } else if p.starts_with(|c: char| c.is_ascii_digit()) {
        let n = p[..p.len() - 2].parse::<u32>().ok()?;
        insert.push_str(&format!("{}{}", n.saturating_add(1), &p[p.len() - 2..]));
    } else {
        insert.push_str(p)
    }
    Some((last.end, insert))
}
impl Live {
    pub fn block_format(&mut self, src: &mut String, command: &str) {
        if self.selection.is_empty() && self.in_table(src).is_some() {
            return;
        }
        let selection = self.view.selection(self.selection.clone());
        let a = src[..selection.start].rfind('\n').map_or(0, |n| n + 1);
        let last = if selection.end > selection.start && src[..selection.end].ends_with('\n') {
            selection.end - 1
        } else {
            selection.end
        };
        let b = src[last..].find('\n').map_or(src.len(), |n| last + n);
        let old = &src[a..b];
        let mut result = String::new();
        let mut cursor = a;
        let mut line_start = a;
        let mut number = 0;
        let matching = |p: &str| {
            p == command
                || command.contains('[') && p.contains('[')
                || command == "1. " && p.as_bytes().first().is_some_and(u8::is_ascii_digit)
        };
        let mut offset = a;
        let remove_all = old.split('\n').all(|line| {
            let at = offset;
            offset += line.len() + 1;
            line.trim().is_empty()
                || self.view.anchors.iter().any(|span| span.contains(&at))
                || markers(line).iter().any(|p| matching(&line[p.clone()]))
        });
        for (n, line) in old.split('\n').enumerate() {
            if n != 0 {
                result.push('\n')
            }
            let at = line_start;
            line_start += line.len() + 1;
            let protected = |spans: &[Span]| {
                spans
                    .get(spans.partition_point(|r| r.end <= at))
                    .is_some_and(|r| r.start <= at + line.len())
            };
            if (!self.selection.is_empty() && line.trim().is_empty())
                || protected(&self.view.anchors)
                || protected(&self.view.fenced)
                || protected(&self.view.raw_tables)
            {
                result.push_str(line);
                continue;
            }
            number += 1;
            let parts = markers(line);
            let first = leading_space(line);
            let mut line_new = line.to_string();
            match command {
                "indent" | "outdent" => {
                    let mut base = 0;
                    for p in &parts {
                        if &line[p.clone()] == "> " {
                            base = p.end;
                        } else {
                            break;
                        }
                    }
                    if command == "indent" {
                        if parts.last().is_some_and(|p| &line[p.clone()] == "> ") {
                            line_new.insert_str(base, "> ")
                        } else {
                            line_new.insert_str(base, "  ")
                        }
                    } else {
                        let spaces = leading_space(&line[base..]).min(2);
                        if spaces > 0 {
                            line_new.replace_range(base..base + spaces, "")
                        } else if base > 0 {
                            line_new.replace_range(base - 2..base, "")
                        }
                    }
                }
                "> " => {
                    if line[first..].starts_with("> ") {
                        if remove_all {
                            line_new.replace_range(first..first + 2, "");
                        }
                    } else {
                        line_new.insert_str(first, "> ");
                    }
                }
                _ => {
                    let heading = command.starts_with('#');
                    let part = parts.iter().find(|s| {
                        let p = &line[(*s).clone()];
                        p != "> " && p.starts_with('#') == heading
                    });
                    let prefix = if command == "1. " {
                        format!("{}. ", number)
                    } else {
                        command.to_owned()
                    };
                    if let Some(p) = part {
                        if remove_all && matching(&line[p.clone()]) {
                            line_new.replace_range(p.clone(), "");
                        } else if !matching(&line[p.clone()]) || command == "1. " {
                            line_new.replace_range(p.clone(), &prefix);
                        }
                    } else {
                        let at = if heading {
                            parts.last().map_or(first, |p| p.end)
                        } else {
                            parts
                                .iter()
                                .find(|p| line[(*p).clone()].starts_with('#'))
                                .map_or_else(|| parts.last().map_or(first, |p| p.end), |p| p.start)
                        };
                        line_new.insert_str(at, &prefix);
                    }
                }
            }
            if n == 0 {
                let distance = line.len().saturating_sub(selection.start - a);
                let start = line_new.len().saturating_sub(distance);
                cursor = a + line_new.floor_char_boundary(start);
            }
            result.push_str(&line_new);
        }
        let end = if !self.selection.is_empty() {
            a + result.len().saturating_sub(b.saturating_sub(last))
        } else {
            cursor
        };
        let end = a + result.floor_char_boundary((end - a).min(result.len()));
        self.patch(src, a..b, &result, cursor..end.max(cursor));
    }
    pub(super) fn list_line(&self, src: &str) -> bool {
        let pos = self.view.selection(self.selection.clone()).start;
        let start = src[..pos].rfind('\n').map_or(0, |n| n + 1);
        !markers(&src[start..]).is_empty()
    }
    // Extend a selection which starts or ends on a nested child to include its syntax.
    // When the selection is wholly inside a style, insert inside the existing delimiters.
    pub(super) fn balanced(&self, mut range: Span) -> Span {
        if range.is_empty() {
            return range;
        }
        for (outer, inner) in self.view.pairs.iter().rev() {
            if range.start <= inner.start && range.end >= inner.end {
                range.start = range.start.min(outer.start);
                range.end = range.end.max(outer.end);
            } else if range.start < inner.start && range.end > inner.start && range.end < inner.end
            {
                range.end = outer.end;
            } else if range.end > inner.end && range.start > inner.start && range.start < inner.end
            {
                range.start = outer.start;
            }
        }
        range
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_task_preserves_nested_styles() {
        let mut s = "- [x] **中文**".to_string();
        let mut l = Live::new(&s);
        l.selection = 2..4;
        l.block_format(&mut s, "> ");
        assert_eq!(s, "> - [x] **中文**");
        assert_eq!(l.text(), "▍ ☑ 中文");
        assert_eq!(s.as_bytes()[l.view.tasks[0].1], b'x');
        l.block_format(&mut s, "indent");
        assert_eq!(s, ">   - [x] **中文**");
        l.block_format(&mut s, "outdent");
        l.block_format(&mut s, "> ");
        assert_eq!(s, "- [x] **中文**");
        assert_eq!(next_prefix(">   9. 完成").unwrap().1, ">   10. ");
    }
    #[test]
    fn multi_line_and_inline_styles() {
        let mut s = "甲\n乙".to_string();
        let mut l = Live::new(&s);
        l.selection = 0..3;
        l.block_format(&mut s, "- ");
        assert_eq!(s, "- 甲\n- 乙");
        let mut s = "前**重点**后".to_string();
        let mut l = Live::new(&s);
        l.selection = 0..3;
        l.format(&mut s, "~~", "~~", "删除");
        assert_eq!(s, "~~前**重点**~~后");
        assert_eq!(l.text(), "前重点后");
        l.selection = 1..3;
        l.format(&mut s, "*", "*", "斜体");
        assert_eq!(l.text(), "前重点后");
        assert!(l
            .view
            .runs
            .iter()
            .any(|(_, f)| f.bold && f.italic && f.strike));
    }

    #[test]
    fn multi_block_preserves_structures() {
        let mut src =
            "> - [x] 已完成\n\n- [ ] 下一步\n\n```\n# code\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |"
                .to_owned();
        let mut l = Live::new(&src);
        l.selection = 0..l.text().chars().count();
        l.block_format(&mut src, "> ");
        assert!(
            src.starts_with("> - [x] 已完成\n\n> - [ ] 下一步\n\n```\n# code\n```"),
            "{src}"
        );
        assert!(src.ends_with("| A | B |\n|---|---|\n| 1 | 2 |"));
    }
}
