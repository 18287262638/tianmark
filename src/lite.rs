//! Low-memory software rasterizer for egui's premultiplied, sRGB triangle meshes.
// Scanline spans keep solid panels cheap. The compositor presents the Win32 surface.
use egui::{
    epaint::{Primitive, Vertex},
    TextureId, *,
};
use std::collections::HashMap;
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

struct Pixels {
    w: usize,
    h: usize,
    data: Vec<u32>,
}
#[derive(Default)]
pub struct Surface {
    textures: HashMap<TextureId, Pixels>,
    frame: Vec<u32>,
}

fn bgra(c: Color32) -> u32 {
    u32::from_le_bytes([c.b(), c.g(), c.r(), c.a()])
}
fn scale(c: u32, a: u32) -> u32 {
    let a = a + 1;
    ((((c & 0xff00ff) * a) >> 8) & 0xff00ff) | ((((c >> 8) & 0xff00ff) * a) & 0xff00ff00)
}
fn put(dst: &mut u32, c: u32) {
    let a = c >> 24;
    if a == 255 {
        *dst = c
    } else if c != 0 {
        // ecolor can encode a bright translucent channel above alpha.
        // Saturate each lane independently instead of carrying into its neighbor.
        let src = c.to_le_bytes();
        let bg = scale(*dst, 255 - a).to_le_bytes();
        *dst = u32::from_le_bytes(std::array::from_fn(|i| src[i].saturating_add(bg[i])));
    }
}
#[test]
fn translucent_bright_edges_do_not_wrap_channels() {
    let mut pixel = bgra(Color32::WHITE);
    put(
        &mut pixel,
        bgra(Color32::from_rgba_unmultiplied(255, 255, 0, 128)),
    );
    assert_eq!(pixel.to_le_bytes(), [127, 255, 255, 255]);
}
fn multiply(a: u32, b: u32) -> u32 {
    if b == u32::MAX {
        return a;
    }
    if a == u32::MAX {
        return b;
    }
    if b == (b >> 24) * 0x01010101 {
        return scale(a, b >> 24);
    }
    let mut out = 0;
    for shift in [0, 8, 16, 24] {
        out |= ((((a >> shift) & 255) * (((b >> shift) & 255) + 1)) >> 8) << shift;
    }
    out
}
impl Pixels {
    fn sample(&self, u: f32, v: f32) -> u32 {
        self.data[(v as usize).min(self.h - 1) * self.w + (u as usize).min(self.w - 1)]
    }
}
fn ceiling(v: f32) -> usize {
    (v - 0.5).ceil() as usize
}
fn triangle(
    buffer: &mut [u32],
    width: usize,
    clip: [usize; 4],
    tex: &Pixels,
    points: [Vertex; 3],
    ppp: f32,
) {
    let [a, b, c] = points;
    let [p, q, r] = points.map(|v| v.pos.to_vec2() * ppp);
    let (u, v) = (q - p, r - p);
    let det = u.x * v.y - v.x * u.y;
    if det.abs() < 0.00001 {
        return;
    }
    let low = ceiling(p.y.min(q.y).min(r.y)).max(clip[1]);
    let high = ceiling(p.y.max(q.y).max(r.y)).min(clip[3]);
    let [ta, tb, tc] = points.map(|v| vec2(v.uv.x * tex.w as f32, v.uv.y * tex.h as f32));
    let grad = (tb - ta) * (v.y / det) - (tc - ta) * (u.y / det);
    let uniform = a.color == b.color && a.color == c.color;
    let solid = ta == tb && ta == tc;
    let color = bgra(a.color);
    let tint = multiply(color, tex.sample(ta.x, ta.y));
    for y in low..high {
        let fy = y as f32 + 0.5;
        let (mut l, mut h) = (f32::MAX, f32::MIN);
        for (s, t) in [(p, q), (p, r), (q, r)] {
            if (s.y > fy) != (t.y > fy) {
                let x = s.x + (t.x - s.x) * ((fy - s.y) / (t.y - s.y));
                l = l.min(x);
                h = h.max(x);
            }
        }
        let start = ceiling(l).max(clip[0]);
        let end = ceiling(h).min(clip[2]);
        if start >= end {
            continue;
        }
        let row = &mut buffer[y * width + start..y * width + end];
        if uniform && solid {
            if tint >> 24 == 255 {
                row.fill(tint)
            } else if tint != 0 {
                for dst in row {
                    put(dst, tint)
                }
            }
            continue;
        }
        let (x0, y0) = (start as f32 + 0.5 - p.x, fy - p.y);
        let mut s = (x0 * v.y - y0 * v.x) / det;
        let mut t = (y0 * u.x - x0 * u.y) / det;
        let mut uv = ta + (tb - ta) * s + (tc - ta) * t;
        for dst in row {
            let col = if uniform {
                color
            } else {
                let mut channels = [0; 4];
                for (k, j) in channels.iter_mut().enumerate() {
                    *j = (a.color[k] as f32 * (1. - s - t)
                        + b.color[k] as f32 * s
                        + c.color[k] as f32 * t
                        + 0.5) as u8;
                }
                s += v.y / det;
                t -= u.y / det;
                bgra(Color32::from_rgba_premultiplied(
                    channels[0],
                    channels[1],
                    channels[2],
                    channels[3],
                ))
            };
            put(dst, multiply(col, tex.sample(uv.x, uv.y)));
            uv += grad;
        }
    }
}

impl Surface {
    pub fn draw(
        &mut self,
        win: &Window,
        ctx: &Context,
        output: egui_directx11::RendererOutput,
        _frame: u64,
    ) {
        let size = win.inner_size();
        let (w, h) = (size.width as usize, size.height as usize);
        let ppp = output.pixels_per_point;
        let meshes = ctx.tessellate(output.shapes, ppp);
        for (id, patch) in output.textures_delta.set {
            let [pw, ph] = patch.image.size();
            if pw == 0 || ph == 0 {
                continue;
            }
            let convert = |i| match &patch.image {
                ImageData::Color(c) => bgra(c.pixels[i]),
                ImageData::Font(f) => ((f.pixels[i] * 255. + 0.5) as u32).min(255) * 0x01010101,
            };
            if let Some([left, top]) = patch.pos {
                if let Some(t) = self.textures.get_mut(&id) {
                    if left + pw <= t.w && top + ph <= t.h {
                        for y in 0..ph {
                            let dest = (top + y) * t.w + left;
                            for x in 0..pw {
                                t.data[dest + x] = convert(y * pw + x);
                            }
                        }
                    }
                }
            } else {
                self.textures.insert(
                    id,
                    Pixels {
                        w: pw,
                        h: ph,
                        data: (0..pw * ph).map(convert).collect(),
                    },
                );
            }
        }
        self.frame.resize(w * h, 0);
        self.frame.fill(bgra(crate::theme::paper()));
        for item in meshes {
            let Primitive::Mesh(mesh) = item.primitive else {
                continue;
            };
            let Some(tex) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let r = item.clip_rect;
            let clip = [
                (r.min.x * ppp).round() as usize,
                (r.min.y * ppp).round() as usize,
                ((r.max.x * ppp).round() as usize).min(w),
                ((r.max.y * ppp).round() as usize).min(h),
            ];
            for i in mesh.indices.as_chunks::<3>().0 {
                triangle(
                    &mut self.frame,
                    w,
                    clip,
                    tex,
                    [
                        mesh.vertices[i[0] as usize],
                        mesh.vertices[i[1] as usize],
                        mesh.vertices[i[2] as usize],
                    ],
                    ppp,
                );
            }
        }
        for id in output.textures_delta.free {
            self.textures.remove(&id);
        }
        let RawWindowHandle::Win32(raw) = win.window_handle().unwrap().as_raw() else {
            return;
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // One top-down, 32-bit row per client pixel. The memory is owned until the transfer returns.
        unsafe {
            let dc = GetDC(Some(hwnd));
            if !dc.0.is_null() {
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    w as u32,
                    h as u32,
                    0,
                    0,
                    0,
                    h as u32,
                    self.frame.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
                ReleaseDC(Some(hwnd), dc);
            }
        }
        #[cfg(feature = "smoke")]
        if matches!(_frame, 5 | 8 | 12 | 18) && std::env::var_os("TIANMARK_QA_SCROLL").is_none() {
            let bytes: Vec<u8> = self
                .frame
                .iter()
                .flat_map(|p| {
                    let [b, g, r, _] = p.to_le_bytes();
                    [r, g, b, 255]
                })
                .collect();
            image::save_buffer(
                format!("qa/lite-{_frame}.png"),
                &bytes,
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}
