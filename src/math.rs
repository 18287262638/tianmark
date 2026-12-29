//! Inline TeX boxes. Layout uses a single unbreakable space, then restores
//! every source character for the editor, selection, search and clipboard.
use crate::theme::*;
use egui::{text::LayoutJob, *};
use ratex_types::{color::Color, display_item::DisplayList, math_style::MathStyle};
use std::{collections::VecDeque, sync::Arc};

const INLINE: &str = "TianMark.InlineMath";
const DISPLAY: &str = "TianMark.DisplayMath";
pub fn family(display: bool) -> FontFamily {
    FontFamily::Name(if display { DISPLAY } else { INLINE }.into())
}
fn mode(f: &TextFormat) -> Option<bool> {
    match &f.font_id.family {
        FontFamily::Name(n) if n.as_ref() == INLINE => Some(false),
        FontFamily::Name(n) if n.as_ref() == DISPLAY => Some(true),
        _ => None,
    }
}

fn typeset(source: &str, display: bool) -> Option<DisplayList> {
    if source.len() > 4096 {
        return None;
    }
    let input = source.replace('\u{2028}', "\n");
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let tree = ratex_parser::parse(input).ok()?;
    let [r, g, b, _] = body_color().to_array();
    let options = ratex_layout::LayoutOptions {
        style: if display {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        color: Color::rgb(r as f32 / 255., g as f32 / 255., b as f32 / 255.),
        ..Default::default()
    };
    let layout = ratex_layout::layout(&tree, &options);
    ratex_layout::validate_layout(&layout).ok()?;
    let list = ratex_layout::to_display_list(&layout);
    let height = list.height + list.depth;
    (list.width > 0.
        && list.width <= 128.
        && height > 0.
        && height <= 32.
        && list.items.len() <= 2048)
        .then_some(list)
}

fn dimensions(ctx: &Context, source: &str, display: bool) -> Option<Vec2> {
    type Metrics = VecDeque<(Id, Option<Vec2>)>;
    let id = Id::new("math-metrics");
    let key = Id::new((source, display));
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Metrics>(id);
        if let Some((_, dim)) = cache.iter().find(|(k, _)| *k == key) {
            return *dim;
        }
        let dim = typeset(source, display)
            .map(|list| vec2(list.width as f32, (list.height + list.depth) as f32));
        if cache.len() >= 384 {
            cache.pop_front();
        }
        cache.push_back((key, dim));
        dim
    })
}

const PAD: f32 = 2.;
fn physical_size(dim: Vec2, em: f32, scale: f32) -> Vec2 {
    ((dim * em + Vec2::splat(PAD * 2.)) * scale).ceil()
}
fn rasterize(source: &str, display: bool, em: f32, scale: f32) -> Option<ColorImage> {
    let list = typeset(source, display)?;
    let pixels = physical_size(
        vec2(list.width as f32, (list.height + list.depth) as f32),
        em,
        scale,
    );
    if pixels.max_elem() > 2048. || pixels.x * pixels.y > 256_000. {
        return None;
    }
    let options = ratex_render::RenderOptions {
        font_size: em,
        padding: PAD,
        device_pixel_ratio: scale,
        background_color: Color::new(0., 0., 0., 0.),
        ..Default::default()
    };
    let png = ratex_render::render_to_png(&list, &options).ok()?;
    let rgba = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}

// Cache textures only for visible expressions. Do not retain source, ASTs or PNGs.
fn texture(ctx: &Context, source: &str, display: bool, em: f32) -> Option<TextureHandle> {
    type Cache = VecDeque<(Id, TextureHandle)>;
    let scale = ctx.pixels_per_point();
    let id = Id::new("math-textures");
    let key = Id::new((source, display, em.to_bits(), scale.to_bits(), dark()));
    if let Some(handle) = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Cache>(id);
        let i = cache.iter().position(|(k, _)| *k == key)?;
        let item = cache.remove(i)?;
        let handle = item.1.clone();
        cache.push_back(item);
        Some(handle)
    }) {
        return Some(handle);
    }
    let image = rasterize(source, display, em, scale)?;
    let handle = ctx.load_texture("formula", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Cache>(id);
        cache.push_back((key, handle.clone()));
        while cache.len() > 96
            || cache.iter().map(|(_, t)| t.byte_size()).sum::<usize>() > 2 * 1024 * 1024
        {
            cache.pop_front();
        }
    });
    Some(handle)
}

pub fn layout(
    ui: &Ui,
    job: LayoutJob,
    build: impl FnOnce(&Ui, LayoutJob) -> Arc<Galley>,
) -> Arc<Galley> {
    if !job.sections.iter().any(|s| mode(&s.format).is_some()) {
        return build(ui, job);
    }
    let mut measured = job.clone();
    measured.text.clear();
    let mut boxes = vec![];
    let scale = ui.pixels_per_point();
    for section in &mut measured.sections {
        let range = section.byte_range.clone();
        let text = &job.text[range.clone()];
        let start = measured.text.len();
        let f = &mut section.format;
        let mut reserved = false;
        if let Some(display) = mode(f) {
            let size = f.font_id.size;
            if let Some(dim) = dimensions(ui.ctx(), text, display) {
                let standalone = display
                    && (range.start == 0 || job.text[..range.start].ends_with('\n'))
                    && (range.end == job.text.len() || job.text[range.end..].starts_with('\n'));
                let width = (job.wrap.max_width - 2.).max(1.);
                let em = (size * if display { 1.24 } else { 1.04 }).min((width - 6.) / dim.x);
                let px = physical_size(dim, em, scale);
                if em >= 7. && px.max_elem() <= 2048. && px.x * px.y <= 256_000. {
                    let extent = px / scale;
                    let space = if standalone {
                        width
                    } else {
                        (extent.x + 2.).min(width)
                    };
                    let mut original = f.clone();
                    original.font_id.size = em;
                    boxes.push((start, range, original));
                    // An ideographic space has a full em advance and no bitmap.
                    let advance = ui.fonts(|fonts| fonts.glyph_width(&font(24.), '\u{3000}'));
                    *f = TextFormat {
                        font_id: font(space * 24. / advance.max(1.)),
                        line_height: Some(
                            (extent.y + if standalone { 18. } else { 4. }).max(size * 1.82),
                        ),
                        color: Color32::TRANSPARENT,
                        ..Default::default()
                    };
                    measured.text.push('\u{3000}');
                    reserved = true;
                }
            }
            if !reserved {
                f.font_id = FontId::monospace(size * 0.94);
                f.color = muted();
            }
        }
        if !reserved {
            measured.text.push_str(text);
        }
        section.byte_range = start..measured.text.len();
    }
    let mut galley = build(ui, measured);
    if boxes.is_empty() {
        return galley;
    }
    let g = Arc::make_mut(&mut galley);
    let restored = Arc::make_mut(&mut g.job);
    let mut it = boxes.into_iter().peekable();
    let mut offset = 0;
    for section in &mut restored.sections {
        let start = offset;
        if let Some((_, range, format)) =
            it.next_if(|b| b.0 == section.byte_range.start && !section.byte_range.is_empty())
        {
            section.format = format;
            offset = range.end;
        } else {
            offset += section.byte_range.len();
        }
        section.byte_range = start..offset;
    }
    restored.text = job.text;
    for row in &mut g.rows {
        if !row
            .glyphs
            .iter()
            .any(|v| mode(&restored.sections[v.section_index as usize].format).is_some())
        {
            continue;
        }
        let old = std::mem::take(&mut row.glyphs);
        let single = old.len() == 1;
        for mut glyph in old {
            let section = &restored.sections[glyph.section_index as usize];
            if mode(&section.format).is_none() {
                row.glyphs.push(glyph);
                continue;
            }
            let source = &restored.text[section.byte_range.clone()];
            // The line reserves the column, but the caret and pointer hit
            // area should end at the last symbol, not at the right margin.
            if single && mode(&section.format) == Some(true) {
                if let Some(dim) = dimensions(ui.ctx(), source, true) {
                    let w = (physical_size(dim, section.format.font_id.size, scale).x / scale + 2.)
                        .min(glyph.advance_width);
                    glyph.pos.x += (glyph.advance_width - w) * 0.5;
                    glyph.advance_width = w;
                    row.rect.min.x = glyph.pos.x;
                    row.rect.max.x = glyph.pos.x + w;
                }
            }
            let chars = source.chars();
            let advance = glyph.advance_width / chars.clone().count().max(1) as f32;
            for (i, c) in chars.enumerate() {
                let mut v = glyph;
                v.pos.x += advance * i as f32;
                v.advance_width = advance;
                v.chr = c;
                row.glyphs.push(v);
            }
        }
    }
    galley
}

pub fn paint(p: &Painter, ctx: &Context, g: &Galley, origin: Pos2) {
    if !g.job.sections.iter().any(|s| mode(&s.format).is_some()) {
        return;
    }
    let clip = p.clip_rect().translate(-origin.to_vec2());
    for row in g
        .rows
        .iter()
        .skip(g.rows.partition_point(|r| r.rect.bottom() < clip.top()))
        .take_while(|r| r.rect.top() <= clip.bottom())
    {
        for group in row
            .glyphs
            .chunk_by(|a, b| a.section_index == b.section_index)
        {
            let section = &g.job.sections[group[0].section_index as usize];
            let Some(display) = mode(&section.format) else {
                continue;
            };
            let source = &g.job.text[section.byte_range.clone()];
            let center = origin
                + vec2(
                    (group[0].pos.x + group.last().unwrap().max_x()) * 0.5,
                    row.rect.center().y,
                );
            let em = section.format.font_id.size;
            if let Some(t) = texture(ctx, source, display, em) {
                let rect = Rect::from_center_size(center, t.size_vec2() / ctx.pixels_per_point());
                p.image(
                    t.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    WHITE,
                );
            } else {
                p.text(
                    center,
                    Align2::CENTER_CENTER,
                    source,
                    FontId::monospace(em),
                    muted(),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractions_roots_limits_matrices_and_fallback() {
        for (src, display) in [
            ("E=mc^2", false),
            (r"\frac{-b\pm\sqrt{b^2-4ac}}{2a}", true),
            (r"\sum_{i=1}^n i=\frac{n(n+1)}2", true),
            (r"\int_0^1 x\,dx", true),
            (r"\begin{pmatrix}a&b\\c&d\end{pmatrix}", true),
            (r"\begin{aligned}f(x)&=x^2\\f'(x)&=2x\end{aligned}", true),
        ] {
            let image = rasterize(src, display, 19., 1.5).unwrap_or_else(|| panic!("{src}"));
            assert!(image.pixels.iter().any(|p| p.a() > 120));
            assert!(image.pixels.iter().any(|p| p.a() == 0));
            if display {
                assert!(image.height() > 35);
            }
        }
        assert!(typeset(r"\frac{", false).is_none());
        assert!(typeset(&"x".repeat(5000), true).is_none());
    }
}
