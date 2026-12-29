use crate::theme::tr;
// Text-only RTF importer. Never resolve fields, linked objects or pictures.
use encoding_rs::{Encoding, GBK, WINDOWS_1252};

#[derive(Clone, Copy)]
struct State {
    skip: bool,
    encoding: &'static Encoding,
    uc: usize,
    bold: bool,
    italic: bool,
    strike: bool,
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    units: Vec<u16>,
    out: String,
    markers: String,
}
impl Writer {
    fn flush(&mut self, s: State) {
        if self.bytes.is_empty() && self.units.is_empty() {
            return;
        }
        let mut text = String::from_utf16_lossy(&self.units);
        text.push_str(&s.encoding.decode_without_bom_handling(&self.bytes).0);
        self.bytes.clear();
        self.units.clear();
        let mut marks = String::new();
        if s.strike {
            marks.push_str("~~")
        }
        if s.bold {
            marks.push_str("**")
        }
        if s.italic {
            marks.push('*')
        }
        if marks != self.markers {
            self.end_style();
            self.out.push_str(&marks);
            self.markers = marks;
        }
        for c in text.chars() {
            if "\\*_[\x60~<".contains(c)
                || (("#>+-".contains(c)) && (self.out.is_empty() || self.out.ends_with('\n')))
            {
                self.out.push('\\');
            }
            self.out.push(c);
        }
    }
    fn end_style(&mut self) {
        let trimmed = self.out.trim_end_matches([' ', '\t']).len();
        self.out
            .insert_str(trimmed, &self.markers.chars().rev().collect::<String>());
        self.markers.clear();
    }
}

pub fn import(data: &[u8]) -> Result<String, String> {
    if !data.starts_with(br"{\rtf") {
        return Err(tr("文件缺少 RTF 标头", "Missing RTF header").into());
    }
    let mut s = State {
        skip: false,
        encoding: WINDOWS_1252,
        uc: 1,
        bold: false,
        italic: false,
        strike: false,
    };
    let mut stack = Vec::new();
    let mut w = Writer::default();
    let mut i = 0;
    let mut fallback = 0;
    let bad = tr("RTF 文件损坏或不完整", "Damaged or incomplete RTF file");
    while i < data.len() {
        let b = data[i];
        i += 1;
        let literal = match b {
            b'{' | b'}' => {
                w.flush(s);
                fallback = 0;
                if b == b'{' {
                    if stack.len() >= 256 {
                        return Err(tr("RTF 嵌套过深", "Too many nested RTF groups").into());
                    }
                    stack.push(s);
                } else {
                    s = stack.pop().ok_or(bad)?;
                    if stack.is_empty() {
                        w.end_style();
                        return Ok(w.out);
                    }
                }
                continue;
            }
            b'\r' | b'\n' => continue,
            b'\\' => {
                let c = *data.get(i).ok_or(bad)?;
                i += 1;
                match c {
                    b'\'' => {
                        let hex =
                            std::str::from_utf8(data.get(i..i + 2).ok_or(bad)?).map_err(|_| bad)?;
                        i += 2;
                        u8::from_str_radix(hex, 16).map_err(|_| bad)?
                    }
                    b'*' => {
                        w.flush(s);
                        s.skip = true;
                        continue;
                    }
                    b'~' => b' ',
                    b'_' => b'-',
                    b'-' => continue,
                    c if c.is_ascii_alphabetic() => {
                        let start = i - 1;
                        while data.get(i).is_some_and(u8::is_ascii_alphabetic) {
                            i += 1;
                        }
                        let word = &data[start..i];
                        let n = i;
                        if data.get(i) == Some(&b'-') {
                            i += 1;
                        }
                        while data.get(i).is_some_and(u8::is_ascii_digit) {
                            i += 1;
                        }
                        let num = if n == i {
                            1
                        } else {
                            std::str::from_utf8(&data[n..i])
                                .ok()
                                .and_then(|x| x.parse::<i32>().ok())
                                .ok_or(bad)?
                        };
                        if data.get(i) == Some(&b' ') {
                            i += 1;
                        }
                        if word == b"bin" {
                            i += usize::try_from(num).map_err(|_| bad)?;
                            continue;
                        }
                        if s.skip {
                            continue;
                        }
                        if word == b"u" {
                            if !w.bytes.is_empty() {
                                w.flush(s);
                            }
                            w.units.push(num as u16);
                            fallback = s.uc;
                            continue;
                        }
                        w.flush(s);
                        match word {
                            b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict"
                            | b"object" | b"fldinst" | b"header" | b"footer" | b"listtable"
                            | b"listoverridetable" | b"generator" | b"filetbl" | b"datastore"
                            | b"themedata" | b"xmlnstbl" | b"nonshppict" | b"shppict" => {
                                s.skip = true
                            }
                            b"ansicpg" => {
                                s.encoding = match num {
                                    936 => GBK,
                                    950 => encoding_rs::BIG5,
                                    932 => encoding_rs::SHIFT_JIS,
                                    949 => encoding_rs::EUC_KR,
                                    65001 => encoding_rs::UTF_8,
                                    _ => Encoding::for_label(format!("windows-{num}").as_bytes())
                                        .unwrap_or(WINDOWS_1252),
                                }
                            }
                            b"uc" => s.uc = num.clamp(0, 255) as usize,
                            b"b" => s.bold = num != 0,
                            b"i" => s.italic = num != 0,
                            b"strike" => s.strike = num != 0,
                            b"plain" => {
                                s.bold = false;
                                s.italic = false;
                                s.strike = false;
                            }
                            b"par" | b"line" | b"row" => {
                                w.end_style();
                                w.out
                                    .push_str(if word == b"line" { "  \n" } else { "\n\n" });
                            }
                            b"tab" | b"cell" => w.out.push('\t'),
                            b"bullet" => w.out.push_str("- "),
                            b"emdash" => w.out.push('—'),
                            b"endash" => w.out.push('–'),
                            b"lquote" => w.out.push('‘'),
                            b"rquote" => w.out.push('’'),
                            b"ldblquote" => w.out.push('“'),
                            b"rdblquote" => w.out.push('”'),
                            _ => {}
                        }
                        continue;
                    }
                    _ => c,
                }
            }
            _ => b,
        };
        if s.skip {
            continue;
        }
        if fallback > 0 {
            fallback -= 1;
            continue;
        }
        w.bytes.push(literal);
    }
    Err(bad.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rtf_formats() {
        assert_eq!(import(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\*\generator Test;}{\b Bold} and {\i italic}\par \u20013?\u25991?}").unwrap(),"**Bold** and *italic*\n\n中文");
    }
    #[test]
    fn rtf_codepages() {
        assert_eq!(
            import(br"{\rtf1\ansicpg936 \'d6\'d0\'ce\'c4\u-10179?\u-8704?{\pict 1234}}").unwrap(),
            "中文😀"
        );
        assert!(import(br"{\rtf1\bad").is_err());
    }
}
