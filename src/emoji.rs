//! Windows emoji are layered color glyphs. Use the system font's flat COLR
//! layers, which are also present in newer Segoe UI Emoji fonts with gradients.
use ab_glyph_rasterizer::{point, Point, Rasterizer};
use egui::{text::LayoutJob, *};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

fn font() -> Option<&'static Face<'static>> {
    static FILE: OnceLock<Option<memmap2::Mmap>> = OnceLock::new();
    static FACE: OnceLock<Option<Face<'static>>> = OnceLock::new();
    FACE.get_or_init(|| {
        let data = FILE
            .get_or_init(|| {
                let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?)
                    .join("Fonts/seguiemj.ttf");
                let file = std::fs::File::open(path).ok()?;
                // Read-only system font, mapped for the lifetime of the parsed face.
                unsafe { memmap2::Mmap::map(&file).ok() }
            })
            .as_ref()?;
        Face::parse(data, 0).ok()
    })
    .as_ref()
}

fn layers(c: char) -> Option<&'static [u8]> {
    if !matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2300}'..='\u{23ff}' | '\u{2600}'..='\u{27bf}') {
        return None;
    }
    let face = font()?;
    let id = face.glyph_index(c)?.0;
    let data = face.raw_face().table(Tag::from_bytes(b"COLR"))?;
    // Both COLR versions start with the same sorted base and layer records.
    let offset = |at| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    let base = offset(4)?;
    let mut lo = 0;
    let mut hi = u16::from_be_bytes(data.get(2..4)?.try_into().ok()?) as usize;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let start = base + mid * 6;
        let record = data.get(start..start + 6)?;
        match u16::from_be_bytes([record[0], record[1]]).cmp(&id) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                let first = u16::from_be_bytes([record[2], record[3]]) as usize;
                let n = u16::from_be_bytes([record[4], record[5]]) as usize;
                let start = offset(8)? + first * 4;
                return data.get(start..start + n * 4).filter(|s| !s.is_empty());
            }
        }
    }
    None
}

struct Outline {
    raster: Rasterizer,
    start: Point,
    last: Point,
    scale: f32,
    origin: Point,
}
impl Outline {
    fn map(&self, x: f32, y: f32) -> Point {
        point(
            self.origin.x + x * self.scale,
            self.origin.y - y * self.scale,
        )
    }
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.map(x, y);
        self.last = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let next = self.map(x, y);
        self.raster.draw_line(self.last, next);
        self.last = next;
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let next = self.map(x, y);
        self.raster.draw_quad(self.last, self.map(x1, y1), next);
        self.last = next;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let next = self.map(x, y);
        self.raster
            .draw_cubic(self.last, self.map(x1, y1), self.map(x2, y2), next);
        self.last = next;
    }
    fn close(&mut self) {
        self.raster.draw_line(self.last, self.start);
    }
}

fn rasterize(c: char, side: usize) -> Option<ColorImage> {
    let face = font()?;
    let palette = ttf_parser::cpal::Table::parse(face.raw_face().table(Tag::from_bytes(b"CPAL"))?)?;
    let records = layers(c)?.as_chunks::<4>().0.iter().map(|b| {
        (
            GlyphId(u16::from_be_bytes([b[0], b[1]])),
            u16::from_be_bytes([b[2], b[3]]),
        )
    });
    let mut bounds = Rect::NOTHING;
    for (glyph, _) in records.clone() {
        if let Some(r) = face.glyph_bounding_box(glyph) {
            bounds.extend_with(pos2(r.x_min.into(), r.y_min.into()));
            bounds.extend_with(pos2(r.x_max.into(), r.y_max.into()));
        }
    }
    if !bounds.is_positive() {
        return None;
    }
    let scale = (side as f32 - 1.) / bounds.width().max(bounds.height());
    let half = side as f32 / 2.;
    let mut canvas = Outline {
        raster: Rasterizer::new(side, side),
        start: point(0., 0.),
        last: point(0., 0.),
        scale,
        origin: point(
            half - bounds.center().x * scale,
            half + bounds.center().y * scale,
        ),
    };
    let mut image = ColorImage::new([side, side], Color32::TRANSPARENT);
    for (glyph, idx) in records {
        let col = palette
            .get(0, idx)
            .unwrap_or(ttf_parser::RgbaColor::new(0, 0, 0, 255));
        canvas.raster.clear();
        face.outline_glyph(glyph, &mut canvas);
        canvas.raster.for_each_pixel(|i, a| {
            let alpha = (col.alpha as f32 * a).round() as u8;
            if alpha != 0 {
                let src = Color32::from_rgba_unmultiplied(col.red, col.green, col.blue, alpha);
                image.pixels[i] = image.pixels[i].blend(src);
            }
        });
    }
    Some(image)
}

// Substitute only in the measurement job, one scalar per scalar. Restore the
// original job and characters for selections, clipboard and cell editing.
pub fn layout(
    ui: &Ui,
    job: LayoutJob,
    build: impl FnOnce(&Ui, LayoutJob) -> Arc<Galley>,
) -> Arc<Galley> {
    let selector = |c| matches!(c, '\u{fe0e}' | '\u{fe0f}');
    if !job.text.chars().any(|c| selector(c) || layers(c).is_some()) {
        return build(ui, job);
    }
    let mut measured = job.clone();
    measured.text.clear();
    for section in &mut measured.sections {
        let start = measured.text.len();
        for c in job.text[section.byte_range.clone()].chars() {
            measured.text.push(if selector(c) {
                '\u{200b}'
            } else if layers(c).is_some() {
                '\u{3000}'
            } else {
                c
            });
        }
        section.byte_range = start..measured.text.len();
    }
    let mut result = build(ui, measured);
    let g = Arc::make_mut(&mut result);
    // Chinese punctuation wrapping can split a section during measurement.
    let mut restored = (*g.job).clone();
    let mut chars = job.text.chars();
    let mut byte = 0;
    for section in &mut restored.sections {
        let count = restored.text[section.byte_range.clone()].chars().count();
        let start = byte;
        byte += chars
            .by_ref()
            .take(count)
            .map(char::len_utf8)
            .sum::<usize>();
        section.byte_range = start..byte;
    }
    restored.text = job.text;
    for (glyph, c) in g
        .rows
        .iter_mut()
        .flat_map(|r| &mut r.glyphs)
        .zip(restored.text.chars().filter(|&c| c != '\n'))
    {
        glyph.chr = c;
    }
    g.job = Arc::new(restored);
    result
}

pub fn paint(painter: &Painter, ctx: &Context, g: &Galley, origin: Pos2) {
    crate::math::paint(painter, ctx, g, origin);
    let clip = painter.clip_rect().translate(-origin.to_vec2());
    for row in g
        .rows
        .iter()
        .skip(g.rows.partition_point(|r| r.rect.bottom() < clip.top()))
        .take_while(|r| r.rect.top() <= clip.bottom())
    {
        for glyph in &row.glyphs {
            let c = glyph.chr;
            if layers(c).is_none() {
                continue;
            }
            let size = g.job.sections[glyph.section_index as usize]
                .format
                .font_id
                .size;
            let width = glyph.advance_width.min(size);
            let center = origin
                + vec2(
                    glyph.pos.x + glyph.advance_width * 0.5,
                    glyph.pos.y - glyph.font_ascent + glyph.font_height * 0.5,
                );
            let rect = Rect::from_center_size(center, Vec2::splat(width));
            if !painter.clip_rect().intersects(rect) {
                continue;
            }
            let px = (width * ctx.pixels_per_point()).round().clamp(8., 96.) as usize;
            let key = Id::new("color-emoji");
            type Cache = HashMap<(char, usize), TextureHandle>;
            let id = ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<Cache>(key)
                    .get(&(c, px))
                    .map(TextureHandle::id)
            });
            let id = if let Some(id) = id {
                id
            } else {
                let Some(bitmap) = rasterize(c, px) else {
                    continue;
                };
                let tex = ctx.load_texture("emoji", bitmap, TextureOptions::LINEAR);
                let id = tex.id();
                ctx.data_mut(|d| {
                    let cache = d.get_temp_mut_or_default::<Cache>(key);
                    if cache.len() >= 128 {
                        cache.clear();
                    }
                    cache.insert((c, px), tex);
                });
                id
            };
            painter.image(
                id,
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_emoji_keep_text_offsets_and_render_color() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let text = "⌨️ 中文测试\n🌟 版本 ✨ 🟢 🔵";
                let g = crate::live::typography::layout(
                    ui,
                    LayoutJob::simple(text.into(), crate::theme::font(17.), Color32::BLACK, 100.),
                );
                assert_eq!(g.text(), text);
                assert_eq!(g.rows[0].glyphs[1].advance_width, 0.);
                for i in 0..=text.chars().count() {
                    assert_eq!(g.from_ccursor(text::CCursor::new(i)).ccursor.index, i);
                }
                if font().is_some() {
                    for c in ['🌟', '✨', '🔵'] {
                        let image = rasterize(c, 24).unwrap();
                        assert!(image.pixels.iter().any(|p| p.r() != p.b()));
                    }
                }
            });
        });
    }
}
