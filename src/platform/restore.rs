//! A Windows restore rectangle can bypass the minimum tracking size. Its
//! client area may be empty, so recovery must not depend on a paint event.
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
};
use winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub const DEFAULT: LogicalSize<u32> = LogicalSize::new(1160, 800);
pub const MIN: LogicalSize<u32> = LogicalSize::new(750, 520);

#[derive(Default)]
pub struct Restore {
    normal: Option<LogicalSize<f64>>,
    pending: bool,
    attempted: bool,
}

impl Restore {
    pub fn check_later(&mut self) {
        self.pending = true;
    }

    fn target(
        &mut self,
        size: PhysicalSize<u32>,
        scale: f64,
        minimized: bool,
        maximized: bool,
    ) -> Option<PhysicalSize<u32>> {
        if minimized || maximized {
            self.attempted = false;
            return None;
        }
        let min = MIN.to_physical::<u32>(scale);
        if size.width >= min.width && size.height >= min.height {
            self.normal = Some(size.to_logical(scale));
            self.attempted = false;
            return None;
        }
        // Leave usable snapped layouts alone. Never resize repeatedly if
        // the OS or a window manager refuses the request.
        if (size.width >= min.width / 2 && size.height >= min.height / 2) || self.attempted {
            return None;
        }
        self.attempted = true;
        Some(
            self.normal
                .unwrap_or_else(|| DEFAULT.cast())
                .to_physical(scale),
        )
    }

    pub fn check(&mut self, win: &Window) {
        if !std::mem::take(&mut self.pending) {
            return;
        }
        // Read live geometry after dispatch. A queued resize may still
        // report the zero size from when the window was minimized.
        let size = win.inner_size();
        let Some(target) = self.target(
            size,
            win.scale_factor(),
            win.is_minimized() == Some(true),
            win.is_maximized(),
        ) else {
            return;
        };
        fit_window(win, target);
        win.request_redraw();
    }
}

fn fit_size(
    target: PhysicalSize<u32>,
    work: PhysicalSize<u32>,
    border: PhysicalSize<u32>,
) -> PhysicalSize<u32> {
    PhysicalSize::new(
        target
            .width
            .min(work.width.saturating_sub(border.width).max(1)),
        target
            .height
            .min(work.height.saturating_sub(border.height).max(1)),
    )
}

// Use the same monitor limits at startup and after a taskbar restore.
pub fn fit_window(win: &Window, mut target: PhysicalSize<u32>) {
    let size = win.inner_size();
    if let Some((origin, work)) = work_area(win) {
        let outer = win.outer_size();
        let border_x = outer.width.saturating_sub(size.width);
        let border_y = outer.height.saturating_sub(size.height);
        target = fit_size(target, work, PhysicalSize::new(border_x, border_y));
        if let Ok(pos) = win.outer_position() {
            let x = origin.x + work.width.saturating_sub(target.width + border_x) as i32;
            let y = origin.y + work.height.saturating_sub(target.height + border_y) as i32;
            let visible = PhysicalPosition::new(pos.x.clamp(origin.x, x), pos.y.clamp(origin.y, y));
            if pos != visible {
                win.set_outer_position(visible);
            }
        }
    }
    if target != size {
        let _ = win.request_inner_size(target);
    }
}

fn work_area(win: &Window) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    let RawWindowHandle::Win32(raw) = win.window_handle().ok()?.as_raw() else {
        return None;
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // The window is alive and info is writable for the duration of the call.
    unsafe {
        let monitor = MonitorFromWindow(HWND(raw.hwnd.get() as _), MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
    }
    let r = info.rcWork;
    Some((
        PhysicalPosition::new(r.left, r.top),
        PhysicalSize::new((r.right - r.left) as u32, (r.bottom - r.top) as u32),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_and_restore_leave_room_for_taskbar_and_title() {
        let border = PhysicalSize::new(18, 47);
        let work = PhysicalSize::new(1920, 1020);
        let normal = PhysicalSize::new(1450, 973);
        assert_eq!(
            fit_size(PhysicalSize::new(1450, 1000), work, border),
            normal
        );
        assert_eq!(fit_size(normal, work, border), normal);
    }
    #[test]
    fn taskbar_restore_uses_last_normal_size_across_dpi_changes() {
        let mut state = Restore::default();
        let normal = PhysicalSize::new(960, 640);
        assert_eq!(state.target(normal, 1., false, false), None);
        assert_eq!(
            state.target(PhysicalSize::new(1920, 1040), 1., false, true),
            None
        );
        assert_eq!(
            state.target(PhysicalSize::new(0, 0), 1.5, true, false),
            None
        );
        let tiny = PhysicalSize::new(2, 0);
        assert_eq!(
            state.target(tiny, 1.5, false, false),
            Some(PhysicalSize::new(1440, 960))
        );
        assert_eq!(state.target(tiny, 1.5, false, false), None);
        assert_eq!(state.target(normal, 1., false, false), None);
        assert_eq!(state.target(tiny, 1., false, false), Some(normal));
    }
    #[test]
    fn startup_fallback_and_snap() {
        let mut state = Restore::default();
        assert_eq!(
            state.target(PhysicalSize::new(600, 730), 1., false, false),
            None
        );
        assert_eq!(
            state.target(PhysicalSize::new(14, 15), 1.5, false, false),
            Some(PhysicalSize::new(1740, 1200))
        );
    }
}
