//! Win32 desktop host. Only wake for window events, a requested frame or a caret timer.
mod restore;
use crate::EditorApp;
use std::time::{Duration, Instant};
use windows::{
    core::{Result, BOOL},
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::windows::WindowAttributesExtWindows,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Icon, Window, WindowId},
};

fn open_web(url: &str) -> bool {
    use std::ptr::null;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    if !crate::links::web(url) {
        return false;
    }
    let target: Vec<_> = url.encode_utf16().chain([0]).collect();
    // Give the URL directly to the system handler, never interpolate a command line.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

struct Gpu {
    device: ID3D11Device,
    commands: ID3D11DeviceContext,
    chain: IDXGISwapChain,
    paint: egui_directx11::Renderer,
    dims: (u32, u32),
}
#[cfg(feature = "smoke")]
fn trace(name: &str) {
    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(p: isize, buf: *mut usize, size: u32) -> i32;
    }
    let mut counts = [0usize; 10];
    unsafe {
        K32GetProcessMemoryInfo(-1, counts.as_mut_ptr(), 80);
    }
    eprintln!("{name} {:.2} MiB", counts[2] as f64 / 1048576.);
}
impl Gpu {
    fn new(window: &Window, driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let RawWindowHandle::Win32(raw) = window.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        let dims = window.inner_size();
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: dims.width,
                Height: dims.height,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: HWND(raw.hwnd.get() as _),
            Windowed: BOOL(1),
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            ..Default::default()
        };
        let (mut device, mut commands, mut chain) = (None, None, None);
        unsafe {
            D3D11CreateDeviceAndSwapChain(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&desc),
                Some(&mut chain),
                Some(&mut device),
                None,
                Some(&mut commands),
            )?;
        }
        let device = device.unwrap();
        let paint = egui_directx11::Renderer::new(&device)?;
        Ok(Self {
            device,
            commands: commands.unwrap(),
            chain: chain.unwrap(),
            paint,
            dims: dims.into(),
        })
    }
    fn draw(
        &mut self,
        win: &Window,
        ctx: &egui::Context,
        output: egui_directx11::RendererOutput,
        _frame: u64,
    ) -> Result<()> {
        let size = win.inner_size();
        // All device calls stay on the window thread. Drop each view before resizing.
        unsafe {
            if self.dims != (size.width, size.height) {
                self.commands.ClearState();
                self.chain.ResizeBuffers(
                    1,
                    size.width,
                    size.height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.dims = size.into();
            }
            let color: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let mut view = None;
            self.device
                .CreateRenderTargetView(&color, None, Some(&mut view))?;
            let view = view.unwrap();
            let clear = egui::Rgba::from(crate::theme::paper()).to_array();
            self.commands.ClearRenderTargetView(&view, &clear);
            self.paint.render(
                &self.commands,
                &view,
                ctx,
                output,
                win.scale_factor() as f32,
            )?;
            #[cfg(feature = "smoke")]
            if matches!(_frame, 5 | 12 | 18) && std::env::var_os("TIANMARK_QA_SCROLL").is_none() {
                self.capture(&color, _frame)?;
            }
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
    #[cfg(feature = "smoke")]
    unsafe fn capture(&self, color: &ID3D11Texture2D, frame: u64) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        color.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut stage = None;
        self.device.CreateTexture2D(&desc, None, Some(&mut stage))?;
        let stage = stage.unwrap();
        self.commands.CopyResource(&stage, color);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.commands
            .Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut rgba = Vec::new();
        for y in 0..desc.Height {
            rgba.extend_from_slice(std::slice::from_raw_parts(
                (map.pData as *const u8).add((y * map.RowPitch) as usize),
                desc.Width as usize * 4,
            ));
        }
        self.commands.Unmap(&stage, 0);
        image::save_buffer(
            format!("qa/frame-{frame}.png"),
            &rgba,
            desc.Width,
            desc.Height,
            image::ColorType::Rgba8,
        )
        .unwrap();
        Ok(())
    }
}

// egui-winit 0.31 passes the whole widget rect to Windows, even when its
// origin has scrolled offscreen. Give it a nonempty caret exclusion area
// in egui points. The backend handles conversion to physical pixels.
fn position_ime(output: &mut egui::PlatformOutput, screen: egui::Rect) {
    if let Some(ime) = &mut output.ime {
        let caret = ime.cursor_rect;
        let size = caret.size().max(egui::Vec2::splat(1.)).min(screen.size());
        let pos = caret.min.clamp(screen.min, screen.max - size);
        ime.rect = egui::Rect::from_min_size(pos, size);
    }
}

struct Desktop {
    restore: restore::Restore,
    gpu: Option<Gpu>,
    lite: crate::lite::Surface,
    win: Window,
    ctx: egui::Context,
    io: egui_winit::State,
    app: EditorApp,
    left_down: bool,
    deferred_leave: Option<winit::event::DeviceId>,
    next: Option<Instant>,
    #[cfg(feature = "smoke")]
    opened: Instant,
    #[cfg(feature = "smoke")]
    timings: Vec<f64>,
    frames: u64,
    title: String,
}
impl Desktop {
    fn new(el: &ActiveEventLoop) -> Self {
        #[cfg(feature = "smoke")]
        let opened = Instant::now();
        let img = crate::theme::logo_image();
        let icon = Icon::from_rgba(
            img.pixels
                .iter()
                .flat_map(|p| p.to_srgba_unmultiplied())
                .collect(),
            96,
            96,
        )
        .unwrap();
        let attrs = Window::default_attributes()
            .with_title(crate::theme::window_title())
            .with_taskbar_icon(Some(icon.clone()))
            .with_window_icon(Some(icon))
            .with_inner_size(restore::DEFAULT)
            .with_min_inner_size(restore::MIN)
            .with_visible(false);
        #[cfg(feature = "smoke")]
        let attrs = if std::env::var_os("TIANMARK_QA_MENU").is_some() {
            attrs.with_inner_size(winit::dpi::PhysicalSize::new(1160, 800))
        } else {
            attrs
        };
        let win = el.create_window(attrs).unwrap();
        restore::fit_window(&win, win.inner_size());
        #[cfg(feature = "smoke")]
        trace("Window");
        let gpu = if std::env::args_os().any(|s| s == "--gpu") {
            Gpu::new(&win, D3D_DRIVER_TYPE_HARDWARE).ok()
        } else {
            None
        };
        #[cfg(feature = "smoke")]
        trace("Renderer");
        let ctx = egui::Context::default();
        let io = egui_winit::State::new(
            ctx.clone(),
            ctx.viewport_id(),
            &win,
            Some(win.scale_factor() as f32),
            None,
            Some(2048),
        );
        let app = EditorApp::new(&ctx);
        win.set_title(&crate::theme::window_title());
        #[cfg(feature = "smoke")]
        trace("Document");
        win.set_visible(true);
        let mut restore = restore::Restore::default();
        restore.check_later();
        win.request_redraw();
        Self {
            restore,
            gpu,
            lite: Default::default(),
            win,
            ctx,
            io,
            app,
            left_down: false,
            deferred_leave: None,
            next: None,
            #[cfg(feature = "smoke")]
            opened,
            #[cfg(feature = "smoke")]
            timings: Vec::new(),
            frames: 0,
            title: String::new(),
        }
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        let size = self.win.inner_size();
        self.next = None;
        if size.width == 0 || size.height == 0 {
            self.restore.check_later();
            return;
        }
        self.frames += 1;
        #[cfg(feature = "smoke")]
        let scroll_test = std::env::var_os("TIANMARK_QA_SCROLL").is_some();
        #[cfg(feature = "smoke")]
        let start = Instant::now();
        #[cfg(feature = "smoke")]
        if std::env::var_os("TIANMARK_QA_PREFS").is_some() {
            if self.frames == 2 {
                self.app.open_settings();
                if std::env::var_os("TIANMARK_QA_TEXT").is_some() {
                    self.app.settings_page = crate::settings::PageKind::Typography;
                }
            }
            if self.frames == 9 {
                crate::theme::apply(&self.ctx, true, true);
            }
            if self.frames == 14 {
                self.app.cancel_settings(&self.ctx);
            }
        }
        #[cfg(feature = "smoke")]
        if !scroll_test && self.frames == 10 && std::env::var_os("TIANMARK_QA_OPEN").is_none() {
            if let Some(n) = self
                .app
                .doc
                .text
                .find("适合做什么")
                .or_else(|| self.app.doc.text.find("## 尾声"))
            {
                self.app
                    .sections
                    .goto(&mut self.app.live, &self.app.doc.text, n, 0);
            }
        }
        #[cfg(feature = "smoke")]
        if !scroll_test && self.frames == 16 && std::env::var_os("TIANMARK_QA_OPEN").is_none() {
            self.app.set_mode(crate::Mode::Split);
        }
        let input = self.io.take_egui_input(&self.win);
        #[cfg(feature = "smoke")]
        let input = {
            let mut input = input;
            if std::env::var_os("TIANMARK_QA_EMPTY").is_some() && self.frames == 2 {
                self.app.run(&self.ctx, crate::Action::New);
            }
            if std::env::var_os("TIANMARK_QA_CELL").is_some() {
                input.focused = true;
                if let Ok(scale) = std::env::var("TIANMARK_QA_SCALE") {
                    if let Ok(factor) = scale.parse::<f32>() {
                        self.ctx
                            .set_zoom_factor(factor.clamp(1., 2.) / self.win.scale_factor() as f32);
                    }
                }
                if self.frames == 3 && std::env::var_os("TIANMARK_QA_SELECTION").is_some() {
                    let text = self.app.live.text();
                    if let Some(at) = text.find("正文选区") {
                        let start = text[..at].chars().count();
                        self.app.live.target =
                            Some(start..start + text[at..].lines().next().unwrap().chars().count());
                    }
                }
                if self.frames == 2 {
                    if let Some(n) = self.app.doc.text.find("春日") {
                        self.app.live.goto(n + "春日".len());
                    }
                }
                if self.frames == 4 {
                    input
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Preedit("ji".into())));
                }
                if self.frames == 8 {
                    input
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Disabled));
                }
                if self.frames == 9 {
                    crate::theme::apply(&self.ctx, true, true);
                }
            }
            if std::env::var_os("TIANMARK_QA_RAIL").is_some() {
                self.app.side = true;
                if std::env::var_os("TIANMARK_QA_SCALE").is_none() {
                    self.ctx
                        .set_zoom_factor(1.5 / self.win.scale_factor() as f32);
                }
                self.app.drafts_loaded = true;
                let pos = egui::pos2(if self.frames < 6 { 218. } else { 342. }, 280.);
                if (3..=7).contains(&self.frames) {
                    input.events.push(egui::Event::PointerMoved(pos));
                }
                if matches!(self.frames, 4 | 7) {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: self.frames == 4,
                        modifiers: Default::default(),
                    });
                }
                if self.frames == 8 || self.frames == 10 {
                    if let Some(n) = self.app.doc.text.find("春日") {
                        self.app.live.goto(n + "春日".len());
                    }
                }
            }
            if std::env::var_os("TIANMARK_QA_MENU").is_some() {
                self.ctx
                    .set_zoom_factor(1. / self.win.scale_factor() as f32);
                if self.frames == 3 {
                    self.app.more = true;
                }
            }
            if std::env::var_os("TIANMARK_QA_MATH").is_some() {
                input.focused = true;
                self.ctx
                    .set_zoom_factor(1.5 / self.win.scale_factor() as f32);
                if matches!(self.frames, 6 | 7) {
                    let pos = egui::pos2(475., 237.);
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: self.frames == 6,
                        modifiers: Default::default(),
                    });
                }
                if self.frames == 10 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                    crate::theme::apply(&self.ctx, true, true);
                }
            }
            if std::env::var_os("TIANMARK_QA_CONTEXT").is_some() {
                input.focused = true;
                self.ctx
                    .set_zoom_factor(1.5 / self.win.scale_factor() as f32);
                let pos = egui::pos2(185., 122.);
                if self.frames == 2 {
                    self.app.live.target = Some(0..4);
                }
                if matches!(self.frames, 3 | 4) {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed: self.frames == 3,
                        modifiers: Default::default(),
                    });
                }
                if self.frames == 6 || self.frames == 9 {
                    input.events.push(egui::Event::PointerMoved(
                        pos + if self.frames == 6 {
                            egui::vec2(60., 88.)
                        } else {
                            egui::vec2(245., 174.)
                        },
                    ));
                }
                if self.frames == 10 {
                    crate::theme::apply(&self.ctx, true, true);
                }
            }
            if scroll_test && self.frames > 3 {
                input
                    .events
                    .push(egui::Event::PointerMoved(egui::pos2(500., 400.)));
                input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -180.),
                    modifiers: Default::default(),
                });
            }
            if std::env::var_os("TIANMARK_QA_OPEN").is_some() {
                let pos = egui::pos2(66., 24.);
                if self.frames == 9 {
                    input.events.push(egui::Event::Paste(
                        std::env::current_dir()
                            .unwrap()
                            .join("qa/示例.rtf")
                            .to_string_lossy()
                            .into_owned(),
                    ));
                }
                if self.frames == 11 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
                if matches!(self.frames, 3..=5) {
                    input.events.push(egui::Event::PointerMoved(pos));
                    if self.frames >= 4 {
                        input.events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: self.frames == 4,
                            modifiers: Default::default(),
                        });
                    }
                }
            }
            input
        };
        let output = self.ctx.run(input, |ctx| self.app.update(ctx));
        #[cfg(feature = "smoke")]
        if self.frames < 4 {
            trace("Font layout");
        }
        let title = format!(
            "{}{} · {}",
            if self.app.dirty_state.1 { "• " } else { "" },
            self.app.doc.name(),
            crate::theme::app_name()
        );
        if title != self.title {
            self.win.set_title(&title);
            self.title = title;
        }
        let (render, mut platform, viewports) = egui_directx11::split_output(output);
        let mut opened = false;
        platform.commands.retain(|cmd| {
            if let egui::OutputCommand::OpenUrl(link) = cmd {
                if !opened && !open_web(&link.url) {
                    self.app.error = Some(
                        crate::theme::tr(
                            "无法打开网页，请检查默认浏览器设置。",
                            "Could not open the link. Check your default browser settings.",
                        )
                        .into(),
                    );
                    self.ctx.request_repaint();
                }
                opened = true;
                return false;
            }
            true
        });
        position_ime(&mut platform, self.ctx.screen_rect());
        self.io.handle_platform_output(&self.win, platform);
        if self.app.exiting {
            el.exit();
            return;
        }
        let result = if let Some(gpu) = self.gpu.as_mut() {
            gpu.draw(&self.win, &self.ctx, render, self.frames)
        } else {
            self.lite.draw(&self.win, &self.ctx, render, self.frames);
            Ok(())
        };
        #[cfg(feature = "smoke")]
        if self.frames == 1 {
            eprintln!(
                "First frame after window initialization began: {:.2} ms",
                self.opened.elapsed().as_secs_f64() * 1000.
            );
        }
        if let Err(e) = result {
            eprintln!("Direct3D: {e}");
            // Restore the font atlas and user textures on a fresh device.
            if let Ok(gpu) = Gpu::new(&self.win, D3D_DRIVER_TYPE_HARDWARE)
                .or_else(|_| Gpu::new(&self.win, D3D_DRIVER_TYPE_WARP))
            {
                self.gpu = Some(gpu);
                self.ctx = egui::Context::default();
                crate::theme::setup(&self.ctx);
                self.io = egui_winit::State::new(
                    self.ctx.clone(),
                    self.ctx.viewport_id(),
                    &self.win,
                    Some(self.win.scale_factor() as f32),
                    None,
                    Some(2048),
                );
                self.app.logo = self.ctx.load_texture(
                    env!("CARGO_PKG_NAME"),
                    crate::theme::logo_image(),
                    egui::TextureOptions::LINEAR,
                );
                self.app.images = Default::default();
                self.win.request_redraw();
            }
            return;
        }
        let delay = viewports
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.next = Instant::now().checked_add(delay);
        #[cfg(feature = "smoke")]
        {
            if scroll_test {
                if self.frames > 4 {
                    self.timings.push(start.elapsed().as_secs_f64() * 1000.);
                }
                if self.timings.len() == 120 {
                    self.timings.sort_by(f64::total_cmp);
                    eprintln!(
                        "120 redraws, median {:.2} ms, p95 {:.2} ms, section byte {}",
                        self.timings[59], self.timings[113], self.app.sections.first_visible
                    );
                    trace("After scroll");
                    el.exit();
                } else {
                    self.win.request_redraw();
                }
            } else if std::env::var_os("TIANMARK_QA_OPEN").is_some() && self.frames >= 12 {
                if self.app.picker.is_none() {
                    eprintln!(
                        "picker finished: {:?}, path={:?}",
                        self.app.error, self.app.doc.path
                    );
                    el.exit();
                } else if self.frames > 24 {
                    el.exit();
                } else {
                    self.win.request_redraw();
                }
            } else if self.frames >= 20 {
                el.exit()
            } else {
                self.win.request_redraw()
            }
        }
    }
}
#[derive(Default)]
struct Host(Option<Desktop>);
impl ApplicationHandler for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.0.get_or_insert_with(|| Desktop::new(el));
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, mut event: WindowEvent) {
        let Some(d) = self.0.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                if d.app.picker.is_none() {
                    d.app.request(&d.ctx, crate::Action::Quit);
                    if d.app.exiting {
                        el.exit();
                    } else {
                        d.win.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => d.redraw(el),
            _ => {
                // Win32 keeps mouse capture until release. Passing CursorLeft
                // through immediately clears egui-winit's position, so even
                // the button-up can disappear when the pointer stays outside.
                match &mut event {
                    WindowEvent::MouseInput {
                        state,
                        button: winit::event::MouseButton::Left,
                        ..
                    } => {
                        d.left_down = state.is_pressed();
                    }
                    WindowEvent::CursorLeft { device_id } if d.left_down => {
                        d.deferred_leave = Some(*device_id);
                        return;
                    }
                    WindowEvent::CursorEntered { .. } => d.deferred_leave = None,
                    WindowEvent::CursorMoved { position, .. } if d.left_down => {
                        // Don't select pages of invisible text on a second monitor.
                        let height = f64::from(d.win.inner_size().height);
                        position.y = position.y.clamp(0., height + 40. * d.win.scale_factor());
                    }
                    WindowEvent::Focused(false) if d.left_down => {
                        d.left_down = false;
                        d.ctx.stop_dragging();
                        d.io.egui_input_mut()
                            .events
                            .push(egui::Event::PointerButton {
                                pos: egui::pos2(-1., -1.),
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers: egui::Modifiers::NONE,
                            });
                    }
                    _ => {}
                }
                let check_size = matches!(
                    event,
                    WindowEvent::Resized(_)
                        | WindowEvent::ScaleFactorChanged { .. }
                        | WindowEvent::Focused(true)
                        | WindowEvent::Occluded(false)
                );
                if check_size {
                    d.restore.check_later();
                }
                if d.io.on_window_event(&d.win, &event).repaint || check_size {
                    d.win.request_redraw();
                }
                if !d.left_down {
                    if let Some(device_id) = d.deferred_leave.take() {
                        let _ =
                            d.io.on_window_event(&d.win, &WindowEvent::CursorLeft { device_id });
                    }
                }
                if let WindowEvent::KeyboardInput { event: key, .. } = &event {
                    let paste = key.state.is_pressed()
                        && !key.repeat
                        && key.physical_key == winit::keyboard::KeyCode::KeyV
                        && d.io.egui_input().modifiers.ctrl
                        && !d
                            .io
                            .egui_input()
                            .events
                            .iter()
                            .any(|e| matches!(e, egui::Event::Paste(_)));
                    if paste
                        && d.app.mode == crate::Mode::Live
                        && d.app.settings.is_none()
                        && d.app.picker.is_none()
                        && d.app.pending.is_none()
                        && d.app.error.is_none()
                        && d.app.live.url.is_none()
                        && !d.app.editor.finding
                    {
                        if let Ok(image) = arboard::Clipboard::new().and_then(|mut c| c.get_image())
                        {
                            d.app.insert_image(crate::media::encode(image));
                            d.win.request_redraw();
                        }
                    }
                }
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::Wait);
        if let Some(d) = self.0.as_mut() {
            d.restore.check(&d.win);
            if let Some(when) = d.next {
                if when <= Instant::now() {
                    d.win.request_redraw();
                    d.next = None;
                } else {
                    el.set_control_flow(ControlFlow::WaitUntil(when));
                }
            }
            // A minimized window may not receive another paint before the save deadline.
            if let Some(deadline) = d.app.save_deadline() {
                if deadline <= Instant::now() {
                    d.app.schedule(&d.ctx);
                    d.win.request_redraw();
                } else if d.next.is_none_or(|next| deadline < next) {
                    el.set_control_flow(ControlFlow::WaitUntil(deadline));
                }
            }
        }
    }
}
pub fn start() {
    EventLoop::new()
        .unwrap()
        .run_app(&mut Host::default())
        .unwrap()
}

#[test]
fn ime_stays_at_the_start_of_inline_preedit_after_scrolling() {
    use egui::{pos2, vec2, Event, ImeEvent, RawInput, Rect, Shape};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("输入.md");
    let article = "沿着河边散步，看看风景。\n\n".repeat(80);
    std::fs::write(&path, &article).unwrap();
    for (scale, dark) in [(1., false), (1.5, true)] {
        let ctx = egui::Context::default();
        let mut app = EditorApp::with_settings_paths(&ctx, vec![]);
        crate::theme::apply(&ctx, dark, dark);
        ctx.style_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
        app.run(&ctx, crate::Action::Open(path.clone()));
        let end = app.live.text().trim_end().chars().count();
        app.live.target = Some(end - 3..end - 1);
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(960., 600.));
        let mut frame = |events| {
            let mut input = RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut out = ctx.run(input, |ctx| app.update(ctx));
            position_ime(&mut out.platform_output, screen);
            out
        };
        frame(vec![]); // Scroll to the end before starting composition.
        frame(vec![]);
        assert_eq!(ctx.pixels_per_point(), scale);
        let before = frame(vec![]).platform_output.ime.unwrap();
        assert!(before.cursor_rect.top() > screen.center().y);
        assert_eq!(before.rect.min, before.cursor_rect.min);
        assert!(before.rect.is_positive());
        let mut anchor = None;
        for text in ["x", "xuan ze", "xuan ze yi ge"] {
            let out = frame(vec![Event::Ime(ImeEvent::Preedit(text.into()))]);
            let preview = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text().contains(text) => {
                        assert!(t.galley.text().contains(&format!("看看{text}。")));
                        let cursor = t.galley.from_ccursor(egui::text::CCursor::new(end - 3));
                        Some(t.galley.pos_from_cursor(&cursor).translate(t.pos.to_vec2()))
                    }
                    _ => None,
                })
                .unwrap();
            let area = out.platform_output.ime.unwrap().rect;
            assert!(area.is_positive() && screen.contains_rect(area));
            assert!((area.left() - preview.left()).abs() <= 1.);
            assert!((area.left() - before.rect.left()).abs() <= 1.);
            assert!(preview.y_range().contains(area.center().y));
            assert_eq!(*anchor.get_or_insert(area), area);
        }
        frame(vec![Event::Ime(ImeEvent::Disabled)]);
        assert_eq!(app.live.selection, end - 3..end - 1);
        assert_eq!(app.doc.text, article);
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop"]
fn window_leave_keeps_the_drag_until_release_or_focus_loss() {
    use winit::{
        event::{DeviceId, ElementState, MouseButton},
        platform::windows::EventLoopBuilderExtWindows,
    };
    struct Check;
    impl ApplicationHandler for Check {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let mut host = Host::default();
            host.resumed(el);
            let d = host.0.as_ref().unwrap();
            let id = d.win.id();
            let scale = d.win.scale_factor();
            let ctx = d.ctx.clone();
            let device_id = DeviceId::dummy();
            let mut send = |e| host.window_event(el, id, e);
            let mouse = |state| WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            };
            for end in [mouse(ElementState::Released), WindowEvent::Focused(false)] {
                send(WindowEvent::Focused(true));
                send(WindowEvent::CursorEntered { device_id });
                send(WindowEvent::CursorMoved {
                    device_id,
                    position: winit::dpi::PhysicalPosition::new(500. * scale, 150. * scale),
                });
                send(WindowEvent::RedrawRequested);
                send(mouse(ElementState::Pressed));
                send(WindowEvent::RedrawRequested);
                send(WindowEvent::CursorMoved {
                    device_id,
                    position: winit::dpi::PhysicalPosition::new(500. * scale, 4000. * scale),
                });
                send(WindowEvent::CursorLeft { device_id });
                send(WindowEvent::RedrawRequested);
                send(WindowEvent::RedrawRequested);
                assert!(
                    ctx.input(|i| i.pointer.primary_down() && i.pointer.interact_pos().is_some())
                );
                assert!(ctx.dragged_id().is_some());
                send(end);
                send(WindowEvent::RedrawRequested);
                assert!(!ctx.input(|i| i.pointer.primary_down()));
                assert!(ctx.dragged_id().is_none());
            }
            el.exit();
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut Check)
        .unwrap();
}

#[test]
#[ignore = "requires an interactive Windows desktop"]
fn minimized_window_autosaves() {
    use winit::platform::{
        pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("后台保存.md");
    std::fs::write(&path, "原文").unwrap();
    let mut events = EventLoop::builder().with_any_thread(true).build().unwrap();
    let mut host = Host::default();
    let mut pump = |host: &mut Host, until: fn(&Desktop) -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            events.pump_app_events(Some(Duration::from_millis(100)), host);
            if host.0.as_ref().is_some_and(until) {
                break;
            }
            assert!(Instant::now() < end, "Timed out waiting for window state");
        }
    };
    pump(&mut host, |d| d.frames > 0);
    let d = host.0.as_mut().unwrap();
    d.app.request(&d.ctx, crate::Action::Open(path.clone()));
    d.app.live.target = Some(2..2);
    d.win.request_redraw();
    pump(&mut host, |d| d.app.editing(&d.ctx));
    let d = host.0.as_mut().unwrap();
    d.io.egui_input_mut()
        .events
        .push(egui::Event::Text("新增".into()));
    d.win.request_redraw();
    pump(&mut host, |d| d.app.save_deadline().is_some());
    let d = host.0.as_mut().unwrap();
    assert_eq!(d.app.doc.text, "原文新增");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "原文");
    d.win.set_minimized(true);
    pump(&mut host, |d| {
        d.win.is_minimized() == Some(true) && !d.app.doc.dirty()
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "原文新增");
}
