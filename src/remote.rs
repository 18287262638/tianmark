//! Per-document HTTPS image previews. No disk cache or background queue.
//! Only visible images from a user-approved host may start a request.
use crate::theme::*;
use egui::*;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    time::Duration,
};

fn address(uri: &str) -> Option<(&str, &str)> {
    if uri.len() > 4096 || uri.contains(['\\', '\0']) || uri.chars().any(char::is_control) {
        return None;
    }
    let rest = uri.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    // An unambiguous DNS hostname, default TLS port only. Do not forward
    // credentials, ports, IP literals, local names or fragment identifiers.
    if host.len() > 253
        || !host.contains('.')
        || host.ends_with(".local")
        || !host
            .rsplit('.')
            .next()?
            .bytes()
            .all(|b| b.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    let path = path.split('#').next()?;
    if path.is_empty() || path.starts_with('/') {
        return None;
    }
    Some((host, path))
}

#[derive(Default)]
pub struct Remote {
    allowed: HashSet<String>,
    pending: Option<(String, mpsc::Receiver<Option<ColorImage>>)>,
    failed: HashSet<String>,
    dimensions: HashMap<String, Vec2>,
    textures: HashMap<String, (TextureHandle, u64)>,
}

impl Remote {
    pub fn size(&self, uri: &str, width: f32) -> Vec2 {
        if let Some(d) = self.dimensions.get(uri) {
            *d * (width / d.x).min(1.)
        } else {
            vec2(width, 34.)
        }
    }
    pub fn poll(&mut self, ctx: &Context) {
        let Some((uri, rx)) = &self.pending else {
            return;
        };
        let image = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(70));
                return;
            }
            Ok(v) => v,
            Err(_) => None,
        };
        if let Some(image) = image {
            let tex = ctx.load_texture("https-preview", image, TextureOptions::LINEAR);
            self.dimensions.insert(uri.clone(), tex.size_vec2());
            self.textures
                .insert(uri.clone(), (tex, ctx.cumulative_pass_nr()));
        } else {
            self.failed.insert(uri.clone());
        }
        self.pending = None;
    }
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, uri: &str, id: Id) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let Some((host, _)) = address(uri) else {
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                tr(
                    "图片不可用，仅支持 HTTPS 外链",
                    "Image unavailable · HTTPS required",
                ),
                font(14.),
                muted(),
            );
            return;
        };
        let pass = ui.ctx().cumulative_pass_nr();
        if let Some((tex, last)) = self.textures.get_mut(uri) {
            *last = pass;
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
            return;
        }
        let allowed = self.allowed.contains(host);
        let retry = self.failed.contains(uri);
        let limited = self.dimensions.len() + self.failed.len() >= 256
            && !retry
            && !self.dimensions.contains_key(uri);
        let loading = allowed && !retry && !limited;
        let caption = if limited {
            tr("图片数量已达上限", "Preview limit reached")
        } else if retry {
            tr("加载失败，点击重试", "Retry image")
        } else if loading {
            tr("加载中…", "Loading…")
        } else {
            tr("加载本站图片", "Load images from")
        };
        let text = format!("{caption}  ·  {host}");
        let label = ui.painter().layout_no_wrap(
            text,
            font(14.),
            if loading || limited { muted() } else { blue() },
        );
        let button = Rect::from_min_size(
            rect.min,
            vec2(
                (label.size().x + 26.).min(rect.width()),
                rect.height().min(32.),
            ),
        );
        let response = ui.interact(
            button,
            id,
            if loading || limited {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let painter = ui
            .painter()
            .with_clip_rect(button.intersect(ui.clip_rect()));
        painter.rect_filled(button, 7, if response.hovered() { tint() } else { rail() });
        painter.galley(
            button.left_center() + vec2(12., -label.size().y * 0.5),
            label,
            blue(),
        );
        if !loading && !limited {
            if response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{}\n{host}",
                    tr(
                        "仅此文档允许从以下站点加载 HTTPS 图片。关闭文档后失效。",
                        "Allow HTTPS images from this host until this document is closed."
                    )
                ))
                .clicked()
            {
                self.allowed.insert(host.into());
                self.failed.remove(uri);
                ui.ctx().request_repaint();
                self.start(ui.ctx(), uri);
            }
        } else if loading {
            self.start(ui.ctx(), uri);
        }
    }
    fn start(&mut self, ctx: &Context, uri: &str) {
        let Some((host, _)) = address(uri) else {
            return;
        };
        if self.pending.is_some()
            || !self.allowed.contains(host)
            || self.failed.contains(uri)
            || self.textures.contains_key(uri)
        {
            return;
        }
        let pass = ctx.cumulative_pass_nr();
        // Keep handles used in this frame alive until submission. Retain
        // dimensions on eviction so that scrolling cannot collapse a page.
        while self.textures.len() >= 16
            || self
                .textures
                .values()
                .map(|(t, _)| t.size()[0] * t.size()[1])
                .sum::<usize>()
                > 1_800_000 - 900 * 900
        {
            let Some(key) = self
                .textures
                .iter()
                .filter(|(_, (_, last))| *last != pass)
                .min_by_key(|(_, (_, last))| *last)
                .map(|(k, _)| k.clone())
            else {
                return;
            };
            self.textures.remove(&key);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let target = uri.to_owned();
        if std::thread::Builder::new()
            .name("image-preview".into())
            .spawn(move || {
                let image = download(&target).and_then(decode);
                let _ = tx.send(image);
            })
            .is_ok()
        {
            self.pending = Some((uri.into(), rx));
            ctx.request_repaint_after(Duration::from_millis(70));
        } else {
            self.failed.insert(uri.into());
        }
    }
}

fn decode(bytes: Vec<u8>) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let small = if img.width() > 900 || img.height() > 900 {
        img.thumbnail(900, 900)
    } else {
        img
    };
    let rgba = small.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

#[cfg(not(test))]
fn download(uri: &str) -> Option<Vec<u8>> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::Networking::WinHttp::*;
    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Option<Self> {
            (!raw.is_null()).then(|| Self(raw))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // Only non-null, uniquely owned WinHTTP handles reach this point.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    let (host, path) = address(uri)?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let host = wide(host);
    let path = wide(&format!("/{path}"));
    // Synchronous calls run on the worker. All strings are terminated and live
    // through the calls. WinHTTP owns certificate verification, with redirects,
    // credentials and cookies disabled. Only the requested image path is sent.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            windows_sys::w!("TianMark"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 6000, 6000, 9000) == 0 {
            return None;
        }
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            connection.0,
            windows_sys::w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disable =
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disable as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut len = 4;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut result = Vec::new();
        let mut buffer = [0u8; 16 * 1024];
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            let mut count = 0;
            if WinHttpReadData(
                req.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
            ) == 0
            {
                return None;
            }
            if count == 0 {
                return Some(result);
            }
            if result.len() + count as usize > 8 * 1024 * 1024 {
                return None;
            }
            result.extend_from_slice(&buffer[..count as usize]);
        }
    }
    None
}

#[cfg(test)]
fn download(_: &str) -> Option<Vec<u8>> {
    Some(include_bytes!("../assets/window.png").to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_ambiguous_hosts_and_invalid_images() {
        for bad in [
            "http://example.org/a",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://a.test:443/a",
            "https://user@a.test/a",
            "https://a.test\\@x.org/a",
            "https://a.test//b.test/a",
            "https://a.test/a\0b",
        ] {
            assert!(address(bad).is_none(), "{bad}");
        }
        assert_eq!(
            address("https://example.org/p.png?q=2#s"),
            Some(("example.org", "p.png?q=2"))
        );
        assert!(decode(b"not an image".to_vec()).is_none());
    }
    #[test]
    fn consent_is_exact_and_discarded_with_document() {
        let ctx = Context::default();
        let mut r = Remote::default();
        let url = "https://images.example.org/sample.png";
        r.start(&ctx, url);
        assert!(r.pending.is_none());
        r.allowed.insert("images.example.org".into());
        r.start(&ctx, "https://other.images.example.org/sample.png");
        assert!(r.pending.is_none());
        r.start(&ctx, url);
        assert!(r.pending.is_some());
        for _ in 0..100 {
            r.poll(&ctx);
            if r.pending.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(r.size(url, 500.), vec2(96., 96.));
        assert!(r.textures.contains_key(url));
        r = Remote::default();
        r.start(&ctx, url);
        assert!(r.pending.is_none());
    }
}
