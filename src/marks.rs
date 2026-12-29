//! Inline extensions shared by the editor and the read-only renderer.
//! Only these literal tags affect colors. No HTML or CSS is executed.
use crate::theme::palette;
use egui::Color32;

pub const OPEN: [&str; 4] = [
    "<mark>",
    "<mark style=\"background-color:#c8efd9\">",
    "<mark style=\"background-color:#cce5ff\">",
    "<mark style=\"background-color:#ffd6e2\">",
];

pub fn color(index: usize) -> Color32 {
    match index {
        1 => palette([200, 239, 217], [32, 86, 65]),
        2 => palette([204, 229, 255], [37, 76, 118]),
        3 => palette([255, 214, 226], [104, 51, 72]),
        _ => palette([255, 237, 163], [100, 79, 26]),
    }
}

// Keep unmatched delimiters literal. Code spans, URLs and fenced code are
// handled separately by the caller.
fn comments(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut marks = text.match_indices("%%");
    std::iter::from_fn(move || loop {
        let (a, _) = marks.next()?;
        let (b, _) = marks.next()?;
        if b > a + 2 && !text[a..b].contains('\n') {
            return Some(a..b + 2);
        }
    })
}

// Merge two sorted iterators without allocating a list for every paragraph.
// Whichever starts first owns the entire span, including any nested markers.
pub enum Part {
    Link,
    Comment,
}
pub fn parts(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, Part)> + '_ {
    let mut links = crate::links::bare(text).peekable();
    let mut notes = comments(text).peekable();
    let mut end = 0;
    std::iter::from_fn(move || loop {
        let (range, kind) = match (links.peek(), notes.peek()) {
            (None, None) => return None,
            (Some(a), Some(b)) if b.start < a.start => (notes.next()?, Part::Comment),
            (Some(_), _) => (links.next()?, Part::Link),
            _ => (notes.next()?, Part::Comment),
        };
        if range.start >= end {
            end = range.end;
            return Some((range, kind));
        }
    })
}
